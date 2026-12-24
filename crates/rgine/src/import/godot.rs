use super::{Finding, Mapping, Node, ReportSize};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use std::collections::BTreeMap;

pub fn read(text: &str) -> Result<Mapping> {
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .map(|(i, line)| (i + 1, line));
    let (_, header) = lines
        .find(|(_, line)| !ignored(line))
        .context("expected [gd_scene] header")?;
    let (kind, fields) = section(header.trim())?;
    ensure!(
        kind == "gd_scene" && fields.get("format") == Some(&"3"),
        "expected format-3 Godot text scene"
    );

    let mut nodes = Vec::<Node>::new();
    let mut findings = Vec::new();
    for (name, value) in &fields {
        if *name != "format" {
            findings.push(Finding::unsupported(
                "scene header".into(),
                format!("{name}={value}"),
                "Review this scene setting against the imported scene and its dependencies.",
            ));
        }
    }
    // Each path keeps its position size and whether it or an ancestor has one.
    let mut paths = BTreeMap::<String, (usize, bool)>::new();
    let mut report = ReportSize::default();
    let mut flat = false;
    let mut active = None;
    let mut unmapped_section = None;
    let mut positioned = false;
    let mut seen_section = false;
    while let Some((line_number, line)) = lines.next() {
        if ignored(line) {
            continue;
        }
        let line = line.trim();
        (|| -> Result<()> {
            if line.starts_with('[') {
                let (kind, fields) = section(line)?;
                ensure!(kind != "gd_scene", "duplicate scene header");
                seen_section = true;
                active = None;
                unmapped_section = None;
                if kind != "node" {
                    unmapped_section = Some(kind.to_owned());
                    findings.push(Finding::unsupported(
                        format!("line {line_number}"),
                        line,
                        "Resolve this resource or connection in the source editor and map it to Rgine content.",
                    ));
                    return Ok(());
                }

                let name = required_string(&fields, "name")?;
                ensure!(
                    !name.is_empty() && !name.contains('/') && !matches!(name.as_str(), "." | ".."),
                    "invalid node name"
                );
                let parent = fields.get("parent").map(|raw| string(raw)).transpose()?;
                let path = match parent.as_deref() {
                    None if nodes.is_empty() => ".".to_owned(),
                    None => bail!("expected a single root node"),
                    Some(parent) => {
                        ensure!(paths.contains_key(parent), "unknown parent {parent:?}");
                        if parent == "." { name.clone() } else { format!("{parent}/{name}") }
                    }
                };
                let node_type = fields.get("type").map(|raw| string(raw)).transpose()?;
                let dimensions = spatial_dimensions(node_type.as_deref());
                let (above, anchored) = parent
                    .as_ref()
                    .map_or((0, false), |parent| paths[parent.as_str()]);
                ensure!(
                    paths.insert(path.clone(), (dimensions, anchored || dimensions > 0)).is_none(),
                    "duplicate node path {path}"
                );
                if anchored && dimensions > 0 && above != dimensions {
                    findings.push(Finding::unsupported(
                        path.clone(), "Parent may not pass on its ancestors' position",
                        "Rgine adds the positions of all ancestors. Check the world position of this node.",
                    ));
                }
                if !matches!(node_type.as_deref(), Some("Node" | "Node2D" | "Node3D")) {
                    findings.push(Finding::unsupported(
                        path.clone(), line,
                        "Replace the node type or scene instance with an appropriate Rgine entity and components.",
                    ));
                }
                for (key, raw) in &fields {
                    if !matches!(*key, "name" | "type" | "parent") {
                        findings.push(Finding::unsupported(
                            path.clone(), format!("{key}={raw}"),
                            "Review the source node attribute and map its semantics in Rgine.",
                        ));
                    }
                }
                positioned = false;
                active = Some((nodes.len(), dimensions));
                let mut properties = BTreeMap::new();
                if let Some(raw) = fields.get("groups")
                    && let Ok(groups) = serde_json::from_str::<Vec<String>>(raw)
                {
                    properties.insert("sourceGroups".into(), json!(groups));
                }
                nodes.push(Node { name, key: path, parent, position: [0.; 3], properties });
            } else {
                ensure!(seen_section, "expected section before properties");
                let (property, value) = line.split_once('=').context("expected property assignment")?;
                let property = property.trim();
                ensure!(!property.is_empty(), "empty property name");
                let mut value = value.to_owned();
                let mut syntax = ValueSyntax::default();
                syntax.scan(&value)?;
                while syntax.incomplete() {
                    let (_, next) = lines.next().context("unterminated property value")?;
                    syntax.scan("\n")?;
                    syntax.scan(next)?;
                    value.push('\n');
                    value.push_str(next);
                }
                let Some((index, dimensions)) = active else {
                    if let Some(kind) = &unmapped_section {
                        findings.push(Finding::unsupported(
                            format!("{kind} line {line_number}"), format!("{property} ={value}"),
                            "Review this resource or connection property and map it to Rgine content.",
                        ));
                    }
                    return Ok(());
                };
                let node = &mut nodes[index];
                if property == "position" && dimensions > 0 {
                    ensure!(!positioned, "duplicate position at {}", node.key);
                    if dimensions == 2 {
                        let [x, y] = numbers(value.trim(), "Vector2")?;
                        node.position = [x, y, 0.];
                        flat = true;
                    } else {
                        node.position = numbers(value.trim(), "Vector3")?;
                    }
                    positioned = true;
                } else if property == "transform" && dimensions == 3 {
                    // The editor saves 3D placement here: a 3x3 basis, then the origin.
                    ensure!(!positioned, "duplicate position at {}", node.key);
                    let transform: [f32; 12] = numbers(value.trim(), "Transform3D")?;
                    node.position = [transform[9], transform[10], transform[11]];
                    positioned = true;
                    if transform[..9] != [1., 0., 0., 0., 1., 0., 0., 0., 1.] {
                        findings.push(Finding::unsupported(
                            node.key.clone(), format!("{property} ={value}"),
                            "Only the origin was imported. Apply the rotation and scale to the geometry and check child placement.",
                        ));
                    }
                } else {
                    findings.push(Finding::unsupported(
                        node.key.clone(), format!("{property} ={value}"),
                        "Review the source property and recreate its visual or gameplay effect in Rgine.",
                    ));
                }
            }
            report.check(&findings)
        })().with_context(|| format!("Godot scene line {line_number}"))?;
    }
    if flat {
        findings.push(Finding::unsupported(
            "document".into(),
            "2D positions in pixels with Y pointing down",
            "The values are unchanged. Convert the scale and the Y direction before using them as world positions.",
        ));
    }
    ensure!(!nodes.is_empty(), "scene contains no nodes");
    Ok(Mapping { nodes, findings })
}

// Only classes with a known Node2D/Node3D position property belong here.
// Their rendering, physics and camera behavior still needs a separate mapping.
fn spatial_dimensions(kind: Option<&str>) -> usize {
    match kind {
        Some(
            "Node2D" | "Sprite2D" | "AnimatedSprite2D" | "Camera2D" | "Marker2D"
            | "CharacterBody2D" | "StaticBody2D" | "RigidBody2D" | "Area2D" | "CollisionShape2D"
            | "CollisionPolygon2D" | "TileMap" | "TileMapLayer" | "PointLight2D"
            | "DirectionalLight2D",
        ) => 2,
        Some(
            "Node3D" | "MeshInstance3D" | "Camera3D" | "Marker3D" | "CharacterBody3D"
            | "StaticBody3D" | "RigidBody3D" | "Area3D" | "CollisionShape3D" | "CollisionPolygon3D"
            | "DirectionalLight3D" | "OmniLight3D" | "SpotLight3D" | "Sprite3D"
            | "AnimatedSprite3D",
        ) => 3,
        _ => 0,
    }
}

fn ignored(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with(';')
}

#[derive(Default)]
struct ValueSyntax {
    quoted: bool,
    escaped: bool,
    closing: Vec<char>,
}

impl ValueSyntax {
    fn scan(&mut self, line: &str) -> Result<()> {
        for c in line.chars() {
            if self.quoted {
                if self.escaped {
                    self.escaped = false;
                } else if c == '\\' {
                    self.escaped = true;
                } else if c == '"' {
                    self.quoted = false;
                }
            } else {
                match c {
                    '"' => self.quoted = true,
                    '(' => self.closing.push(')'),
                    '[' => self.closing.push(']'),
                    '{' => self.closing.push('}'),
                    ')' | ']' | '}' => {
                        ensure!(self.closing.pop() == Some(c), "unbalanced property value")
                    }
                    ';' => break,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn incomplete(&self) -> bool {
        self.quoted || !self.closing.is_empty()
    }
}

fn string(raw: &str) -> Result<String> {
    serde_json::from_str(raw).with_context(|| format!("expected quoted text, got {raw:?}"))
}

fn required_string(fields: &BTreeMap<&str, &str>, key: &str) -> Result<String> {
    string(fields.get(key).with_context(|| format!("missing {key}"))?)
}

fn section(line: &str) -> Result<(&str, BTreeMap<&str, &str>)> {
    let body = line
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .context("malformed section")?;
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut brackets = Vec::new();
    for (i, c) in body.char_indices() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else {
            match c {
                '"' => quoted = true,
                '(' => brackets.push(')'),
                '[' => brackets.push(']'),
                '{' => brackets.push('}'),
                ')' | ']' | '}' => ensure!(brackets.pop() == Some(c), "unbalanced section value"),
                c if c.is_whitespace() && brackets.is_empty() => {
                    if start < i {
                        tokens.push(&body[start..i]);
                    }
                    start = i + c.len_utf8();
                }
                _ => {}
            }
        }
    }
    ensure!(!quoted && brackets.is_empty(), "unfinished section value");
    if start < body.len() {
        tokens.push(&body[start..]);
    }
    let mut tokens = tokens.into_iter();
    let kind = tokens.next().context("empty section")?;
    let mut fields = BTreeMap::new();
    for token in tokens {
        let (key, value) = token
            .split_once('=')
            .context("expected section attribute")?;
        ensure!(
            !key.is_empty() && !value.is_empty(),
            "empty section attribute"
        );
        ensure!(
            fields.insert(key, value).is_none(),
            "duplicate attribute {key}"
        );
    }
    Ok((kind, fields))
}

fn numbers<const N: usize>(raw: &str, kind: &str) -> Result<[f32; N]> {
    let values = raw
        .strip_prefix(kind)
        .and_then(|s| s.strip_prefix('('))
        .and_then(|s| s.strip_suffix(')'))
        .with_context(|| format!("invalid position, expected {kind}"))?;
    let mut values = values.split(',').map(str::trim);
    let mut numbers = [0_f32; N];
    for number in &mut numbers {
        *number = values
            .next()
            .context("missing position coordinate")?
            .parse()?;
        ensure!(number.is_finite(), "non-finite position");
    }
    ensure!(values.next().is_none(), "too many position coordinates");
    Ok(numbers)
}
