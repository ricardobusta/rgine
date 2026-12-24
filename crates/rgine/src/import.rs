//! Versioned source adapters prepare ordinary revision-checked project edits.
mod godot;
mod unity;
mod unreal;

use crate::workspace::{
    Batch, BatchCommit, Change, Workspace, new_operation, uses_layout, validate_import_scene_id,
};
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Component, Path},
};

const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_REPORT_BYTES: usize = 64 * 1024 * 1024;
const ADAPTER_VERSION: u32 = 1;

#[derive(Clone, Copy, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
enum Adapter {
    Godot,
    Unity,
    Unreal,
}

impl Adapter {
    fn extension(self, path: &Path) -> bool {
        path.extension().is_some_and(|ext| match self {
            Self::Godot => ext == "tscn",
            Self::Unity => ext == "prefab" || ext == "unity",
            Self::Unreal => ext == "gltf" || ext == "glb",
        })
    }

    fn id_prefix(self) -> &'static str {
        match self {
            Self::Godot => "gd",
            Self::Unity => "unity",
            Self::Unreal => "unreal",
        }
    }
}

#[derive(Args)]
pub struct Options {
    #[arg(long, value_enum)]
    adapter: Adapter,
    /// Project-relative path to the original source file.
    #[arg(long)]
    source: String,
    #[arg(long)]
    adapter_version: u32,
    #[arg(long)]
    scene: String,
    /// Folder for a new scene, which gets scenes/ and scripts/ inside it. Later
    /// imports of the scene follow its registered files.
    #[arg(long)]
    folder: Option<String>,
    #[arg(long, conflicts_with = "apply", required_unless_present = "apply")]
    plan: bool,
    #[arg(long)]
    apply: bool,
    /// Require the source digest returned by a previous plan.
    #[arg(long, requires = "apply")]
    source_hash: Option<String>,
    /// Require the starting revision returned by a previous plan.
    #[arg(long, requires = "apply")]
    revision: Option<String>,
}

#[derive(Deserialize)]
struct Node {
    name: String,
    key: String,
    parent: Option<String>,
    position: [f32; 3],
    #[serde(default)]
    properties: BTreeMap<String, Value>,
}

struct Mapping {
    nodes: Vec<Node>,
    findings: Vec<Finding>,
}

#[derive(Deserialize, Serialize)]
struct Finding {
    location: String,
    source: String,
    action: String,
}

impl Finding {
    fn unsupported(location: String, source: impl Into<String>, action: &'static str) -> Self {
        Self {
            location,
            source: source.into(),
            action: action.into(),
        }
    }
}

/// Bounds the report, which repeats a node's path in each of its findings.
#[derive(Default)]
struct ReportSize {
    counted: usize,
    bytes: usize,
}

impl ReportSize {
    fn check(&mut self, findings: &[Finding]) -> Result<()> {
        for finding in &findings[self.counted..] {
            self.bytes += finding.location.len() + finding.source.len() + finding.action.len();
        }
        self.counted = findings.len();
        ensure!(
            self.bytes <= MAX_REPORT_BYTES,
            "import report exceeds 64 MiB. Split the source into smaller scenes."
        );
        Ok(())
    }
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn read_source(workspace: &Workspace, name: &str) -> Result<Vec<u8>> {
    let path = workspace.source(name)?;
    ensure!(
        path == workspace.0.join(name) && !path.starts_with(workspace.0.join(".rgine")),
        "import source must be an original file inside the project"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((MAX_SOURCE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_SOURCE_BYTES, "source exceeds 4 MiB");
    Ok(bytes)
}

fn read_sidecar(workspace: &Workspace, name: &str) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(workspace.0.join(name)) {
        Ok(_) => read_source(workspace, name).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
    .with_context(|| name.to_owned())
}

fn source_digest(bytes: &[u8], sidecar: Option<&[u8]>) -> String {
    if let Some(sidecar) = sidecar {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
        hasher.update(sidecar);
        return hasher.finalize().to_hex().to_string();
    }
    digest(bytes)
}

fn fingerprint(document: &Value) -> Result<String> {
    let mut unsigned = document.clone();
    // The script can move without counting as an edit of the scene. This name
    // also keeps the fingerprints of scenes imported before files could move.
    let id = document["id"].as_str().context("invalid import scene ID")?;
    unsigned["script"] = json!(format!("import-{id}.rhai"));
    unsigned["data"]["rgineImport"]
        .as_object_mut()
        .context("invalid import provenance")?
        .remove("fingerprint");
    Ok(digest(&serde_json::to_vec(&unsigned)?))
}

pub fn run(workspace: &Workspace, options: Options) -> Result<Value> {
    let source = Path::new(&options.source);
    ensure!(
        source
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
            && options.adapter.extension(source),
        "expected a project-relative source path supported by the selected adapter"
    );
    ensure!(
        options.adapter_version == ADAPTER_VERSION,
        "unsupported adapter version"
    );

    let unity_sidecar = format!("{}.meta", options.source);
    let unreal_sidecar = source.with_extension("json");
    let unreal_sidecar = unreal_sidecar
        .to_str()
        .context("invalid Unreal sidecar path")?;
    let read_metadata = || match options.adapter {
        Adapter::Godot => Ok(None),
        Adapter::Unity => read_sidecar(workspace, &unity_sidecar),
        Adapter::Unreal => read_sidecar(workspace, unreal_sidecar),
    };
    let read_input =
        || read_source(workspace, &options.source).with_context(|| options.source.clone());
    let bytes = read_input()?;
    let sidecar = read_metadata()?;
    let hash = source_digest(&bytes, sidecar.as_deref());
    if let Some(expected) = &options.source_hash {
        ensure!(*expected == hash, "import source changed since plan");
    }
    let (mapping, source_guid) = (|| match options.adapter {
        Adapter::Godot => Ok((godot::read(std::str::from_utf8(&bytes)?)?, None)),
        Adapter::Unity => unity::read(
            std::str::from_utf8(&bytes)?,
            sidecar.as_deref().map(std::str::from_utf8).transpose()?,
        ),
        Adapter::Unreal => Ok((
            unreal::read(
                &bytes,
                source.extension().is_some_and(|ext| ext == "glb"),
                sidecar.as_deref(),
            )?,
            None,
        )),
    })()
    .with_context(|| format!("invalid {}", options.source))?;
    ReportSize::default().check(&mapping.findings)?;
    let scene = options.scene;
    validate_import_scene_id(&scene)?;
    let project = workspace.load()?;
    if let Some(revision) = &options.revision {
        ensure!(
            *revision == project.revision,
            "import project changed since plan"
        );
    }

    let mut provenance = json!({
        "adapter":options.adapter, "version":ADAPTER_VERSION, "source":options.source,
        "sourceHash":hash
    });
    if let Some(guid) = &source_guid {
        provenance["sourceGuid"] = json!(guid);
    }
    let mut previous_hash = None;
    let (path, script);
    if let Some(registered) = project.manifest.scenes.get(&scene).cloned() {
        let bytes = &project.sources[&registered];
        let existing: Value = serde_json::from_slice(bytes)?;
        let owner = &existing["data"]["rgineImport"];
        let same = |key: &str| owner[key] == provenance[key];
        // Accept an original that moved, by its Unity GUID or unchanged bytes.
        let relocated = || {
            let old = owner["source"].as_str().unwrap_or_default();
            fs::symlink_metadata(workspace.0.join(old)).is_err()
                && (source_guid.is_some() || same("sourceHash"))
        };
        ensure!(
            ["adapter", "version", "sourceGuid"]
                .iter()
                .all(|key| same(key))
                && (same("source") || relocated()),
            "scene {scene} already exists and belongs to a different source"
        );
        ensure!(
            owner["fingerprint"] == fingerprint(&existing)?,
            "imported scene {scene} contains edits; preserve them before refreshing the import"
        );
        previous_hash = Some(digest(bytes));
        script = project.scenes[&scene].script.clone();
        path = registered;
    } else {
        let folder = options
            .folder
            .or_else(|| uses_layout(&project).then(|| "game".to_owned()));
        (path, script) = match folder {
            Some(folder) => {
                let folder = folder.trim_end_matches('/');
                (
                    format!("{folder}/scenes/{scene}.json"),
                    format!("{folder}/scripts/{scene}.rhai"),
                )
            }
            None => (
                format!("import-{scene}.json"),
                format!("import-{scene}.rhai"),
            ),
        };
    }

    let mut names = BTreeMap::new();
    let source_ids: BTreeMap<_, _> = mapping
        .nodes
        .iter()
        .map(|node| {
            *names.entry(&node.name).or_insert(0) += 1;
            (
                node.key.as_str(),
                format!(
                    "{}-{}",
                    options.adapter.id_prefix(),
                    digest(node.key.as_bytes())
                ),
            )
        })
        .collect();
    let ids: BTreeMap<_, _> = mapping
        .nodes
        .iter()
        .filter(|node| names[&node.name] == 1)
        .map(|node| (&node.name, &source_ids[node.key.as_str()]))
        .collect();
    let entities: Vec<_> = mapping
        .nodes
        .iter()
        .map(|node| {
            let mut properties = node.properties.clone();
            properties.insert("sourceName".into(), json!(node.name));
            json!({
                "id":source_ids[node.key.as_str()],
                "parent":node.parent.as_deref().map(|key| &source_ids[key]),
                "position":node.position,
                "components":{"properties":properties}
            })
        })
        .collect();
    let mut document = json!({
        "version":1, "id":scene, "script":script,
        "entities":entities, "data":{"rgineImport":provenance}
    });
    document["data"]["rgineImport"]["fingerprint"] = json!(fingerprint(&document)?);
    let batch = Batch {
        changes: vec![Change::ImportScene {
            scene: scene.clone(),
            document,
            previous_hash,
            path: Some(path.clone()),
        }],
    };
    let project_plan = workspace.plan_batch(&batch)?;
    ensure!(
        project_plan["revision"] == project.revision,
        "project changed during import planning"
    );
    let mut result = json!({
        "adapter":options.adapter, "adapterVersion":ADAPTER_VERSION, "sourceHash":hash,
        "scenePath":path, "scriptPath":script, "ids":ids, "sourceIds":source_ids,
        "findings":mapping.findings, "revision":project_plan["revision"],
        "nextRevision":project_plan["nextRevision"], "applied":options.apply
    });
    if let Some(guid) = source_guid {
        result["sourceGuid"] = json!(guid);
    }
    if options.apply {
        let current_sidecar = read_metadata()?;
        ensure!(
            source_digest(&read_input()?, current_sidecar.as_deref()) == hash,
            "import source changed during planning"
        );
        let revision = project.revision;
        let next_revision = project_plan["nextRevision"]
            .as_str()
            .context("missing candidate revision")?;
        if revision != next_revision {
            workspace.apply_batch(BatchCommit {
                batch,
                revision,
                next_revision: next_revision.into(),
                operation: new_operation(),
            })?;
        }
    } else {
        result["batch"] = json!(batch);
    }
    Ok(result)
}
