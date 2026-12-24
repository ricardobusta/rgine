//! Scene and actor metadata from a glTF export and the project-sidecar inventory.
use super::{Finding, Mapping, Node, ReportSize};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    asset: Asset,
    scene: Option<usize>,
    #[serde(default)]
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<ExportNode>,
    #[serde(default)]
    extensions_required: Vec<String>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Asset {
    version: String,
    #[serde(rename = "minVersion")]
    min_version: Option<String>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct ExportNode {
    name: Option<String>,
    #[serde(default)]
    children: Vec<usize>,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
    matrix: Option<[f32; 16]>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Sidecar {
    version: u32,
    #[serde(default)]
    nodes: Vec<Actor>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Actor {
    node: usize,
    source_id: String,
    blueprint: Option<String>,
    #[serde(flatten)]
    remaining: BTreeMap<String, Value>,
}

pub fn read(bytes: &[u8], binary: bool, sidecar: Option<&[u8]>) -> Result<Mapping> {
    let json = if binary { glb_json(bytes)? } else { bytes };
    let export: Export = serde_json::from_slice(json).context("invalid glTF JSON")?;
    ensure!(
        export.asset.version == "2.0"
            && export
                .asset
                .min_version
                .as_deref()
                .is_none_or(|v| matches!(v, "1.0" | "2.0")),
        "expected glTF version 2.0"
    );
    let mut findings = Vec::new();
    let mut actors = BTreeMap::new();
    if let Some(bytes) = sidecar {
        let metadata: Sidecar =
            serde_json::from_slice(bytes).context("invalid Unreal export sidecar")?;
        ensure!(
            metadata.version == 1,
            "unsupported Unreal export sidecar version"
        );
        record_fields(&mut findings, "sidecar", metadata.remaining.keys());
        let mut ids = BTreeSet::new();
        for actor in metadata.nodes {
            let index = actor.node;
            ensure!(
                index < export.nodes.len(),
                "sidecar names missing node {index}"
            );
            ensure!(
                !actor.source_id.trim().is_empty() && actor.source_id.len() <= 512,
                "invalid sourceId for node {index}"
            );
            ensure!(
                ids.insert(actor.source_id.clone()),
                "duplicate sidecar sourceId {}",
                actor.source_id
            );
            ensure!(
                actors.insert(index, actor).is_none(),
                "duplicate sidecar node {index}"
            );
        }
    }

    let scene_index = export.scene.unwrap_or(0);
    let scene = export
        .scenes
        .get(scene_index)
        .context("missing glTF scene")?;
    let parents = parents(&export)?;
    let mut order = Vec::new();
    let mut stack: Vec<_> = scene.nodes.iter().rev().copied().collect();
    let mut seen = BTreeSet::new();
    while let Some(index) = stack.pop() {
        ensure!(
            seen.insert(index),
            "repeated node in glTF scene {scene_index}: {index}"
        );
        order.push(index);
        stack.extend(export.nodes[index].children.iter().rev().copied());
    }
    ensure!(!order.is_empty(), "glTF scene contains no nodes");
    if export.scene.is_none() && export.scenes.len() > 1 {
        findings.push(Finding::unsupported("document".into(), "No default glTF scene",
            "The adapter selected scene 0. Set the default scene in the export to import a different one."));
    }
    if export.scenes.len() > 1 {
        findings.push(Finding::unsupported(
            "document".into(),
            "Additional glTF scenes",
            "Export any other scene you need as a separate glTF file.",
        ));
    }
    for extension in export.extensions_required {
        findings.push(Finding::unsupported(
            "document".into(),
            format!("Required glTF extension {extension}"),
            "Review extension-dependent transforms and content in the source export.",
        ));
    }
    record_fields(&mut findings, "asset", export.asset.remaining.keys());
    record_fields(&mut findings, "document", export.remaining.keys());
    record_fields(
        &mut findings,
        &format!("scene {scene_index}"),
        scene.remaining.keys().filter(|key| *key != "name"),
    );
    if let Some(name) = scene.remaining.get("name") {
        findings.push(Finding::unsupported(
            format!("scene {scene_index}"),
            format!("scene name {name}"),
            "Name the imported scene explicitly if this name matters.",
        ));
    }
    for (index, node) in export.nodes.iter().enumerate() {
        if !seen.contains(&index) {
            findings.push(Finding::unsupported(
                format!("node:{index}"),
                format!(
                    "Unselected glTF node {}",
                    node.name.as_deref().unwrap_or("<unnamed>")
                ),
                "Export or select the containing scene to import this node.",
            ));
        }
    }

    let mut keys = BTreeMap::new();
    let mut unique_keys = BTreeSet::new();
    for &index in &order {
        let key = actors
            .get(&index)
            .map_or_else(|| format!("node:{index}"), |actor| actor.source_id.clone());
        ensure!(
            unique_keys.insert(key.clone()),
            "colliding source ID {key}. Supply distinct IDs in the sidecar."
        );
        keys.insert(index, key);
    }
    let mut nodes = Vec::with_capacity(order.len());
    let mut report = ReportSize::default();
    for index in order {
        let record = &export.nodes[index];
        let key = &keys[&index];
        if let Some(actor) = actors.remove(&index) {
            if let Some(blueprint) = actor.blueprint {
                findings.push(Finding::unsupported(key.clone(), format!("Blueprint {blueprint}"),
                    "Port this Blueprint behavior to the game script, then validate it with a replay."));
            }
            record_fields(&mut findings, key, actor.remaining.keys());
        }
        record_fields(&mut findings, key, record.remaining.keys());
        let mut properties = BTreeMap::new();
        if let Some(extras) = record.remaining.get("extras") {
            properties.insert("sourceExtras".into(), extras.clone());
        }
        nodes.push(Node {
            name: record
                .name
                .clone()
                .unwrap_or_else(|| format!("Node {index}")),
            key: key.clone(),
            parent: parents[index].map(|parent| keys[&parent].clone()),
            position: record.position(key, &mut findings)?,
            properties,
        });
        report.check(&findings)?;
    }
    for actor in actors.into_values() {
        findings.push(Finding::unsupported(
            actor.source_id,
            "Sidecar actor outside the selected scene",
            "Export the actor's scene separately if it belongs in the target project.",
        ));
    }
    Ok(Mapping { nodes, findings })
}

fn parents(export: &Export) -> Result<Vec<Option<usize>>> {
    let mut parents = vec![None; export.nodes.len()];
    for (index, node) in export.nodes.iter().enumerate() {
        for &child in &node.children {
            let parent = parents
                .get_mut(child)
                .with_context(|| format!("missing glTF child node {child}"))?;
            ensure!(
                parent.replace(index).is_none(),
                "glTF node {child} has more than one parent reference"
            );
        }
    }
    for scene in &export.scenes {
        for &root in &scene.nodes {
            ensure!(
                parents.get(root) == Some(&None),
                "glTF scene root {root} is missing or has a parent"
            );
        }
    }
    // Walking all trees once also catches cycles disconnected from a scene.
    let mut stack: Vec<_> = (0..parents.len())
        .filter(|&i| parents[i].is_none())
        .collect();
    let mut visited = 0;
    while let Some(index) = stack.pop() {
        visited += 1;
        stack.extend(export.nodes[index].children.iter().copied());
    }
    ensure!(visited == parents.len(), "cyclic glTF node hierarchy");
    Ok(parents)
}

impl ExportNode {
    fn position(&self, key: &str, findings: &mut Vec<Finding>) -> Result<[f32; 3]> {
        const IDENTITY_AXES: [f32; 12] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
        let mut position = self.translation.unwrap_or_default();
        if let Some(matrix) = self.matrix {
            ensure!(
                self.translation.is_none() && self.rotation.is_none() && self.scale.is_none(),
                "glTF node {key} mixes matrix and TRS fields"
            );
            ensure!(
                matrix.iter().all(|v| v.is_finite())
                    && matrix[15] == 1.
                    && [matrix[3], matrix[7], matrix[11]] == [0.; 3],
                "invalid affine matrix for glTF node {key}"
            );
            position = [matrix[12], matrix[13], matrix[14]];
            if matrix[..12] != IDENTITY_AXES {
                findings.push(Finding::unsupported(key.into(), "Matrix contains rotation or scale",
                    "Apply the remaining transform to the converted geometry and check child placement."));
            }
        }
        if let Some(rotation) = self.rotation {
            ensure!(
                rotation.iter().all(|v| v.is_finite()),
                "non-finite rotation on glTF node {key}"
            );
            if rotation != [0., 0., 0., 1.] && rotation != [0., 0., 0., -1.] {
                findings.push(Finding::unsupported(
                    key.into(),
                    "rotation",
                    "Apply the rotation to converted geometry and check child placement.",
                ));
            }
        }
        if let Some(scale) = self.scale {
            ensure!(
                scale.iter().all(|v| v.is_finite()),
                "non-finite scale on glTF node {key}"
            );
            if scale != [1.; 3] {
                findings.push(Finding::unsupported(
                    key.into(),
                    "scale",
                    "Apply the scale to converted geometry and check child placement.",
                ));
            }
        }
        ensure!(
            position.iter().all(|v| v.is_finite()),
            "non-finite translation on glTF node {key}"
        );
        Ok(position)
    }
}

fn record_fields<'a>(
    findings: &mut Vec<Finding>,
    location: &str,
    fields: impl Iterator<Item = &'a String>,
) {
    for field in fields {
        findings.push(Finding::unsupported(location.into(), field.as_str(),
            "Review this field in the source export and map its resources or behavior to Rgine content."));
    }
}

fn glb_json(bytes: &[u8]) -> Result<&[u8]> {
    let word = |offset| -> Result<u32> {
        let end = offset + 4;
        let value = bytes.get(offset..end).context("truncated GLB header")?;
        Ok(u32::from_le_bytes(value.try_into()?))
    };
    ensure!(
        bytes.starts_with(b"glTF") && word(4)? == 2,
        "expected GLB version 2"
    );
    ensure!(word(8)? as usize == bytes.len(), "GLB length mismatch");
    let length = word(12)? as usize;
    ensure!(
        bytes.get(16..20) == Some(b"JSON") && length.is_multiple_of(4),
        "invalid GLB JSON chunk"
    );
    let end = 20_usize
        .checked_add(length)
        .context("GLB JSON length overflow")?;
    let json = bytes.get(20..end).context("truncated GLB JSON chunk")?;
    let mut offset = end;
    let mut first = true;
    while offset < bytes.len() {
        let length = word(offset)? as usize;
        let kind = bytes
            .get(offset + 4..offset + 8)
            .context("truncated GLB chunk")?;
        ensure!(
            length.is_multiple_of(4) && kind != b"JSON" && (first || kind != b"BIN\0"),
            "invalid GLB chunk"
        );
        offset = offset
            .checked_add(8)
            .and_then(|start| start.checked_add(length))
            .context("GLB chunk length overflow")?;
        ensure!(offset <= bytes.len(), "truncated GLB chunk payload");
        first = false;
    }
    Ok(json)
}
