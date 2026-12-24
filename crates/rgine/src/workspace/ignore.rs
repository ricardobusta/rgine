//! Keeps generated files out of a game's version control.
use super::{Workspace, atomic_write};
use anyhow::{Result, ensure};
use rgine_runtime::Project;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const WORKSPACE: &str = "/.rgine/";
const SYMBOLS: &str = "/symbols/";

/// Rules of a new project. Folder rules apply only to the project root, so they never hide
/// authored files in `game/`.
const NEW_PROJECT: [(&str, &[&str]); 5] = [
    (
        "Builds, exports, caches, captures and logs of the engine",
        &[WORKSPACE],
    ),
    (
        "Settings and session records of this computer",
        &[
            "/.codex/config.toml",
            "/.claude/settings.local.json",
            "/.claude/projects/",
            "/.claude/transcripts/",
        ],
    ),
    (
        "Debug symbols of releases. Keep a private copy for each release that players can have",
        &[SYMBOLS],
    ),
    (
        "Exports to other folders",
        &[
            "/build/",
            "/builds/",
            "/dist/",
            "/export/",
            "/exports/",
            "*.apk",
            "*.ipa",
        ],
    ),
    (
        "Temporary files and test results. Replays in game/tests/ stay in version control",
        &[
            "/tmp/",
            "/temp/",
            "/test-results/",
            "*.tmp",
            "*.log",
            ".DS_Store",
            "Thumbs.db",
        ],
    ),
];

/// Add missing rules to `.gitignore` and keep the rest of the file.
pub(crate) fn add_rules(root: &Path, groups: &[(&str, &[&str])]) -> Result<()> {
    let path = root.join(".gitignore");
    ensure!(
        !path.is_symlink(),
        "project .gitignore must not be a symlink"
    );
    let mut content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let before = content.len();
    for (comment, rules) in groups {
        let missing: Vec<_> = rules
            .iter()
            .filter(|rule| !content.lines().any(|line| line.trim() == **rule))
            .copied()
            .collect();
        if missing.is_empty() {
            continue;
        }
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        if !comment.is_empty() {
            content.push_str(&format!("# {comment}\n"));
        }
        for rule in missing {
            content.push_str(rule);
            content.push('\n');
        }
    }
    if content.len() != before {
        atomic_write(&path, content.as_bytes())?;
    }
    Ok(())
}

pub(crate) fn add_new_project_rules(root: &Path) -> Result<()> {
    add_rules(root, &NEW_PROJECT)
}

pub(super) fn add_workspace_rule(root: &Path) -> Result<()> {
    add_rules(root, &[("", &[WORKSPACE])])
}

impl Workspace {
    /// Ignore the default symbols folder before a release writes to it.
    pub(crate) fn ignore_symbols(&self, project: &Project) -> Result<()> {
        let authored = project
            .sources
            .keys()
            .any(|path| path.starts_with("symbols/"));
        if authored || self.ignores(&self.0.join("symbols/probe")) == Some(true) {
            return Ok(());
        }
        add_rules(&self.0, &[("", &[SYMBOLS])])
    }

    /// Whether Git ignores a path. `None` without Git or a repository.
    fn ignores(&self, path: &Path) -> Option<bool> {
        let status = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args(["check-ignore", "--quiet", "--no-index", "--"])
            .arg(path)
            .output()
            .ok()?
            .status;
        match status.code() {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        }
    }

    /// Warn when an export inside the project would enter version control.
    pub(crate) fn export_warning(&self, output: &Path) -> Option<String> {
        let output = output.canonicalize().ok()?;
        let path = output.strip_prefix(&self.0).ok()?;
        if self.ignores(&output) != Some(false) {
            return None;
        }
        let path = slashes(path);
        Some(format!(
            "Git does not ignore the export {path}. Add /{path} to .gitignore, or export to .rgine/builds/"
        ))
    }

    /// List generated files that are in version control or that the next `git add` would include.
    pub(crate) fn version_control_warnings(&self, project: &Project) -> Vec<String> {
        let list = |options: &[&str]| -> Vec<String> {
            Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(["ls-files", "-z"])
                .args(options)
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| {
                    String::from_utf8_lossy(&output.stdout)
                        .split_terminator('\0')
                        .filter(|path| !project.sources.contains_key(*path))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let tracked = list(&["--cached"]);
        let untracked = list(&["--others", "--exclude-standard"]);
        // Each generated folder or file, with the number of its files in version control.
        let mut found = BTreeMap::new();
        for path in tracked.iter().chain(&untracked) {
            if let Some(generated) = generated(path) {
                found.entry(generated).or_insert(0);
            }
        }
        for path in &tracked {
            for (generated, count) in &mut found {
                if path == generated || (generated.ends_with('/') && path.starts_with(generated)) {
                    *count += 1;
                }
            }
        }
        found
            .into_iter()
            .map(|(path, count)| match count {
                0 => format!("Git does not ignore {path}, which holds generated files. Add /{path} to .gitignore"),
                _ => format!(
                    "{path} has generated files in version control ({count}). Add /{path} to .gitignore and run: git rm -r --cached -- \"{path}\""
                ),
            })
            .collect()
    }
}

/// The generated folder or package that holds a file, relative to the project.
fn generated(path: &str) -> Option<String> {
    let mut parts: Vec<_> = path.split('/').collect();
    let name = parts.pop()?;
    let folder = |parts: &[&str]| {
        if parts.is_empty() {
            path.to_owned()
        } else {
            parts.join("/") + "/"
        }
    };
    if let Some(root @ (".rgine" | "tmp" | "temp" | "test-results")) = parts.first().copied() {
        return Some(folder(&[root]));
    }
    // A game can have its own symbols folder, so look for the archive of a release.
    if parts.len() == 2 && parts[0] == "symbols" && name == "archive.json" {
        return Some(folder(&["symbols"]));
    }
    match name {
        // Players of web and desktop exports.
        "rgine_render_bg.wasm" => Some(folder(&parts)),
        "rgine-player" | "rgine-player.exe" => {
            let end = parts
                .iter()
                .position(|part| part.ends_with(".app"))
                .map(|app| app + 1)
                .or_else(|| (parts.last() == Some(&"bin")).then(|| parts.len() - 1))
                .unwrap_or(parts.len());
            Some(folder(&parts[..end]))
        }
        _ if name.ends_with(".apk") || name.ends_with(".ipa") => Some(path.to_owned()),
        _ => None,
    }
}

fn slashes(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::{Workspace, generated};
    use std::{fs, process::Command};

    #[test]
    fn generated_paths_name_the_whole_export() {
        for (path, expected) in [
            ("build/web/rgine_render_bg.wasm", Some("build/web/")),
            ("out/linux/bin/rgine-player", Some("out/linux/")),
            (
                "out/Game.app/Contents/MacOS/rgine-player",
                Some("out/Game.app/"),
            ),
            ("bin/rgine-player.exe", Some("bin/rgine-player.exe")),
            ("out/game.apk", Some("out/game.apk")),
            ("symbols/0123456789abcdef/archive.json", Some("symbols/")),
            ("symbols/cherry.png", None),
            (".rgine/builds/game.zip", Some(".rgine/")),
            ("game/tests/start.json", None),
            ("game/temp/town.json", None),
        ] {
            assert_eq!(generated(path).as_deref(), expected, "{path}");
        }
    }

    #[test]
    fn export_warning_respects_git_rules() {
        let root = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(root.path())
                .status()
                .unwrap()
                .success()
        );
        let workspace = Workspace::open(root.path()).unwrap();
        let custom = root.path().join("out.zip");
        fs::write(&custom, b"package").unwrap();
        assert!(
            workspace
                .export_warning(&custom)
                .unwrap()
                .contains("out.zip")
        );
        fs::write(root.path().join(".gitignore"), "/out.zip\n").unwrap();
        assert!(workspace.export_warning(&custom).is_none());
    }
}
