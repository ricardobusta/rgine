//! Engine checkouts on this computer: what each one uses, which games need it,
//! and removal of what no game needs.
mod installed;

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    time::Instant,
};

use crate::toolchain::{git_text, local_engine_path, project_pin, source_checkout_default};
pub use installed::remember;

/// Folders below a search root that can hold a game or an engine.
const SEARCH_DEPTH: usize = 4;
/// Folders below `target` that can hold another Cargo output folder.
const CARGO_DEPTH: usize = 3;
/// Intermediate files of a Cargo profile. The finished programs are beside them.
const INTERMEDIATE: [&str; 5] = ["build", "deps", "examples", "incremental", ".fingerprint"];
const CARGO_LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];

#[derive(Args)]
pub struct Options {
    /// Folder to search for games and engines. Repeat it for more folders. Defaults
    /// to the folder that holds this engine.
    #[arg(long, global = true)]
    search: Vec<PathBuf>,
    #[command(subcommand)]
    command: Request,
}

#[derive(Subcommand)]
enum Request {
    /// List the engines with their size and the projects that use each one, and update the
    /// installed engines file.
    List,
    /// Free the space of intermediate build files. Built programs and web players stay,
    /// so games keep working. The next build of that engine takes longer.
    Clean {
        /// Engines to clean. Defaults to all that were found.
        engines: Vec<PathBuf>,
        /// Delete the files. Without it the command only shows the plan.
        #[arg(long)]
        apply: bool,
    },
    /// Delete every engine that no project uses and that holds no unsaved work.
    Prune {
        /// Also delete engines that only inactive projects use.
        #[arg(long)]
        include_inactive: bool,
        /// Delete the engines. Without it the command only shows the plan.
        #[arg(long)]
        apply: bool,
    },
    /// Take a deleted or moved game out of the installed engines file.
    Forget { game: PathBuf },
    /// Delete an engine that no project uses.
    Remove {
        engine: PathBuf,
        /// Delete it even if inactive projects use it.
        #[arg(long)]
        include_inactive: bool,
        /// Delete the engine. Without it the command only shows the plan.
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Default)]
struct Found {
    engines: BTreeSet<PathBuf>,
    games: BTreeSet<PathBuf>,
    unreadable: Vec<PathBuf>,
}

struct Game {
    path: PathBuf,
    pin: Option<String>,
    linked: Option<PathBuf>,
    /// The engine that last ran in the game, when it links none.
    ran: Option<PathBuf>,
    problem: Option<String>,
    last_used: String,
    active: bool,
}

/// What decides if an engine can go.
struct Survey<'a> {
    games: &'a [Game],
    unreadable: &'a [PathBuf],
    running: &'a Path,
    include_inactive: bool,
}

#[derive(Default)]
struct Usage {
    total: u64,
    reclaimable: u64,
    folders: Vec<PathBuf>,
}

pub fn run(options: Options) -> Result<Value> {
    let file = installed::file().context("no user data folder for the installed engines file")?;
    run_from(options, &source_checkout_default(), &file)
}

fn run_from(options: Options, running: &Path, file: &Path) -> Result<Value> {
    if let Request::Forget { game } = &options.command {
        let game = game.canonicalize().unwrap_or_else(|_| game.clone());
        installed::update(file, |installed| {
            let known = installed.projects.len();
            installed.projects.retain(|project| project.path != game);
            ensure!(
                installed.projects.len() < known,
                "{} is not in the installed engines file",
                game.display()
            );
            Ok(())
        })?;
        return Ok(json!({"forgotten":game}));
    }
    let running = running.canonicalize().unwrap_or_else(|_| running.into());
    let roots = if options.search.is_empty() {
        vec![default_root(&running)]
    } else {
        options.search
    };
    let roots = roots
        .iter()
        .map(|root| {
            root.canonicalize()
                .with_context(|| format!("search folder {}", root.display()))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut found = Found::default();
    for root in &roots {
        search(root, SEARCH_DEPTH, &mut found);
    }
    if is_engine(&running) {
        found.engines.insert(running.clone());
    }
    let known = installed::read(file)?;
    for project in &known.projects {
        if project.path.is_dir() {
            search(&project.path, 0, &mut found);
        }
    }
    let mut games = Vec::new();
    for path in &found.games {
        let known = known.projects.iter().find(|project| project.path == *path);
        games.push(game(path, known));
    }
    for project in &known.projects {
        if !found.games.contains(&project.path) {
            // It could be on a disk that is not connected, so it only becomes inactive.
            games.push(Game {
                path: project.path.clone(),
                pin: project.commit.clone(),
                linked: None,
                ran: project.engine.clone(),
                problem: None,
                last_used: project.last_used.clone(),
                active: false,
            });
        }
    }
    for engine in &known.engines {
        if is_engine(&engine.path) {
            found.engines.insert(engine.path.clone());
        }
    }
    // A game can link an engine outside the searched folders.
    for linked in games
        .iter()
        .flat_map(|game| game.linked.iter().chain(&game.ran))
    {
        if is_engine(linked) {
            found.engines.insert(linked.clone());
        }
    }
    for engine in found.engines.clone() {
        found.engines.extend(worktrees(&engine));
    }

    let include_inactive = matches!(
        options.command,
        Request::Prune {
            include_inactive: true,
            ..
        } | Request::Remove {
            include_inactive: true,
            ..
        }
    );
    let survey = Survey {
        games: &games,
        unreadable: &found.unreadable,
        running: &running,
        include_inactive,
    };
    let engines = found.engines;
    let mut report = match options.command {
        Request::List => list(&engines, &survey),
        Request::Clean {
            engines: chosen,
            apply,
        } => {
            let chosen = if chosen.is_empty() {
                engines.clone()
            } else {
                chosen
                    .iter()
                    .map(|path| checkout(path))
                    .collect::<Result<_>>()?
            };
            clean(&chosen, apply)
        }
        Request::Prune { apply, .. } => prune(&engines, &survey, apply),
        Request::Remove { engine, apply, .. } => remove(&checkout(&engine)?, &survey, apply),
        Request::Forget { .. } => unreachable!("handled before the search"),
    }?;
    installed::update(file, |installed| {
        installed.replace(&engines, &games);
        Ok(())
    })?;
    report["installedEnginesFile"] = json!(file);
    report["searched"] = json!(roots);
    report["unreadable"] = json!(found.unreadable);
    Ok(report)
}

/// The folder beside this engine, or beside the game that holds this engine.
fn default_root(engine: &Path) -> PathBuf {
    let owner = engine
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == ".rgine"))
        .and_then(Path::parent)
        .unwrap_or(engine);
    owner.parent().unwrap_or(owner).to_path_buf()
}

fn is_engine(path: &Path) -> bool {
    path.join("Cargo.toml").is_file() && path.join("crates/rgine/Cargo.toml").is_file()
}

fn checkout(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("engine {}", path.display()))?;
    ensure!(is_engine(&path), "{} is not an engine", path.display());
    Ok(path)
}

fn folders(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // Symlinks are not folders here, so the search stays inside its root.
        if entry.file_type()?.is_dir() {
            folders.push(entry.path());
        }
    }
    Ok(folders)
}

fn search(path: &Path, depth: usize, found: &mut Found) {
    if is_engine(path) {
        found.engines.insert(path.to_path_buf());
        return;
    }
    let is_game = path.join("game.toml").is_file() || path.join("rgine.lock").is_file();
    let inside = if is_game {
        found.games.insert(path.to_path_buf());
        // Some games keep an engine of their own in the generated workspace.
        let workspace = path.join(".rgine");
        if !workspace.is_dir() {
            return;
        }
        folders(&workspace)
    } else if depth == 0 {
        return;
    } else {
        folders(path)
    };
    let Ok(inside) = inside else {
        found.unreadable.push(path.to_path_buf());
        return;
    };
    for folder in inside {
        if is_game {
            if is_engine(&folder) {
                found.engines.insert(folder);
            }
            continue;
        }
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with('.') && !matches!(&*name, "node_modules" | "target" | "Library") {
            search(&folder, depth - 1, found);
        }
    }
}

fn game(path: &Path, known: Option<&installed::Project>) -> Game {
    let pin = project_pin(path);
    let linked = local_engine_path(path);
    let problem = pin
        .as_ref()
        .err()
        .or(linked.as_ref().err())
        .map(|error| format!("{error:#}"));
    Game {
        path: path.to_path_buf(),
        pin: pin.ok().flatten(),
        linked: linked
            .ok()
            .flatten()
            .map(|path| path.canonicalize().unwrap_or(path)),
        ran: known.and_then(|project| project.engine.clone()),
        problem,
        // A game that was never seen before counts from today.
        last_used: known.map_or_else(installed::today, |project| project.last_used.clone()),
        active: known.is_none_or(|project| installed::recent(&project.last_used)),
    }
}

fn worktrees(engine: &Path) -> Vec<PathBuf> {
    git_text(engine, &["worktree", "list", "--porcelain"])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .filter_map(|path| Path::new(path).canonicalize().ok())
        .filter(|path| is_engine(path))
        .collect()
}

fn commit(engine: &Path) -> Option<String> {
    // A folder without its own `.git` would answer with the commit of an outer repository.
    engine.join(".git").exists().then_some(())?;
    git_text(engine, &["rev-parse", "--verify", "HEAD^{commit}"]).ok()
}

/// Why each game uses the engine.
fn used_by(engine: &Path, commit: Option<&str>, games: &[Game]) -> BTreeMap<PathBuf, &'static str> {
    games
        .iter()
        .filter_map(|game| {
            let reason = if engine.starts_with(&game.path) {
                "inside the game"
            } else if game.linked.as_deref() == Some(engine) {
                "linked"
            } else if game.linked.is_none() && game.ran.as_deref() == Some(engine) {
                "last ran in it"
            } else if game.pin.is_some() && game.pin.as_deref() == commit {
                "pinned commit"
            } else {
                return None;
            };
            Some((game.path.clone(), reason))
        })
        .collect()
}

fn list(engines: &BTreeSet<PathBuf>, survey: &Survey) -> Result<Value> {
    let mut commits = BTreeSet::new();
    let mut total = 0;
    let mut reclaimable = 0;
    let mut rows = Vec::new();
    for engine in engines {
        let commit = commit(engine);
        let usage = usage(engine);
        total += usage.total;
        reclaimable += usage.reclaimable;
        let used = used_by(engine, commit.as_deref(), survey.games);
        let active = used.keys().any(|path| {
            let mut games = survey.games.iter();
            games.any(|game| game.active && game.path == *path)
        });
        let kept = removable(engine, survey)
            .err()
            .map(|error| format!("{error:#}"));
        rows.push((
            usage.total,
            json!({
                "path":engine,
                "version":version(engine, commit.as_deref()),
                "commit":commit,
                "running":engine == survey.running,
                "use":if active { "active" } else if used.is_empty() { "none" } else { "inactive" },
                "removable":kept.is_none(),
                "keptBecause":kept,
                "size":size(usage.total),
                "cleanFrees":size(usage.reclaimable),
                "usedBy":used.iter().map(|(game, reason)| json!({"game":game,"reason":reason})).collect::<Vec<_>>(),
            }),
        ));
        commits.extend(commit);
    }
    rows.sort_by_key(|(bytes, _)| std::cmp::Reverse(*bytes));
    let games = survey
        .games
        .iter()
        .map(|game| {
            json!({
                "path":game.path,
                "pinnedCommit":game.pin,
                "pinInstalled":game.pin.as_ref().map(|pin| commits.contains(pin)),
                "engine":game.linked.as_ref().or(game.ran.as_ref()),
                "problem":game.problem,
                "lastUsed":game.last_used,
                "active":game.active,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "engines":rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>(),
        "games":games,
        "size":size(total),
        "cleanFrees":size(reclaimable),
    }))
}

fn version(engine: &Path, commit: Option<&str>) -> Option<String> {
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(engine.join("Cargo.toml")).ok()?).ok()?;
    let number = manifest
        .get("workspace")?
        .get("package")?
        .get("version")?
        .as_str()?;
    Some(match commit {
        Some(commit) => format!("{number}+{}", &commit[..7]),
        None => number.to_owned(),
    })
}

fn size(bytes: u64) -> Value {
    json!({"bytes":bytes, "text":format!("{:.1} GB", bytes as f64 / 1e9)})
}

fn clean(engines: &BTreeSet<PathBuf>, apply: bool) -> Result<Value> {
    let mut freed = 0;
    let mut rows = Vec::new();
    for engine in engines {
        let usage = usage(engine);
        let mut busy = Vec::new();
        let mut failed = Vec::new();
        if apply {
            for profile in &usage.folders {
                match clean_profile(profile) {
                    Ok(true) => {}
                    Ok(false) => busy.push(profile),
                    Err(error) => {
                        failed.push(json!({"folder":profile,"error":format!("{error:#}")}))
                    }
                }
            }
        }
        // Measure again, because a build in progress keeps its folder.
        let bytes = if apply {
            usage.total.saturating_sub(self::usage(engine).total)
        } else {
            usage.reclaimable
        };
        freed += bytes;
        rows.push(json!({
            "path":engine,
            "folders":usage.folders,
            "frees":size(bytes),
            "skippedBuilding":busy,
            "failed":failed,
        }));
    }
    Ok(json!({"applied":apply, "engines":rows, "frees":size(freed)}))
}

/// Delete the intermediate files, or return false while Cargo builds there.
fn clean_profile(profile: &Path) -> Result<bool> {
    let mut locks = Vec::new();
    for name in CARGO_LOCKS {
        let path = profile.join(name);
        if !path.is_file() {
            continue;
        }
        let lock = File::options().read(true).write(true).open(path)?;
        match lock.try_lock() {
            Ok(()) => locks.push(lock),
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
    for folder in intermediate(profile) {
        fs::remove_dir_all(&folder).with_context(|| folder.display().to_string())?;
    }
    Ok(true)
}

fn intermediate(profile: &Path) -> impl Iterator<Item = PathBuf> {
    INTERMEDIATE
        .iter()
        .map(|name| profile.join(name))
        .filter(|path| path.is_dir() && !path.is_symlink())
}

/// Cargo profile folders, such as `debug` and `wasm32-unknown-unknown/release`. Other
/// folders in `target` can hold captures and packages that no build restores.
fn profiles(folder: &Path, depth: usize, output: bool, found: &mut Vec<PathBuf>) {
    let output = output || folder.join("CACHEDIR.TAG").is_file();
    if output && folder.join(".fingerprint").is_dir() || folder.join(".cargo-lock").is_file() {
        found.push(folder.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    for inside in folders(folder).unwrap_or_default() {
        profiles(&inside, depth - 1, output, found);
    }
}

fn usage(engine: &Path) -> Usage {
    let mut folders = Vec::new();
    let target = engine.join("target");
    if !target.is_symlink() {
        profiles(&target, CARGO_DEPTH, false, &mut folders);
    }
    let mut seen = HashSet::new();
    let skipped = folders
        .iter()
        .flat_map(|profile| intermediate(profile))
        .collect::<HashSet<_>>();
    // Finished programs are hard links to intermediate files. Count them as kept.
    let kept = measure(engine, &skipped, &mut seen);
    let reclaimable = skipped
        .iter()
        .map(|folder| measure(folder, &HashSet::new(), &mut seen))
        .sum::<u64>();
    Usage {
        total: kept + reclaimable,
        reclaimable,
        folders,
    }
}

/// Stops at the limit or the deadline, so a very large folder does not take long.
fn builds_exceed(engine: &Path, limit: u64, deadline: Instant) -> bool {
    let target = engine.join("target");
    let mut found = Vec::new();
    if !target.is_symlink() {
        profiles(&target, CARGO_DEPTH, false, &mut found);
    }
    let mut pending = found
        .iter()
        .flat_map(|profile| intermediate(profile))
        .collect::<Vec<_>>();
    let mut seen = HashSet::new();
    let mut bytes = 0;
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() => pending.push(entry.path()),
                Ok(metadata) => bytes += file_space(&metadata, &mut seen),
                Err(_) => {}
            }
        }
        if bytes > limit {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
    }
    false
}

/// Disk space of a folder. Each hard-linked file counts once.
fn measure(folder: &Path, skipped: &HashSet<PathBuf>, seen: &mut HashSet<(u64, u64)>) -> u64 {
    let mut bytes = 0;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                let path = entry.path();
                if !skipped.contains(&path) {
                    pending.push(path);
                }
            } else {
                bytes += file_space(&metadata, seen);
            }
        }
    }
    bytes
}

#[cfg(unix)]
fn file_space(metadata: &fs::Metadata, seen: &mut HashSet<(u64, u64)>) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if metadata.nlink() > 1 && !seen.insert((metadata.dev(), metadata.ino())) {
        return 0;
    }
    metadata.blocks() * 512
}

#[cfg(not(unix))]
fn file_space(metadata: &fs::Metadata, _: &mut HashSet<(u64, u64)>) -> u64 {
    metadata.len()
}

/// The commit of an engine that is safe to delete, or the reason to keep it.
fn removable(engine: &Path, survey: &Survey) -> Result<String> {
    ensure!(
        engine != survey.running,
        "this command runs from {}",
        engine.display()
    );
    let commit =
        commit(engine).context("only an engine with its own Git checkout can be removed")?;
    let used = used_by(engine, Some(&commit), survey.games);
    let used = survey
        .games
        .iter()
        .filter(|game| game.active || !survey.include_inactive)
        .filter_map(|game| Some((&game.path, used.get(&game.path)?)))
        .collect::<Vec<_>>();
    ensure!(
        used.is_empty(),
        "projects use this engine: {}",
        used.iter()
            .map(|(game, reason)| format!("{} ({reason})", game.display()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    // An unreadable setting or folder could hide a game that needs this engine.
    if let Some(game) = survey.games.iter().find(|game| game.problem.is_some()) {
        bail!(
            "cannot tell which engine {} needs: {}",
            game.path.display(),
            game.problem.as_deref().unwrap_or_default()
        );
    }
    ensure!(
        survey.unreadable.is_empty(),
        "cannot search {} for games",
        survey.unreadable[0].display()
    );
    unsaved_work(engine, engine.join(".git").is_file())?;
    Ok(commit)
}

fn prune(engines: &BTreeSet<PathBuf>, survey: &Survey, apply: bool) -> Result<Value> {
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    let mut freed = 0;
    for engine in engines {
        match remove(engine, survey, apply) {
            Ok(report) => {
                freed += report["frees"]["bytes"].as_u64().unwrap_or_default();
                removed.push(report);
            }
            Err(error) => kept.push(json!({"path":engine,"reason":format!("{error:#}")})),
        }
    }
    Ok(json!({"applied":apply, "removes":removed, "keeps":kept, "frees":size(freed)}))
}

fn remove(engine: &Path, survey: &Survey, apply: bool) -> Result<Value> {
    let commit = removable(engine, survey)?;
    let linked = engine.join(".git").is_file();
    let frees = usage(engine).total;
    if apply {
        if linked {
            let main = PathBuf::from(git_text(
                engine,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?);
            let path = engine.to_str().context("engine path is not valid UTF-8")?;
            git_text(&main, &["worktree", "remove", path])?;
        } else {
            fs::remove_dir_all(engine).with_context(|| engine.display().to_string())?;
        }
    }
    Ok(json!({
        "applied":apply,
        "path":engine,
        "version":version(engine, Some(&commit)),
        "commit":commit,
        "frees":size(frees),
    }))
}

/// Fail when deleting the folder would lose something that is not kept elsewhere.
fn unsaved_work(engine: &Path, linked: bool) -> Result<()> {
    let status = git_text(engine, &["status", "--porcelain=v1", "--ignored"])?;
    let files = status
        .lines()
        .filter_map(|line| line.trim_start().split_once(' '))
        .map(|(_, path)| path.trim())
        .filter(|path| {
            let shared_tools = *path == ".toolchain" && engine.join(path).is_symlink();
            !shared_tools && *path != "target/" && !path.ends_with(".DS_Store")
        })
        .take(5)
        .collect::<Vec<_>>();
    ensure!(
        files.is_empty(),
        "the engine has files that Git does not keep: {}",
        files.join(", ")
    );
    let target = engine.join("target");
    let known =
        |name: &str| name.ends_with("-host") || name.starts_with('.') || name == "CACHEDIR.TAG";
    let mut builds = Vec::new();
    profiles(&target, 2, false, &mut builds);
    for entry in fs::read_dir(&target).into_iter().flatten() {
        let entry = entry?;
        let path = entry.path();
        ensure!(
            known(&entry.file_name().to_string_lossy())
                || builds.iter().any(|build| build.starts_with(&path)),
            "{} is not a build of the engine; move or delete it first",
            path.display()
        );
    }
    if linked {
        // The branches and commits stay in the main checkout.
        let kept = git_text(engine, &["for-each-ref", "--contains", "HEAD", "--count=1"])?;
        ensure!(
            !kept.is_empty(),
            "no branch keeps the commit of this engine"
        );
        return Ok(());
    }
    let trees = git_text(engine, &["worktree", "list", "--porcelain"])?;
    ensure!(
        trees
            .lines()
            .filter(|line| line.starts_with("worktree "))
            .count()
            == 1,
        "other worktrees depend on this checkout"
    );
    let local = git_text(
        engine,
        &[
            "log",
            "--oneline",
            "-3",
            "HEAD",
            "--branches",
            "--tags",
            "--not",
            "--remotes",
        ],
    )?;
    ensure!(
        local.is_empty(),
        "commits exist only in this engine:\n{local}"
    );
    let stash = git_text(engine, &["stash", "list"])?;
    ensure!(stash.is_empty(), "the engine has stashed changes");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::{TempDir, tempdir};

    struct Fixture {
        _temp: TempDir,
        root: PathBuf,
        main: PathBuf,
    }

    fn git(directory: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(directory)
            .args(["-c", "user.name=Rgine Test"])
            .args(["-c", "user.email=rgine-test@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn write(path: impl AsRef<Path>, content: &str) {
        fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// An engine with a second, older version in a worktree.
    fn fixture() -> Fixture {
        let temp = tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let main = root.join("engine");
        write(
            main.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.1.0\"\n",
        );
        write(main.join("crates/rgine/Cargo.toml"), "");
        write(main.join(".gitignore"), "/target/\n/references/\n");
        git(&main, &["init", "-q"]);
        git(&main, &["add", "."]);
        git(&main, &["commit", "-qm", "first"]);
        git(&main, &["worktree", "add", "-q", "-b", "old", "../old"]);
        git(&main, &["commit", "-qm", "second", "--allow-empty"]);
        Fixture {
            _temp: temp,
            root,
            main,
        }
    }

    fn build(engine: &Path) {
        let target = engine.join("target");
        write(target.join("CACHEDIR.TAG"), "");
        for profile in ["debug", "wasm32-unknown-unknown/release"] {
            let profile = target.join(profile);
            write(profile.join(".cargo-lock"), "");
            write(profile.join("deps/rgine-1"), &"x".repeat(100_000));
            write(profile.join("incremental/old/data"), &"x".repeat(100_000));
            fs::hard_link(profile.join("deps/rgine-1"), profile.join("rgine")).unwrap();
        }
        write(target.join("web-host/player.wasm"), "player");
    }

    impl Fixture {
        fn run(&self, command: Request) -> Result<Value> {
            run_from(
                Options {
                    search: vec![self.root.clone()],
                    command,
                },
                &self.main,
                &self.file(),
            )
        }

        fn file(&self) -> PathBuf {
            self.root.join("data/engines.json")
        }

        fn remove(&self, engine: &str, apply: bool) -> Result<Value> {
            let engine = self.root.join(engine);
            self.run(Request::Remove {
                engine,
                include_inactive: false,
                apply,
            })
        }

        fn rejects(&self, engine: &str, message: &str) {
            let error = self.remove(engine, true).unwrap_err().to_string();
            assert!(error.contains(message), "{error}");
            assert!(self.root.join(engine).exists());
        }

        fn used(&self, engine: &str) -> Value {
            let path = self.root.join(engine);
            let report = self.run(Request::List).unwrap();
            let engines = report["engines"].as_array().unwrap();
            let row = engines.iter().find(|row| row["path"] == json!(path));
            row.unwrap()["usedBy"].clone()
        }
    }

    #[test]
    fn games_need_their_linked_pinned_and_own_engines() {
        let fixture = fixture();
        let game = fixture.root.join("games/puzzle");
        write(game.join("game.toml"), "");
        assert_eq!(fixture.used("old"), json!([]));

        let old = fixture.root.join("old");
        let commit = commit(&old).unwrap();
        write(
            game.join("rgine.lock"),
            &format!(
                "format = 1\nrepository = \"https://example.invalid/rgine.git\"\ncommit = \"{commit}\"\n"
            ),
        );
        assert_eq!(fixture.used("old")[0]["reason"], "pinned commit");
        fixture.rejects("old", "projects use this engine");

        let link = toml::Value::String(old.display().to_string());
        write(
            game.join(".rgine/local.toml"),
            &format!("engine_path = {link}\n"),
        );
        assert_eq!(fixture.used("old")[0]["reason"], "linked");

        git(
            &fixture.main,
            &["clone", "-q", ".", "../games/puzzle/.rgine/engine"],
        );
        let own = "games/puzzle/.rgine/engine";
        assert_eq!(fixture.used(own)[0]["reason"], "inside the game");
        fixture.rejects(own, "projects use this engine");
    }

    fn pin(game: &Path, engine: &Path) {
        let commit = commit(engine).unwrap();
        write(game.join("game.toml"), "");
        write(
            game.join("rgine.lock"),
            &format!(
                "format = 1\nrepository = \"https://example.invalid/rgine.git\"\ncommit = \"{commit}\"\n"
            ),
        );
    }

    #[test]
    fn a_known_game_outside_the_search_keeps_its_engine() {
        let fixture = fixture();
        let elsewhere = tempdir().unwrap();
        let game = elsewhere.path().canonicalize().unwrap().join("game");
        pin(&game, &fixture.root.join("old"));
        installed::record(&fixture.file(), &game, &fixture.main).unwrap();
        fixture.rejects("old", "pinned commit");

        // The game could be on a disk that is not connected.
        fs::rename(&game, game.with_extension("away")).unwrap();
        fixture.rejects("old", "pinned commit");
        fixture.run(Request::Forget { game }).unwrap();
        fixture.remove("old", true).unwrap();
        assert!(
            !fs::read_to_string(fixture.file())
                .unwrap()
                .contains("/old\"")
        );
    }

    #[test]
    fn large_old_builds_are_reported_once_a_day_and_kept() {
        let fixture = fixture();
        build(&fixture.main);
        fixture.run(Request::List).unwrap();
        let check = |limit| installed::check_builds(&fixture.file(), &fixture.main, limit).unwrap();
        assert!(check(100_000));
        assert!(!check(100_000));
        let next_day = fs::read_to_string(fixture.file())
            .unwrap()
            .replace(&installed::today(), "2020-01-31");
        fs::write(fixture.file(), next_day).unwrap();
        assert!(!check(10_000_000));
        assert!(fixture.main.join("target/debug/deps/rgine-1").exists());
    }

    #[test]
    fn a_damaged_file_stops_every_removal_and_is_not_replaced() {
        let fixture = fixture();
        write(fixture.file(), "not a list");
        let prune = Request::Prune {
            include_inactive: true,
            apply: true,
        };
        assert!(fixture.run(prune).is_err());
        assert!(fixture.root.join("old").exists());
        assert!(installed::record(&fixture.file(), &fixture.root, &fixture.main).is_err());
        assert_eq!(fs::read_to_string(fixture.file()).unwrap(), "not a list");
    }

    #[test]
    fn the_file_shows_engines_that_only_inactive_projects_use() {
        let fixture = fixture();
        let game = fixture.root.join("game");
        pin(&game, &fixture.root.join("old"));
        let engine = |use_: &str| {
            fixture.run(Request::List).unwrap();
            let file: Value =
                serde_json::from_str(&fs::read_to_string(fixture.file()).unwrap()).unwrap();
            let engines = file["engines"].as_array().unwrap().clone();
            let old = engines
                .iter()
                .find(|row| row["path"] == json!(fixture.root.join("old")));
            assert_eq!(old.unwrap()["use"], use_);
        };
        engine("active");
        let today = installed::today();
        let old = fs::read_to_string(fixture.file())
            .unwrap()
            .replace(&today, "2020-01-31");
        fs::write(fixture.file(), old).unwrap();
        engine("inactive");
        fixture.rejects("old", "pinned commit");
        let prune = Request::Prune {
            include_inactive: true,
            apply: true,
        };
        fixture.run(prune).unwrap();
        assert!(!fixture.root.join("old").exists());
    }

    #[test]
    fn changing_the_version_of_a_game_reports_engines_left_unused() {
        let fixture = fixture();
        let game = fixture.root.join("game");
        let old = fixture.root.join("old");
        pin(&game, &old);
        fixture.run(Request::List).unwrap();
        let record = || installed::record(&fixture.file(), &game, &fixture.main).unwrap();
        record();
        assert!(record().is_empty());
        pin(&game, &fixture.main);
        assert_eq!(record(), [old]);
        assert!(record().is_empty());
    }

    #[test]
    fn prune_removes_only_what_the_list_calls_removable() {
        let fixture = fixture();
        git(
            &fixture.main,
            &["worktree", "add", "-q", "-b", "used", "../used"],
        );
        git(
            &fixture.root.join("used"),
            &["commit", "-qm", "third", "--allow-empty"],
        );
        git(
            &fixture.main,
            &["worktree", "add", "-q", "-b", "edited", "../edited", "old"],
        );
        write(fixture.root.join("edited/notes.md"), "draft");
        pin(&fixture.root.join("game"), &fixture.root.join("used"));

        let report = fixture.run(Request::List).unwrap();
        let rows = report["engines"].as_array().unwrap();
        let removable = rows.iter().filter(|row| row["removable"] == true);
        let paths = removable.map(|row| &row["path"]).collect::<Vec<_>>();
        assert_eq!(paths, [&json!(fixture.root.join("old"))]);

        fixture
            .run(Request::Prune {
                include_inactive: false,
                apply: false,
            })
            .unwrap();
        assert!(fixture.root.join("old").exists());
        let done = fixture
            .run(Request::Prune {
                include_inactive: false,
                apply: true,
            })
            .unwrap();
        assert_eq!(done["keeps"].as_array().unwrap().len(), 3);
        assert!(!fixture.root.join("old").exists());
        for kept in ["engine", "used", "edited"] {
            assert!(fixture.root.join(kept).exists());
        }
    }

    #[test]
    fn a_game_with_unreadable_settings_blocks_removal() {
        let fixture = fixture();
        write(fixture.root.join("game/game.toml"), "");
        write(fixture.root.join("game/rgine.lock"), "not a lock");
        fixture.rejects("old", "cannot tell which engine");
    }

    #[test]
    fn clean_keeps_programs_players_and_unknown_files() {
        let fixture = fixture();
        build(&fixture.main);
        let target = fixture.main.join("target");
        write(target.join("captures/build/picture.png"), "picture");
        let command = |apply| Request::Clean {
            engines: vec![fixture.main.clone()],
            apply,
        };
        let plan = fixture.run(command(false)).unwrap();
        assert!(target.join("debug/deps/rgine-1").exists());
        let done = fixture.run(command(true)).unwrap();
        // The linked programs stay, so only the incremental data counts.
        assert!(plan["frees"]["bytes"].as_u64().unwrap() >= 200_000);
        #[cfg(unix)]
        assert_eq!(plan["frees"], done["frees"]);
        for kept in ["debug", "wasm32-unknown-unknown/release"] {
            assert!(target.join(kept).join("rgine").exists());
            assert!(!target.join(kept).join("deps").exists());
            assert!(!target.join(kept).join("incremental").exists());
        }
        assert!(target.join("web-host/player.wasm").exists());
        assert!(target.join("captures/build/picture.png").exists());
    }

    #[test]
    fn clean_skips_a_folder_while_cargo_builds() {
        let fixture = fixture();
        build(&fixture.main);
        let debug = fixture.main.join("target/debug");
        let lock = File::open(debug.join(".cargo-lock")).unwrap();
        lock.lock().unwrap();
        let command = Request::Clean {
            engines: Vec::new(),
            apply: true,
        };
        let report = fixture.run(command).unwrap();
        assert!(debug.join("deps/rgine-1").exists());
        let engines = report["engines"].as_array().unwrap();
        let row = engines
            .iter()
            .find(|row| row["path"] == json!(fixture.main));
        assert_eq!(row.unwrap()["skippedBuilding"], json!([debug]));
    }

    #[test]
    fn remove_deletes_an_unused_worktree_and_keeps_its_branch() {
        let fixture = fixture();
        build(&fixture.root.join("old"));
        fixture.remove("old", false).unwrap();
        assert!(fixture.root.join("old").exists());
        fixture.remove("old", true).unwrap();
        assert!(!fixture.root.join("old").exists());
        git(&fixture.main, &["rev-parse", "--verify", "old"]);
    }

    #[test]
    fn remove_protects_the_running_engine_and_unsaved_work() {
        let fixture = fixture();
        fixture.rejects("engine", "runs from");
        let old = fixture.root.join("old");
        write(old.join("references/notes.md"), "private");
        fixture.rejects("old", "references/");
        fs::remove_dir_all(old.join("references")).unwrap();
        write(old.join("target/captures/picture.png"), "picture");
        fixture.rejects("old", "captures");
        fs::remove_dir_all(old.join("target")).unwrap();
        write(old.join("Cargo.toml"), "changed");
        fixture.rejects("old", "Cargo.toml");
    }

    #[test]
    fn remove_protects_commits_that_only_a_clone_has() {
        let fixture = fixture();
        git(&fixture.main, &["clone", "-q", ".", "../clone"]);
        let clone = fixture.root.join("clone");
        git(&clone, &["commit", "-qm", "local", "--allow-empty"]);
        fixture.rejects("clone", "commits exist only");
        git(&clone, &["reset", "-q", "--hard", "HEAD~1"]);
        fixture.remove("clone", true).unwrap();
        assert!(!clone.exists());
    }
}
