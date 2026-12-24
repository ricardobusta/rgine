//! Compile the native modules of a game into the programs that run it.
//!
//! The build files, programs and Cargo outputs go to the project's ignored
//! `.rgine/modules`. The engine checkout stays unchanged.
use crate::{export, toolchain, workspace::Workspace, workspace::atomic_write};
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use rgine_runtime::{CookTarget, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use toml::{Table, Value as Toml};

/// Versions of all crates in the players of this game. The game commits it.
pub const LOCK: &str = "rgine.modules.lock";
/// What a finished program contains. It stays beside the program.
const RECEIPT: &str = "rgine-modules.json";
const FOLDER: &str = ".rgine/modules";
const API: &str = "rgine-module-api";

#[derive(Subcommand)]
pub enum Request {
    /// Compile the modules into the test runner, or into the player of a target.
    Build(Build),
}

#[derive(Args, Clone, Copy, Default)]
pub struct Build {
    /// Build the player for web, windows, macos, linux, ios or android. Without it,
    /// build the program behind test, validate, capture, profile, soak and mcp.
    #[arg(long, value_parser = crate::cook::parse_target)]
    pub target: Option<CookTarget>,
    /// Build the development web player with the scene inspector.
    #[arg(long)]
    pub inspector: bool,
    /// Optimize the test runner, for example before `rgine profile`. Players
    /// are always optimized.
    #[arg(long)]
    pub release: bool,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Receipt {
    modules: BTreeMap<String, String>,
    lock: String,
    /// The engine source of the test runner. Players have their own receipt.
    engine: Option<Value>,
}

/// Whether the project has modules, without loading all of it.
pub fn declared(root: &Path) -> bool {
    fs::read_to_string(root.join("game.toml"))
        .ok()
        .and_then(|text| text.parse::<Table>().ok())
        .and_then(|manifest| Some(!manifest.get("modules")?.as_array()?.is_empty()))
        .unwrap_or(false)
}

fn folder(workspace: &Workspace, id: &str, path: &str) -> Result<PathBuf> {
    let folder = workspace.0.join(path);
    let inside = folder
        .canonicalize()
        .is_ok_and(|real| real == folder && folder.join("Cargo.toml").is_file());
    ensure!(
        inside,
        "module {id}: {path} is not the folder of a crate in this project"
    );
    Ok(folder)
}

fn cargo_manifest(folder: &Path) -> Result<Table> {
    let path = folder.join("Cargo.toml");
    let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    text.parse()
        .with_context(|| format!("parse {}", path.display()))
}

/// Every dependency table of a crate, including those of single targets.
fn dependencies(manifest: &Table) -> Vec<(&String, &Toml)> {
    let targets = manifest.get("target").and_then(Toml::as_table);
    let targets = targets.into_iter().flat_map(Table::values);
    [manifest]
        .into_iter()
        .chain(targets.filter_map(Toml::as_table))
        .flat_map(|scope| {
            ["dependencies", "build-dependencies"].map(|kind| scope.get(kind)?.as_table())
        })
        .flatten()
        .flatten()
        .collect()
}

/// Add the files of a crate and of the game crates it depends on.
fn collect(root: &Path, folder: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
    fn visit(folder: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let (path, kind) = (entry.path(), entry.file_type()?);
            let name = entry.file_name();
            // Cargo reads the lock file of the whole build instead.
            if name.to_string_lossy().starts_with('.') || name == "target" || name == "Cargo.lock" {
                continue;
            }
            ensure!(!kind.is_symlink(), "{} is a link", path.display());
            if kind.is_dir() {
                visit(&path, files)?;
            } else {
                files.insert(path);
            }
        }
        Ok(())
    }
    if !files.contains(&folder.join("Cargo.toml")) {
        visit(folder, files)?;
        for (name, dependency) in dependencies(&cargo_manifest(folder)?) {
            if let Some(path) = dependency.get("path").and_then(Toml::as_str) {
                let next = folder.join(path).canonicalize();
                let next = next.with_context(|| format!("dependency {name}"))?;
                ensure!(
                    next.starts_with(root),
                    "dependency {name} is outside the project"
                );
                collect(root, &next, files)?;
            }
        }
    }
    Ok(())
}

/// The files behind each module, by module ID.
fn module_files(
    workspace: &Workspace,
    project: &Project,
) -> Result<BTreeMap<String, BTreeSet<PathBuf>>> {
    let modules = project.manifest.modules.iter();
    modules
        .map(|module| {
            let id = &module.id;
            let path = module.path.as_deref();
            let path = path.with_context(|| format!("module {id} names no crate"))?;
            let mut files = BTreeSet::new();
            collect(&workspace.0, &folder(workspace, id, path)?, &mut files)
                .with_context(|| format!("module {id}"))?;
            Ok((id.clone(), files))
        })
        .collect()
}

/// Names of all module files, relative to the project.
pub fn watched(workspace: &Workspace, project: &Project) -> Result<Vec<String>> {
    let files = module_files(workspace, project)?;
    let files = files.values().flatten();
    files.map(|path| relative(&workspace.0, path)).collect()
}

fn relative(root: &Path, path: &Path) -> Result<String> {
    let path = path.strip_prefix(root)?.to_str();
    Ok(path.context("module path is not UTF-8")?.replace('\\', "/"))
}

/// Record the current source of each module in a project read from its folder.
pub fn attach(workspace: &Workspace, project: &mut Project) -> Result<()> {
    if project.manifest.modules.is_empty() {
        return Ok(());
    }
    let mut sources = BTreeMap::new();
    for (id, files) in module_files(workspace, project)? {
        let mut hash = blake3::Hasher::new();
        for path in files {
            hash.update(relative(&workspace.0, &path)?.as_bytes());
            hash.update(&[0]);
            hash.update(blake3::hash(&fs::read(path)?).as_bytes());
        }
        sources.insert(id, hash.finalize().to_hex().to_string());
    }
    project.set_module_sources(sources);
    Ok(())
}

/// Where the player folders of a project are, such as `web-host`.
pub fn players(workspace: &Workspace, engine: &Value) -> PathBuf {
    if declared(&workspace.0) {
        workspace.0.join(FOLDER).join("players")
    } else {
        engine_root(engine).join("target")
    }
}

fn engine_root(engine: &Value) -> PathBuf {
    engine["sourceRoot"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(toolchain::source_checkout_default)
}

fn receipt(workspace: &Workspace, project: &Project, engine: Option<Value>) -> Result<Receipt> {
    let lock = fs::read(workspace.0.join(LOCK)).ok();
    let lock = lock.with_context(|| {
        format!("the native modules of this project are not built, because {LOCK} is missing. Run `rgine modules build`")
    })?;
    Ok(Receipt {
        modules: project.module_sources.clone(),
        lock: blake3::hash(&lock).to_hex().to_string(),
        engine,
    })
}

/// Check that a program holds the modules in their current version.
fn check(folder: &Path, expected: &Receipt, command: &str) -> Result<()> {
    let found = fs::read(folder.join(RECEIPT))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Receipt>(&bytes).ok());
    ensure!(
        found.is_some(),
        "the native modules of this project are not built. Run `{command}`"
    );
    ensure!(
        found.as_ref() == Some(expected),
        "the native modules, their dependencies or the engine changed after the last build. Run `{command}`"
    );
    Ok(())
}

/// Reject a player that would run other game code than the project has.
pub fn check_player(workspace: &Workspace, project: &Project, host: &Path) -> Result<()> {
    if project.manifest.modules.is_empty() {
        return Ok(());
    }
    let expected = receipt(workspace, project, None)?;
    check(host, &expected, "rgine modules build --target TARGET")
}

/// Add the modules to an export's index and report. The hashes and the game's
/// commit stay out of the package.
pub fn describe(project: &Project, index: &mut Value) {
    if !project.manifest.modules.is_empty() {
        let mut set = project.module_set();
        for module in &mut set {
            module.as_object_mut().expect("object").remove("source");
        }
        index["modules"] = json!(set);
    }
}

/// The module sources for the report of an export. A release needs all of them
/// in a commit, so that the build can be repeated.
pub fn provenance(
    workspace: &Workspace,
    project: &Project,
    release: bool,
) -> Result<Option<Value>> {
    if project.manifest.modules.is_empty() {
        return Ok(None);
    }
    let mut paths = watched(workspace, project)?;
    paths.push(LOCK.into());
    paths.push("game.toml".into());
    let git = |args: &[&str]| -> Option<String> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&workspace.0)
            .args(args)
            .args(
                &paths[..if args[0] == "rev-parse" {
                    0
                } else {
                    paths.len()
                }],
            )
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then_some(text)
    };
    let commit = git(&["rev-parse", "--verify", "HEAD^{commit}"]);
    // Ignored files do not appear in the status, so ask for tracked ones too.
    let clean = git(&["ls-files", "--error-unmatch", "--"]).is_some()
        && git(&["status", "--porcelain=v1", "--"]).is_some_and(|text| text.is_empty());
    ensure!(
        !release || (clean && commit.is_some()),
        "a release needs game.toml, {LOCK} and all module sources in a clean Git commit of the game"
    );
    Ok(Some(json!({
        "modules": project.module_set(),
        "gameCommit": commit.map(|text| text.trim().to_owned()),
        "gameDirty": !clean,
    })))
}

/// Hand a command that simulates the game to the program with its modules.
/// Returns only when this program should run the command itself.
#[cfg(not(feature = "game-modules"))]
pub fn delegate(workspace: &Workspace, server: bool) -> Result<()> {
    if !declared(&workspace.0) {
        return Ok(());
    }
    let runner = match runner(workspace) {
        Ok(runner) => runner,
        Err(error) if server => {
            // The server still edits the project, and names the problem when a
            // tool needs the simulation.
            eprintln!("{error:#}. Then restart this server to simulate the game");
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let mut command = Command::new(runner);
    command.args(std::env::args_os().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec()).context("start the program with the native modules")
    }
    #[cfg(not(unix))]
    {
        let status = command
            .status()
            .context("start the program with the native modules")?;
        std::process::exit(status.code().unwrap_or(1));
    }
}

#[cfg(feature = "game-modules")]
pub fn delegate(_: &Workspace, _: bool) -> Result<()> {
    Ok(())
}

#[cfg(not(feature = "game-modules"))]
fn runner(workspace: &Workspace) -> Result<PathBuf> {
    let project = workspace.load()?;
    let folder = workspace.0.join(FOLDER).join("program");
    let expected = receipt(workspace, &project, Some(toolchain::running_engine()))?;
    check(&folder, &expected, "rgine modules build")?;
    Ok(folder.join(program("rgine")))
}

fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub fn build(workspace: &Workspace, engine: &Value, options: Build) -> Result<Value> {
    let project = workspace.load()?;
    ensure!(
        !project.manifest.modules.is_empty(),
        "game.toml declares no native modules"
    );
    ensure!(
        !options.inspector || options.target == Some(CookTarget::Web),
        "the scene inspector needs --target web"
    );
    project.check_modules(options.target.unwrap_or(CookTarget::current()))?;
    let root = engine_root(engine);
    let output = workspace.artifacts()?.join("modules");
    fs::create_dir_all(&output)?;
    let turn = fs::File::create(output.join("build.lock"))?;
    turn.lock()?;
    write_build_files(workspace, &project, &root, &output)?;
    resolve(workspace, &root, &output)?;
    let folder = match options.target {
        None => build_runner(&root, &output, options.release)?,
        Some(target) => build_player(&project, &root, &output, target, options.inspector)?,
    };
    // An edit during the build may or may not be in the program.
    let after = workspace.load()?;
    ensure!(
        after.module_sources == project.module_sources,
        "the native modules changed during the build. Run it again"
    );
    let identity = options.target.is_none().then(toolchain::running_engine);
    let receipt = receipt(workspace, &project, identity)?;
    atomic_write(&folder.join(RECEIPT), &serde_json::to_vec_pretty(&receipt)?)?;
    Ok(
        json!({"modules":project.module_set(), "target":options.target, "path":folder,
        "lock":LOCK, "revision":project.revision}),
    )
}

/// Keep the time stamp of an unchanged file, so that Cargo reuses its work.
fn write(path: &Path, content: &str) -> Result<()> {
    if fs::read(path).is_ok_and(|old| old == content.as_bytes()) {
        return Ok(());
    }
    fs::create_dir_all(path.parent().context("invalid build path")?)?;
    atomic_write(path, content.as_bytes())
}

fn local(path: &Path) -> Toml {
    Toml::Table(Table::from_iter([(
        "path".to_owned(),
        Toml::String(path.display().to_string()),
    )]))
}

fn strings(values: &[&str]) -> Toml {
    Toml::Array(values.iter().map(|&value| value.into()).collect())
}

/// Check a module crate and return its package name.
fn package_name(id: &str, folder: &Path) -> Result<String> {
    let manifest = cargo_manifest(folder)?;
    let all = dependencies(&manifest);
    let api = all.iter().find(|(name, _)| *name == API);
    let (_, api) = api.with_context(|| format!("module {id} does not depend on {API}"))?;
    let version = api.as_str().or_else(|| api.get("version")?.as_str());
    let version = version
        .with_context(|| format!("module {id}: write the version of {API}, such as \"1\""))?;
    let major = version.trim_start_matches(['^', '=', '~', ' ']);
    ensure!(
        major.split('.').next() == Some("1"),
        "module {id} uses {API} {version}, this engine provides version 1"
    );
    ensure!(
        api.get("path").is_none() && api.get("git").is_none(),
        "module {id}: name only the version of {API}. The build uses the pinned engine"
    );
    let name = manifest
        .get("package")
        .and_then(|package| package.get("name"));
    let name = name.and_then(Toml::as_str);
    Ok(name
        .with_context(|| format!("module {id} has no package name"))?
        .to_owned())
}

fn write_build_files(
    workspace: &Workspace,
    project: &Project,
    engine: &Path,
    output: &Path,
) -> Result<()> {
    let mut crates = Table::new();
    let mut entries = String::new();
    for (index, module) in project.manifest.modules.iter().enumerate() {
        let id = &module.id;
        let folder = folder(workspace, id, module.path.as_deref().unwrap_or_default())?;
        let mut dependency = local(&folder);
        dependency
            .as_table_mut()
            .expect("table")
            .insert("package".into(), package_name(id, &folder)?.into());
        crates.insert(format!("module_{index}"), dependency);
        entries += &format!(
            "    rgine_runtime::LinkedModule {{\n        module: &module_{index}::MODULE,\n        source: \"{}\",\n    }},\n",
            project.module_sources[id]
        );
    }
    let generated = "// Generated by `rgine modules build`.\n";
    write(
        &output.join("modules.rs"),
        &format!(
            "{generated}static MODULES: [rgine_runtime::LinkedModule; {}] = [\n{entries}];\n\n\
             #[unsafe(no_mangle)]\nfn rgine_game_modules() -> &'static [rgine_runtime::LinkedModule] {{\n    &MODULES\n}}\n",
            project.manifest.modules.len()
        ),
    )?;

    // The profiles and patches of the engine workspace apply only there.
    let source = cargo_manifest(engine)?;
    let mut patches =
        Table::from_iter([(API.to_owned(), local(&engine.join("crates/module-api")))]);
    let patched = source.get("patch").and_then(|patch| patch.get("crates-io"));
    for (name, patch) in patched.and_then(Toml::as_table).into_iter().flatten() {
        let path = patch.get("path").and_then(Toml::as_str);
        let path = path.with_context(|| format!("unsupported engine patch {name}"))?;
        patches.insert(name.clone(), local(&engine.join(path)));
    }
    let mut root = Table::new();
    root.insert(
        "workspace".into(),
        Table::from_iter([
            ("members".to_owned(), strings(&["runner", "player"])),
            ("resolver".to_owned(), "3".into()),
        ])
        .into(),
    );
    root.insert(
        "patch".into(),
        Table::from_iter([("crates-io".to_owned(), patches.into())]).into(),
    );
    let profiles = source.get("profile").and_then(Toml::as_table);
    let mut profiles = profiles.cloned().unwrap_or_default();
    // Enough for a panic message with its line, in half the disk space.
    let lines = Table::from_iter([("debug".to_owned(), "line-tables-only".into())]);
    profiles.entry("dev").or_insert(lines.into());
    root.insert("profile".into(), profiles.into());
    write(&output.join("Cargo.toml"), &toml::to_string(&root)?)?;

    let member = |name: &str, engine_crate: &str| {
        let mut dependencies = crates.clone();
        for (name, path) in [
            ("rgine-runtime", "crates/runtime"),
            (
                engine_crate,
                &format!("crates/{}", engine_crate.trim_start_matches("rgine-")),
            ),
        ] {
            let mut dependency = local(&engine.join(path));
            let table = dependency.as_table_mut().expect("table");
            table.insert("features".into(), strings(&["game-modules"]));
            table.insert("default-features".into(), false.into());
            dependencies.insert(name.into(), dependency);
        }
        dependencies.insert("anyhow".into(), "1".into());
        let package = Table::from_iter([
            ("name".to_owned(), name.into()),
            ("version".to_owned(), "0.0.0".into()),
            ("edition".to_owned(), "2024".into()),
            ("publish".to_owned(), false.into()),
        ]);
        Table::from_iter([
            ("package".to_owned(), package.into()),
            ("dependencies".to_owned(), dependencies.into()),
        ])
    };
    let main = |run: &str| {
        format!(
            "{generated}#[path = \"../../modules.rs\"]\nmod modules;\n\nfn main() -> anyhow::Result<()> {{\n    {run}()\n}}\n"
        )
    };
    let binary = |name: &str, path: &str, features: &[&str]| {
        Toml::Array(vec![
            Table::from_iter([
                ("name".to_owned(), name.into()),
                ("path".to_owned(), path.into()),
                ("required-features".to_owned(), strings(features)),
            ])
            .into(),
        ])
    };
    let mut runner = member("rgine-game-runner", "rgine");
    runner.insert("bin".into(), binary("rgine", "src/main.rs", &[]));
    write(
        &output.join("runner/Cargo.toml"),
        &toml::to_string(&runner)?,
    )?;
    write(&output.join("runner/src/main.rs"), &main("rgine::main"))?;

    let mut player = member("rgine-game-player", "rgine-render");
    let features = [
        "physics-2d",
        "physics-3d",
        "desktop-player",
        "android-player",
        "scene-inspector",
    ];
    player.insert(
        "features".into(),
        features
            .iter()
            .map(|&name| (name.to_owned(), strings(&[&format!("rgine-render/{name}")])))
            .collect::<Table>()
            .into(),
    );
    player.insert(
        "lib".into(),
        Table::from_iter([("name".to_owned(), "rgine_game".into())]).into(),
    );
    player.insert(
        "bin".into(),
        binary("rgine-player", "src/main.rs", &["desktop-player"]),
    );
    write(
        &output.join("player/Cargo.toml"),
        &toml::to_string(&player)?,
    )?;
    write(
        &output.join("player/src/main.rs"),
        &main("rgine_render::desktop_player::run"),
    )?;
    write(
        &output.join("player/src/lib.rs"),
        &format!(
            "{generated}#[path = \"../../modules.rs\"]\nmod modules;\n\nextern crate rgine_render;\n"
        ),
    )
}

fn cargo(engine: &Path) -> Command {
    let mut command = if cfg!(windows) {
        Command::new("cargo")
    } else {
        Command::new(engine.join("tools/cargo"))
    };
    command.current_dir(engine);
    command
}

/// The CLI prints its own report to standard output, and the MCP server uses it
/// for messages, so build output goes to standard error.
fn run(command: &mut Command, what: &str) -> Result<()> {
    let status = command
        .stdin(Stdio::null())
        .stdout(std::io::stderr())
        .status()
        .with_context(|| format!("{what} could not start"))?;
    ensure!(status.success(), "{what} failed. Its messages are above");
    Ok(())
}

/// Bring the game's lock file up to date. Crates of the engine always have the
/// versions that the engine pins. Other crates keep theirs until the game
/// changes them.
fn resolve(workspace: &Workspace, engine: &Path, output: &Path) -> Result<()> {
    let game = workspace.0.join(LOCK);
    ensure!(!game.is_symlink(), "{LOCK} must be a regular file");
    let packages = |path: &Path| -> Result<Vec<Toml>> {
        let lock: Table = fs::read_to_string(path)?
            .parse()
            .with_context(|| format!("parse {}", path.display()))?;
        let list = lock.get("package").and_then(Toml::as_array);
        Ok(list.cloned().unwrap_or_default())
    };
    let key = |package: &Toml| {
        let text = |name: &str| package.get(name).and_then(Toml::as_str).map(str::to_owned);
        (text("name"), text("version"), text("source"))
    };
    let mut merged = packages(&engine.join("Cargo.lock"))?;
    if game.is_file() {
        let known: BTreeSet<_> = merged.iter().map(key).collect();
        merged.extend(
            packages(&game)?
                .into_iter()
                .filter(|package| !known.contains(&key(package))),
        );
    }
    let merged = Table::from_iter([
        ("version".to_owned(), 4.into()),
        ("package".to_owned(), merged.into()),
    ]);
    let lock = output.join("Cargo.lock");
    fs::write(&lock, toml::to_string(&merged)?)?;
    let update = || {
        let mut command = cargo(engine);
        command.args(["update", "--workspace", "--manifest-path"]);
        command.arg(output.join("Cargo.toml"));
        command
    };
    let offline = update().arg("--offline").output()?;
    if !offline.status.success() {
        run(&mut update(), "resolving the crates of the native modules")?;
    }
    let resolved = fs::read(&lock)?;
    if fs::read(&game).ok().as_ref() != Some(&resolved) {
        atomic_write(&game, &resolved)?;
        eprintln!("Updated {LOCK}. Commit it with the game");
    }
    Ok(())
}

fn build_runner(engine: &Path, output: &Path, release: bool) -> Result<PathBuf> {
    let folder = output.join("program");
    invalidate(&folder)?;
    let mut command = cargo(engine);
    command
        .args(["build", "--locked", "-p", "rgine-game-runner"])
        .arg("--manifest-path")
        .arg(output.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(output.join("target"));
    if release {
        command.arg("--release");
    }
    run(&mut command, "the build of the native modules")?;
    let name = program("rgine");
    let built = output
        .join("target")
        .join(if release { "release" } else { "debug" })
        .join(&name);
    // A running program can keep its old file.
    let fresh = folder.join(format!("{name}.new"));
    fs::copy(built, &fresh)?;
    let current = folder.join(&name);
    if cfg!(windows) {
        // Windows can move the program of a running server, but not replace it.
        let _ = fs::rename(&current, folder.join("rgine.old.exe"));
    }
    fs::rename(fresh, current)?;
    Ok(folder)
}

fn invalidate(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    match fs::remove_file(folder.join(RECEIPT)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// The engine's own build scripts make the player, with the generated crate in
/// place of the engine's.
fn build_player(
    project: &Project,
    engine: &Path,
    output: &Path,
    target: CookTarget,
    inspector: bool,
) -> Result<PathBuf> {
    let name = json!(target);
    let name = name.as_str().context("invalid target")?;
    let features = project.web_features();
    let host = format!("{name}{}-host", if inspector { "-inspector" } else { "" });
    let mut folder = output.join("players").join(host);
    if !features.is_empty() {
        folder.push(features);
    }
    invalidate(&folder)?;
    let script = engine.join(format!("tools/build-{name}"));
    let mut command = if cfg!(windows) {
        let mut command = Command::new("bash");
        command.arg(script);
        command
    } else {
        Command::new(script)
    };
    if inspector {
        command.arg("--inspector");
    }
    if !features.is_empty() {
        command.arg(features);
    }
    command.env("RGINE_GAME_MODULES", output);
    run(&mut command, "the player build")?;
    if !folder.is_dir() || export::list_files(&folder)?.is_empty() {
        bail!("the player build left no files in {}", folder.display());
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_crates_name_the_interface_version() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let check = |dependency: &str| {
            let text = format!("[package]\nname = \"counter\"\n[dependencies]\n{dependency}\n");
            fs::write(folder.path().join("Cargo.toml"), text).unwrap();
            package_name("counter", folder.path()).map_err(|error| error.to_string())
        };
        for valid in ["\"1\"", "\"^1.0\"", "{ version = \"=1.0.0\" }"] {
            assert_eq!(check(&format!("{API} = {valid}")).unwrap(), "counter");
        }
        for (dependency, reason) in [
            ("", "does not depend on"),
            ("rgine-module-api = \"2\"", "this engine provides version 1"),
            (
                "rgine-module-api = \"10\"",
                "this engine provides version 1",
            ),
            ("rgine-module-api = { path = \"x\" }", "write the version"),
            (
                "rgine-module-api = { version = \"1\", path = \"x\" }",
                "uses the pinned engine",
            ),
        ] {
            let error = check(dependency).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        Ok(())
    }
}
