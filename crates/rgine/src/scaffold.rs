//! Commands that start a project and add or move its files.
use crate::workspace::{Batch, Change, Workspace, ignore::add_new_project_rules};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use rgine_runtime::{Components, Project};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const SCENE: &str = r#"{
  "version": 1,
  "id": "main",
  "script": "game/scripts/main.rhai",
  "ambient": [0.03, 0.05, 0.09],
  "entities": []
}
"#;

const SCRIPT: &str = r#"// Runs 60 times per second. Return the state that the next tick receives.
fn update(state, event) {
    if event.phase == "enter" {
        state = #{presses: 0};
    }
    if "start" in event.input.actions {
        state.presses += 1;
    }
    state.label = `Pressed ${state.presses} times`;
    #{state: state}
}
"#;

const HUD: &str = r#"<style>
.label{position:absolute;left:24px;top:24px;width:320px;height:32px;color:#ffffff;font-size:20px}
.start{position:absolute;left:24px;top:72px;width:120px;height:44px;background:#2d6cdf;color:#ffffff;font-size:18px}
</style>
<div data-safe-area>
  <p class="label" data-bind="label"></p>
  <button class="start" data-action="start">Press</button>
</div>
"#;

const REPLAY: &str = r#"{
  "seed": 1,
  "steps": [
    {"expect": {"/state/presses": 0}},
    {"input": {"actions": ["start"]}, "expect": {"/state/presses": 1}}
  ]
}
"#;

#[derive(Args)]
pub struct New {
    /// Folder of the new project. It can exist, for example as an empty Git repository.
    folder: PathBuf,
    /// Defaults to the folder's name.
    #[arg(long)]
    name: Option<String>,
}

/// Write a small working project in the recommended layout.
pub fn new(options: New) -> Result<Value> {
    let folder = std::path::absolute(options.folder)?;
    let name = match options.name {
        Some(name) => name,
        None => folder
            .file_name()
            .and_then(|name| name.to_str())
            .context("pass --name for this folder")?
            .to_owned(),
    };
    ensure!(!name.trim().is_empty(), "the project needs a name");
    let manifest = format!(
        r#"version = 1
name = {}
description = "Describe the game for the people and agents who work on it."
entry = "main"
actions = ["start"]

[scenes]
main = "game/scenes/main.json"

[assets]
ui-main = {{ path = "game/ui/main.html" }}

[tests]
start = "game/tests/start.json"
"#,
        toml_edit::Value::from(name.as_str())
    );
    let files = [
        ("game.toml", manifest.as_str()),
        ("game/scenes/main.json", SCENE),
        ("game/scripts/main.rhai", SCRIPT),
        ("game/ui/main.html", HUD),
        ("game/tests/start.json", REPLAY),
    ];
    let project = Project::read(|path| {
        let file = files.iter().find(|(name, _)| *name == path);
        Ok(file.context("missing template file")?.1.into())
    })?;
    for (path, _) in files {
        ensure!(
            fs::symlink_metadata(folder.join(path)).is_err(),
            "{} already exists",
            folder.join(path).display()
        );
    }
    fs::create_dir_all(&folder)?;
    add_new_project_rules(&folder)?;
    for (path, content) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("file inside the project"))?;
        fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(content.as_bytes()))
            .with_context(|| path.display().to_string())?;
    }
    Workspace::open(&folder)?.artifacts()?;
    Ok(json!({
        "project":folder, "name":name, "revision":project.revision,
        "files":files.map(|(path, _)| path),
        "next":["rgine --project PROJECT link", "rgine --project PROJECT test --scenario start",
            "rgine --project PROJECT preview"]
    }))
}

#[derive(Args)]
pub struct Create {
    #[command(subcommand)]
    kind: Kind,
    /// Show the changes without writing them.
    #[arg(long, global = true)]
    plan: bool,
}

#[derive(Subcommand)]
enum Kind {
    /// Create a scene and its script.
    Scene {
        id: String,
        /// Defaults to game/scenes/ID.json, or to the root in a project without game/.
        #[arg(long)]
        path: Option<String>,
        /// A new path, or a registered script to share. Defaults to game/scripts/ID.rhai.
        #[arg(long)]
        script: Option<String>,
    },
    /// Create a script and make a scene use it.
    Script {
        path: String,
        #[arg(long)]
        scene: String,
    },
    /// Create an empty prefab.
    Prefab {
        id: String,
        /// Defaults to game/prefabs/ID.json, or to the root in a project without game/.
        #[arg(long)]
        path: Option<String>,
    },
    /// Create the HUD of a scene.
    Hud {
        scene: String,
        /// Defaults to game/ui/SCENE.html, or to the root in a project without game/.
        #[arg(long)]
        path: Option<String>,
    },
}

pub fn create(workspace: &Workspace, options: Create) -> Result<Value> {
    let change = match options.kind {
        Kind::Scene { id, path, script } => Change::CreateScene {
            scene: id,
            path,
            script,
        },
        Kind::Script { path, scene } => Change::CreateScript {
            scene,
            path,
            content: None,
        },
        Kind::Prefab { id, path } => Change::CreatePrefab {
            prefab: id,
            path,
            components: Components::default(),
        },
        Kind::Hud { scene, path } => Change::CreateHud {
            scene,
            path,
            content: None,
        },
    };
    run(workspace, change, options.plan)
}

#[derive(Args)]
pub struct Move {
    /// Registered path relative to the project.
    from: String,
    /// New path, or a folder that ends with a slash.
    to: String,
    /// Show the changes without writing them.
    #[arg(long)]
    plan: bool,
}

pub fn move_file(workspace: &Workspace, options: Move) -> Result<Value> {
    let Move { from, mut to, plan } = options;
    if to.ends_with('/') {
        let name = Path::new(&from).file_name().and_then(|name| name.to_str());
        to.push_str(name.context("expected a file to move")?);
    }
    run(workspace, Change::MoveFile { from, to }, plan)
}

fn run(workspace: &Workspace, change: Change, plan: bool) -> Result<Value> {
    workspace.run_batch(
        Batch {
            changes: vec![change],
        },
        plan,
    )
}
