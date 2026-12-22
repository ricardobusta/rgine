use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use crate::workspace::atomic_write;

const LOCK_FORMAT: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct EngineLock {
    format: u32,
    repository: String,
    commit: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LocalConfig {
    engine_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EngineIdentity {
    repository: String,
    commit: String,
    dirty_diff_hash: Option<String>,
}

impl EngineIdentity {
    fn is_dirty(&self) -> bool {
        self.dirty_diff_hash.is_some()
    }

    fn report(&self, pinned: Option<&EngineLock>, override_allowed: bool) -> Value {
        let mismatch = pinned
            .is_some_and(|pin| pin.repository != self.repository || pin.commit != self.commit);
        json!({
            "pinned":pinned.is_some(),
            "repository":self.repository,
            "commit":self.commit,
            "dirty":self.is_dirty(),
            "dirtyDiffHash":self.dirty_diff_hash,
            "override":mismatch || self.is_dirty(),
            "overrideAllowed":override_allowed,
            "lockedRepository":pinned.map(|pin|pin.repository.as_str()),
            "lockedCommit":pinned.map(|pin|pin.commit.as_str())
        })
    }
}

fn run_git(directory: &Path, args: &[&str]) -> Result<Output> {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .context("Git is required to identify the engine checkout")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "git {} failed in {}: {}",
            args.join(" "),
            directory.display(),
            stderr.trim()
        );
    }
    Ok(output)
}

fn git_text(directory: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(run_git(directory, args)?.stdout)?
        .trim()
        .to_owned())
}

fn valid_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn safe_repository(repository: &str) -> Result<String> {
    if let Some((scheme, remainder)) = repository.split_once("://") {
        ensure!(
            matches!(scheme, "https" | "http" | "ssh"),
            "engine origin must use HTTPS, HTTP, or SSH"
        );
        ensure!(
            !remainder.contains('@') && !remainder.contains(['?', '#']),
            "engine origin must not contain credentials, query parameters, or fragments"
        );
        let (authority, path) = remainder
            .split_once('/')
            .context("engine origin must include a host and repository path")?;
        ensure!(
            !authority.is_empty() && !path.is_empty(),
            "engine origin is incomplete"
        );
        return Ok(repository.trim_end_matches('/').to_owned());
    }

    let remote = repository
        .split_once('@')
        .map_or(repository, |(_, remote)| remote);
    let (host, path) = remote
        .split_once(':')
        .context("engine origin must be a canonical URL or SSH repository path")?;
    ensure!(
        !host.is_empty() && !path.is_empty(),
        "engine SSH origin is incomplete"
    );
    ensure!(
        !path.contains(['?', '#']),
        "engine origin must not contain query parameters or fragments"
    );
    Ok(format!("ssh://{host}/{path}"))
}

fn inspect_engine(directory: &Path) -> Result<(PathBuf, EngineIdentity)> {
    let directory = directory.canonicalize().context("engine checkout path")?;
    let root = PathBuf::from(git_text(&directory, &["rev-parse", "--show-toplevel"])?);
    let root = root.canonicalize().context("Git repository root")?;
    let commit = git_text(&root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    ensure!(
        valid_commit(&commit),
        "Git returned an incomplete commit object ID"
    );
    let repository = safe_repository(
        &git_text(&root, &["remote", "get-url", "origin"])
            .context("engine checkout needs a canonical Git origin remote")?,
    )?;
    ensure!(!repository.trim().is_empty(), "engine Git origin is empty");

    let status = run_git(
        &root,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    )?;
    if status.stdout.is_empty() {
        return Ok((
            root,
            EngineIdentity {
                repository,
                commit,
                dirty_diff_hash: None,
            },
        ));
    }

    let diff = run_git(&root, &["diff", "--binary", "--submodule=diff", "HEAD"])?;
    let untracked = run_git(&root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut names = untracked
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(<[u8]>::to_vec)
        .collect::<Vec<_>>();
    names.sort();

    let mut hash = blake3::Hasher::new();
    hash.update(&status.stdout);
    hash.update(&diff.stdout);
    for name in names {
        let name_text = std::str::from_utf8(&name).context("engine path is not valid UTF-8")?;
        let path = root.join(name_text);
        let metadata = fs::symlink_metadata(&path).with_context(|| path.display().to_string())?;
        hash.update(&name);
        hash.update(&[0]);
        if metadata.file_type().is_symlink() {
            hash.update(fs::read_link(&path)?.to_string_lossy().as_bytes());
        } else if metadata.is_file() {
            hash.update(&fs::read(&path).with_context(|| path.display().to_string())?);
        } else {
            hash.update(b"non-file-entry");
        }
    }

    Ok((
        root,
        EngineIdentity {
            repository,
            commit,
            dirty_diff_hash: Some(hash.finalize().to_hex().to_string()),
        },
    ))
}

pub(crate) fn source_checkout_default() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or(Path::new(env!("CARGO_MANIFEST_DIR")))
        .to_path_buf()
}

fn read_lock(project: &Path) -> Result<EngineLock> {
    let path = project.join("rgine.lock");
    let metadata = fs::symlink_metadata(&path).context("rgine.lock is missing")?;
    ensure!(
        !metadata.file_type().is_symlink() && metadata.is_file(),
        "rgine.lock must be a regular file"
    );
    let lock: EngineLock = toml::from_str(&fs::read_to_string(&path).context("read rgine.lock")?)
        .context("parse rgine.lock")?;
    ensure!(
        lock.format == LOCK_FORMAT,
        "unsupported rgine.lock format {}",
        lock.format
    );
    ensure!(
        !lock.repository.trim().is_empty(),
        "rgine.lock repository is empty"
    );
    ensure!(
        safe_repository(&lock.repository)? == lock.repository,
        "rgine.lock repository must use a credential-free canonical URL"
    );
    ensure!(
        valid_commit(&lock.commit),
        "rgine.lock must contain a full Git commit object ID"
    );
    Ok(lock)
}

fn local_engine_path(project: &Path) -> Result<Option<PathBuf>> {
    let path = project.join(".rgine/local.toml");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
        Ok(metadata) => ensure!(
            !metadata.file_type().is_symlink() && metadata.is_file(),
            "local engine settings must be a regular file"
        ),
    }
    let local: LocalConfig = toml::from_str(&fs::read_to_string(path)?)?;
    ensure!(
        local.engine_path.is_absolute(),
        "local engine path must be absolute"
    );
    Ok(Some(local.engine_path))
}

pub fn verify_project(project: &Path, allow_override: bool, require_pin: bool) -> Result<Value> {
    ensure!(
        !require_pin || !allow_override,
        "release export forbids engine overrides"
    );
    let lock_path = project.join("rgine.lock");
    match fs::symlink_metadata(&lock_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ensure!(
                !require_pin,
                "release export requires rgine.lock; run `rgine link` to pin an engine commit"
            );
            return Ok(json!({"pinned":false,"override":false}));
        }
        Err(error) => return Err(error.into()),
        Ok(metadata) => ensure!(
            !metadata.file_type().is_symlink() && metadata.is_file(),
            "rgine.lock must be a regular file"
        ),
    }
    let lock = read_lock(project)?;
    let selected_path = local_engine_path(project)?.unwrap_or_else(source_checkout_default);
    let (selected_root, selected) = inspect_engine(&selected_path)
        .context("resolve the linked engine checkout; run `rgine link --engine-path <path>`")?;

    let running = compiled_engine_identity();
    ensure!(
        !require_pin || running.is_some(),
        "release export requires a CLI built from a versioned engine checkout"
    );
    let running_mismatch = running.as_ref().is_none_or(|identity| {
        identity.repository != lock.repository
            || identity.commit != lock.commit
            || identity.dirty_diff_hash != selected.dirty_diff_hash
    });
    let linked_mismatch = selected.repository != lock.repository || selected.commit != lock.commit;
    let dirty = selected.is_dirty() || running.as_ref().is_some_and(EngineIdentity::is_dirty);
    let mismatch = linked_mismatch || running_mismatch || dirty;

    if mismatch && !allow_override {
        let running_text = running.as_ref().map_or_else(
            || "unavailable".to_string(),
            |identity| format!("{}@{}", identity.repository, identity.commit),
        );
        bail!(
            "engine checkout does not match rgine.lock (locked {}@{}, linked {}@{}, running source {}{}); pass --allow-engine-override for development",
            lock.repository,
            lock.commit,
            selected.repository,
            selected.commit,
            running_text,
            if dirty {
                "; checkout has uncommitted changes"
            } else {
                ""
            }
        );
    }

    let mut report = selected.report(Some(&lock), allow_override);
    report["override"] = json!(mismatch);
    report["sourceRoot"] = json!(selected_root);
    report["runningSource"] = running.map_or(Value::Null, |identity| {
        identity.report(Some(&lock), allow_override)
    });
    Ok(report)
}

pub fn link_project(
    project: &Path,
    engine_path: Option<&Path>,
    update_pin: bool,
    allow_dirty: bool,
    cli: &Path,
) -> Result<Value> {
    link_checkout(
        project,
        engine_path,
        update_pin,
        allow_dirty,
        cli,
        compiled_engine_identity(),
    )
}

fn link_checkout(
    project: &Path,
    engine_path: Option<&Path>,
    update_pin: bool,
    allow_dirty: bool,
    cli: &Path,
    compiled: Option<EngineIdentity>,
) -> Result<Value> {
    let project = project.canonicalize().context("game project path")?;
    let (engine_root, identity) =
        inspect_engine(engine_path.unwrap_or(&source_checkout_default()))?;
    ensure!(
        engine_root.join("Cargo.toml").is_file()
            && engine_root.join("crates/rgine/Cargo.toml").is_file(),
        "engine checkout is missing the Rgine Cargo workspace"
    );
    let compiled =
        compiled.context("rebuild the CLI in the versioned engine checkout before linking")?;
    ensure!(
        compiled == identity,
        "this rgine executable was built from a different engine revision or working tree"
    );
    ensure!(
        !identity.is_dirty() || allow_dirty,
        "engine checkout is dirty (diff hash {}); commit it or pass --allow-engine-override for development",
        identity.dirty_diff_hash.as_deref().unwrap_or_default()
    );

    let lock = EngineLock {
        format: LOCK_FORMAT,
        repository: identity.repository.clone(),
        commit: identity.commit.clone(),
    };
    let lock_path = project.join("rgine.lock");
    if fs::symlink_metadata(&lock_path).is_ok() {
        let existing = read_lock(&project)?;
        ensure!(
            existing == lock || update_pin,
            "engine commit differs from rgine.lock; pass --update-pin to change the project pin"
        );
    }

    let local_dir = project.join(".rgine");
    ensure!(
        !local_dir.is_symlink(),
        "local engine settings directory must not be a symlink"
    );
    fs::create_dir_all(&local_dir)?;
    let local_path = local_dir.join("local.toml");
    let local_config = toml::to_string(&LocalConfig {
        engine_path: engine_root.clone(),
    })?;

    let codex_dir = project.join(".codex");
    ensure!(
        !codex_dir.is_symlink(),
        "project Codex settings directory must not be a symlink"
    );
    fs::create_dir_all(&codex_dir)?;
    let codex_path = codex_dir.join("config.toml");
    ensure!(
        !codex_path.is_symlink(),
        "project Codex config must not be a symlink"
    );
    let server = server_name(&project);
    let mut args = vec!["--project".to_owned(), project.display().to_string()];
    if allow_dirty {
        args.push("--allow-engine-override".to_owned());
    }
    args.push("mcp".to_owned());
    let cli_path = cli.canonicalize().context("rgine executable")?;
    ensure!(cli_path.is_file(), "rgine executable does not exist");
    let (codex_content, codex_changed) = codex_config(&codex_path, &server, &cli_path, &args)?;

    let ignore_path = project.join(".gitignore");
    ensure!(
        !ignore_path.is_symlink(),
        "project .gitignore must not be a symlink"
    );
    let mut ignore_content = match fs::read_to_string(&ignore_path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let mut ignore_changed = false;
    for rule in ["/.rgine/", "/.codex/config.toml"] {
        if !ignore_content.lines().any(|line| line.trim() == rule) {
            if !ignore_content.is_empty() && !ignore_content.ends_with('\n') {
                ignore_content.push('\n');
            }
            ignore_content.push_str(rule);
            ignore_content.push('\n');
            ignore_changed = true;
        }
    }

    atomic_write(&lock_path, toml::to_string(&lock)?.as_bytes())?;
    atomic_write(&local_path, local_config.as_bytes())?;
    if codex_changed {
        atomic_write(&codex_path, codex_content.as_bytes())?;
    }
    if ignore_changed {
        atomic_write(&ignore_path, ignore_content.as_bytes())?;
    }

    Ok(json!({
        "project":project,
        "lock":lock,
        "enginePath":engine_root,
        "engine":identity.report(Some(&lock), allow_dirty),
        "cliPath":cli_path,
        "codexConfig":codex_path,
        "codexServer":server,
        "codexConfigChanged":codex_changed
    }))
}

fn compiled_engine_identity() -> Option<EngineIdentity> {
    let repository = env!("RGINE_BUILD_REPOSITORY").trim();
    let commit = env!("RGINE_BUILD_COMMIT").trim();
    if repository.is_empty() || !valid_commit(commit) {
        return None;
    }
    let dirty_diff_hash = match env!("RGINE_BUILD_DIRTY_HASH").trim() {
        "" => None,
        hash => Some(hash.to_owned()),
    };
    Some(EngineIdentity {
        repository: repository.to_owned(),
        commit: commit.to_owned(),
        dirty_diff_hash,
    })
}

fn server_name(project: &Path) -> String {
    let base = project
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project");
    let slug = base
        .chars()
        .filter_map(|character| {
            if character.is_ascii_alphanumeric() {
                Some(character.to_ascii_lowercase())
            } else if character == '-' || character == '_' {
                Some('_')
            } else {
                None
            }
        })
        .take(24)
        .collect::<String>();
    let hash = blake3::hash(project.as_os_str().to_string_lossy().as_bytes());
    format!(
        "rgine_{}_{}",
        if slug.is_empty() { "project" } else { &slug },
        &hash.to_hex()[..8]
    )
}

fn codex_config(path: &Path, server: &str, cli: &Path, args: &[String]) -> Result<(String, bool)> {
    let old = if path.exists() {
        fs::read_to_string(path).context("read Codex project configuration")?
    } else {
        String::new()
    };
    let parsed: toml::Value = if old.trim().is_empty() {
        toml::Value::Table(toml::Table::new())
    } else {
        toml::from_str(&old).context("parse Codex project configuration")?
    };
    if let Some(entry) = parsed
        .get("mcp_servers")
        .and_then(|servers| servers.get(server))
    {
        let command_matches = entry.get("command").and_then(toml::Value::as_str)
            == Some(cli.to_string_lossy().as_ref());
        let actual_args = entry
            .get("args")
            .and_then(toml::Value::as_array)
            .context("generated Codex server args must be an array")?
            .iter()
            .map(|value| value.as_str().context("Codex server args must be strings"))
            .collect::<Result<Vec<_>>>()?;
        let expected_args = args.iter().map(String::as_str).collect::<Vec<_>>();
        let normalized_actual = actual_args
            .iter()
            .copied()
            .filter(|arg| *arg != "--allow-engine-override")
            .collect::<Vec<_>>();
        let normalized_expected = expected_args
            .iter()
            .copied()
            .filter(|arg| *arg != "--allow-engine-override")
            .collect::<Vec<_>>();
        let actual_override = actual_args
            .iter()
            .filter(|arg| **arg == "--allow-engine-override")
            .count();
        let expected_override = expected_args
            .iter()
            .filter(|arg| **arg == "--allow-engine-override")
            .count();
        ensure!(
            actual_override <= 1 && expected_override <= 1,
            "duplicate engine override flag"
        );
        ensure!(
            command_matches && normalized_actual == normalized_expected,
            "Codex server {server} already exists with different settings; remove its table before relinking"
        );
        if actual_override == expected_override {
            return Ok((old, false));
        }
        let replacement = format_args(args);
        let mut updated = String::new();
        let mut in_table = false;
        let mut replaced = false;
        for line in old.split_inclusive('\n') {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_table = trimmed == format!("[mcp_servers.{server}]");
            }
            if in_table && trimmed.starts_with("args =") {
                ensure!(
                    !replaced,
                    "Codex server {server} has multiple args assignments"
                );
                updated.push_str(&format!("args = {replacement}\n"));
                replaced = true;
            } else {
                updated.push_str(line);
            }
        }
        ensure!(
            replaced,
            "Codex server {server} has no editable args assignment"
        );
        let _: toml::Value =
            toml::from_str(&updated).context("updated Codex MCP config is invalid")?;
        return Ok((updated, true));
    }

    let snippet = format!(
        "\n[mcp_servers.{server}]\ncommand = {}\nargs = {}\n",
        toml::Value::String(cli.display().to_string()),
        format_args(args)
    );
    let combined = format!("{old}{}", snippet);
    let _: toml::Value =
        toml::from_str(&combined).context("generated Codex MCP config is invalid")?;
    Ok((combined, true))
}

fn format_args(args: &[String]) -> String {
    let values = args
        .iter()
        .cloned()
        .map(toml::Value::String)
        .collect::<Vec<_>>();
    toml::Value::Array(values).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn git(directory: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(directory)
            .args(args)
            .output()
            .expect("run Git fixture command");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn engine_repo(root: &Path) -> PathBuf {
        let engine = root.join("engine");
        fs::create_dir_all(engine.join("crates/rgine")).unwrap();
        fs::write(
            engine.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/rgine\"]\n",
        )
        .unwrap();
        fs::write(
            engine.join("crates/rgine/Cargo.toml"),
            "[package]\nname=\"rgine\"\n",
        )
        .unwrap();
        git(&engine, &["init", "-q"]);
        git(
            &engine,
            &["config", "user.email", "rgine-test@example.invalid"],
        );
        git(&engine, &["config", "user.name", "Rgine Test"]);
        git(
            &engine,
            &[
                "remote",
                "add",
                "origin",
                "https://example.invalid/rgine.git",
            ],
        );
        git(&engine, &["add", "."]);
        git(
            &engine,
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "engine fixture",
                "-m",
                "Co-authored-by: Rgine Fixture Generator <rgine-fixture@example.invalid>",
            ],
        );
        engine
    }

    // Model a CLI built from this fixture's HEAD, independently of the repository
    // where the test runner was compiled.
    fn link_fixture(project: &Path, engine: &Path, cli: &Path, update: bool) -> Result<Value> {
        let (_, compiled) = inspect_engine(engine)?;
        link_checkout(project, Some(engine), update, false, cli, Some(compiled))
    }

    #[test]
    fn stale_or_unversioned_cli_cannot_write_a_pin() {
        let temp = tempdir().unwrap();
        let engine = engine_repo(temp.path());
        let project = temp.path().join("game");
        fs::create_dir(&project).unwrap();
        let cli = temp.path().join("rgine-cli");
        fs::write(&cli, "fixture executable").unwrap();
        let (_, compiled) = inspect_engine(&engine).unwrap();
        fs::write(engine.join("README.md"), "changed").unwrap();
        for source in [None, Some(compiled)] {
            assert!(link_checkout(&project, Some(&engine), false, true, &cli, source).is_err());
            assert!(!project.join("rgine.lock").exists());
            assert!(!project.join(".codex/config.toml").exists());
        }
    }

    #[test]
    fn repository_identity_redacts_ssh_user_and_rejects_embedded_credentials() {
        assert_eq!(
            safe_repository("git@github.com:org/rgine.git").unwrap(),
            "ssh://github.com/org/rgine.git"
        );
        assert!(safe_repository("https://token:secret@example.com/org/rgine.git").is_err());
        assert!(safe_repository("https://example.com/org/rgine.git?token=secret").is_err());
    }

    #[test]
    fn codex_link_updates_only_the_explicit_development_override() {
        let temp = tempdir().unwrap();
        let config = temp.path().join("config.toml");
        let cli = temp.path().join("rgine");
        fs::write(&cli, "fixture executable").unwrap();
        fs::write(&config, "[other]\nvalue = true\n").unwrap();
        let args = vec!["--project".into(), "/tmp/game".into(), "mcp".into()];
        let (normal, changed) = codex_config(&config, "rgine_game", &cli, &args).unwrap();
        assert!(changed);
        assert!(normal.contains("[other]\nvalue = true"));
        fs::write(&config, &normal).unwrap();

        let mut development_args = args.clone();
        development_args.insert(2, "--allow-engine-override".into());
        let (development, changed) =
            codex_config(&config, "rgine_game", &cli, &development_args).unwrap();
        assert!(changed);
        assert!(development.contains("--allow-engine-override"));
        assert!(development.contains("[other]\nvalue = true"));
        fs::write(&config, &development).unwrap();

        let (normal_again, changed) = codex_config(&config, "rgine_game", &cli, &args).unwrap();
        assert!(changed);
        assert!(!normal_again.contains("--allow-engine-override"));
    }

    #[test]
    fn release_lock_verification_requires_a_project_pin() {
        let temp = tempdir().unwrap();
        let project = temp.path().join("game");
        fs::create_dir(&project).unwrap();
        assert!(verify_project(&project, false, true).is_err());
    }

    #[test]
    fn link_pins_full_commit_and_creates_local_codex_connection() {
        let temp = tempdir().unwrap();
        let engine = engine_repo(temp.path());
        let project = temp.path().join("game");
        fs::create_dir(&project).unwrap();
        let cli = temp.path().join("rgine-cli");
        fs::write(&cli, "fixture executable").unwrap();

        let result = link_fixture(&project, &engine, &cli, false).unwrap();
        let lock = read_lock(&project).unwrap();
        assert_eq!(lock.commit, git(&engine, &["rev-parse", "HEAD"]));
        assert!(valid_commit(&lock.commit));
        assert_eq!(lock.repository, "https://example.invalid/rgine.git");
        assert_eq!(result["engine"]["commit"], lock.commit);
        assert_eq!(
            local_engine_path(&project).unwrap().unwrap(),
            engine.canonicalize().unwrap()
        );

        let config = fs::read_to_string(project.join(".codex/config.toml")).unwrap();
        assert!(config.contains("[mcp_servers.rgine_game_"));
        assert!(config.contains("command = "));
        assert!(!config.contains("--allow-engine-override"));
        let ignore = fs::read_to_string(project.join(".gitignore")).unwrap();
        assert!(ignore.contains("/.rgine/"));
        assert!(ignore.contains("/.codex/config.toml"));
    }

    #[test]
    fn lock_verification_reports_and_rejects_dirty_engine_source() {
        let temp = tempdir().unwrap();
        let engine = engine_repo(temp.path());
        let project = temp.path().join("game");
        fs::create_dir(&project).unwrap();
        let cli = temp.path().join("rgine-cli");
        fs::write(&cli, "fixture executable").unwrap();
        link_fixture(&project, &engine, &cli, false).unwrap();

        fs::write(engine.join("crates/rgine/src.rs"), "uncommitted source\n").unwrap();
        assert!(verify_project(&project, false, false).is_err());
        let report = verify_project(&project, true, false).unwrap();
        assert_eq!(report["override"], true);
        assert_eq!(report["dirty"], true);
        assert_eq!(report["dirtyDiffHash"].as_str().unwrap().len(), 64);
    }

    #[test]
    fn relinking_does_not_silently_change_the_pinned_commit() {
        let temp = tempdir().unwrap();
        let engine = engine_repo(temp.path());
        let project = temp.path().join("game");
        fs::create_dir(&project).unwrap();
        let cli = temp.path().join("rgine-cli");
        fs::write(&cli, "fixture executable").unwrap();
        link_fixture(&project, &engine, &cli, false).unwrap();

        fs::write(engine.join("README.md"), "new revision\n").unwrap();
        git(&engine, &["add", "README.md"]);
        git(
            &engine,
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "second engine revision",
                "-m",
                "Co-authored-by: Rgine Fixture Generator <rgine-fixture@example.invalid>",
            ],
        );
        assert!(link_fixture(&project, &engine, &cli, false).is_err());
        link_fixture(&project, &engine, &cli, true).unwrap();
        assert_eq!(
            read_lock(&project).unwrap().commit,
            git(&engine, &["rev-parse", "HEAD"])
        );
    }
}
