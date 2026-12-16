use super::*;
use rgine_runtime::{Entity, Lighting};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    /// Ordered changes. Cross-document and hierarchy constraints are checked on the final project.
    pub changes: Vec<Change>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchCommit {
    pub batch: Batch,
    pub revision: String,
    pub next_revision: String,
    pub operation: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SceneField(Edit),
    PrefabField(PrefabEdit),
    Source(SourceEdit),
    AddEntity {
        scene: String,
        entity: Entity,
    },
    ReplaceEntity {
        scene: String,
        entity: Entity,
    },
    RemoveEntity {
        scene: String,
        id: String,
    },
    /// Place before another sibling in the document. Omit before to move to the end.
    MoveEntity {
        scene: String,
        id: String,
        before: Option<String>,
    },
    /// Keep local position. Omit parent to detach.
    Reparent {
        scene: String,
        id: String,
        parent: Option<String>,
    },
    SetPosition {
        scene: String,
        id: String,
        position: [f32; 3],
    },
    SetLighting {
        scene: String,
        lighting: Lighting,
    },
}

pub(super) struct Candidate {
    pub report: Value,
    pub files: BTreeMap<String, Vec<u8>>,
}

fn index(entities: &[Value], id: &str) -> Result<usize> {
    entities
        .iter()
        .position(|e| e["id"] == id)
        .with_context(|| format!("unknown entity {id}"))
}

fn field(doc: &mut Value, pointer: &str, value: &Value) -> Result<Value> {
    ensure!(pointer.starts_with('/'), "expected JSON pointer");
    let slot = doc.pointer_mut(pointer).context("field does not exist")?;
    let before = std::mem::replace(slot, value.clone());
    Ok(json!({"pointer":pointer,"before":before,"after":value}))
}

impl Change {
    fn scene(&self) -> &str {
        match self {
            Self::SceneField(edit) => &edit.scene,
            Self::AddEntity { scene, .. }
            | Self::ReplaceEntity { scene, .. }
            | Self::RemoveEntity { scene, .. }
            | Self::MoveEntity { scene, .. }
            | Self::Reparent { scene, .. }
            | Self::SetPosition { scene, .. }
            | Self::SetLighting { scene, .. } => scene,
            Self::PrefabField(_) | Self::Source(_) => unreachable!(),
        }
    }

    fn update(&self, doc: &mut Value) -> Result<Value> {
        ensure!(doc.is_object(), "expected JSON object");
        match self {
            Self::SceneField(edit) => return field(doc, &edit.pointer, &edit.value),
            Self::PrefabField(edit) => return field(doc, &edit.pointer, &edit.value),
            Self::SetLighting { lighting, .. } => {
                let before = std::mem::replace(&mut doc["lighting"], json!(lighting));
                return Ok(json!({"before":before,"after":lighting}));
            }
            _ => {}
        }
        let entities = doc
            .as_object_mut()
            .unwrap()
            .entry("entities")
            .or_insert(json!([]))
            .as_array_mut()
            .context("expected entities array")?;
        match self {
            Self::AddEntity { entity, .. } => {
                ensure!(
                    !entities.iter().any(|e| e["id"] == entity.id),
                    "duplicate ID {}",
                    entity.id
                );
                entities.push(json!(entity));
                Ok(json!({"id":entity.id,"before":null,"after":entity}))
            }
            Self::ReplaceEntity { entity, .. } => {
                let i = index(entities, &entity.id)?;
                let before = std::mem::replace(&mut entities[i], json!(entity));
                Ok(json!({"id":entity.id,"before":before,"after":entity}))
            }
            Self::RemoveEntity { id, .. } => {
                let i = index(entities, id)?;
                Ok(json!({"id":id,"before":entities.remove(i),"after":null}))
            }
            Self::MoveEntity { id, before, .. } => {
                let i = index(entities, id)?;
                let entity = entities.remove(i);
                let j = before
                    .as_ref()
                    .map(|id| index(entities, id))
                    .transpose()?
                    .unwrap_or(entities.len());
                entities.insert(j, entity);
                Ok(json!({"id":id,"before":i,"after":j}))
            }
            Self::Reparent { id, parent, .. } => {
                let i = index(entities, id)?;
                let before = std::mem::replace(&mut entities[i]["parent"], json!(parent));
                Ok(json!({"id":id,"before":before,"after":parent}))
            }
            Self::SetPosition { id, position, .. } => {
                let i = index(entities, id)?;
                let before = std::mem::replace(&mut entities[i]["position"], json!(position));
                Ok(json!({"id":id,"before":before,"after":position}))
            }
            _ => unreachable!(),
        }
    }
}

impl Workspace {
    pub(super) fn candidate(
        &self,
        project: &Project,
        batch: &Batch,
        single: bool,
    ) -> Result<Candidate> {
        ensure!(
            (1..=256).contains(&batch.changes.len()),
            "expected 1 to 256 changes"
        );
        let mut files = BTreeMap::new();
        let mut docs = BTreeMap::<String, Value>::new();
        let mut changes = Vec::new();
        for (i, change) in batch.changes.iter().enumerate() {
            let mut diff = if let Change::Source(edit) = change {
                ensure!(edit.content.len() <= 1_048_576, "source edit exceeds 1 MiB");
                let before = self.editable_source(project, &edit.path)?;
                let bytes = edit.content.as_bytes();
                ensure!(
                    files.insert(edit.path.clone(), bytes.to_vec()).is_none(),
                    "duplicate source {}",
                    edit.path
                );
                json!({"path":edit.path, "beforeHash":blake3::hash(before).to_hex().to_string(),
                    "afterHash":blake3::hash(bytes).to_hex().to_string(), "beforeBytes":before.len(),
                    "afterBytes":bytes.len(),"content":edit.content})
            } else {
                let (key, id, registry) = match change {
                    Change::PrefabField(edit) => {
                        ("prefab", edit.prefab.as_str(), &project.manifest.prefabs)
                    }
                    _ => ("scene", change.scene(), &project.manifest.scenes),
                };
                let path = registry
                    .get(id)
                    .with_context(|| format!("unknown {key} {id}"))?;
                ensure!(
                    path.ends_with(".json"),
                    "only JSON document edits are supported"
                );
                let doc = match docs.entry(path.clone()) {
                    std::collections::btree_map::Entry::Occupied(o) => o.into_mut(),
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(serde_json::from_slice(&project.sources[path])?)
                    }
                };
                let mut diff = change
                    .update(doc)
                    .with_context(|| format!("change {i} in {path}"))?;
                diff[key] = json!(id);
                diff["path"] = json!(path);
                diff
            };
            if !single {
                diff["op"] = json!(change)["op"].clone();
            }
            changes.push(diff);
        }
        for (path, doc) in docs {
            let mut bytes = serde_json::to_vec_pretty(&doc)?;
            bytes.push(b'\n');
            files.insert(path, bytes);
        }
        let candidate = Project::read_cached(Some(project), |path| {
            if let Some(bytes) = files.get(path) {
                return Ok(bytes.as_slice().into());
            }
            project
                .sources
                .get(path)
                .cloned()
                .context("edit introduced an unregistered file")
        })?;
        for path in files.keys() {
            ensure!(
                candidate.sources.contains_key(path),
                "edit detached {path} from project"
            );
        }
        let mut report = if single {
            changes.remove(0)
        } else {
            json!({"changes":changes,"files":files.keys().collect::<Vec<_>>()})
        };
        report["revision"] = json!(project.revision);
        report["nextRevision"] = json!(candidate.revision);
        Ok(Candidate { report, files })
    }

    pub fn plan_batch(&self, batch: Batch) -> Result<Value> {
        Ok(self.candidate(&self.load()?, &batch, false)?.report)
    }

    pub fn apply_batch(&self, request: BatchCommit) -> Result<Value> {
        self.commit(
            json!(request),
            &request.operation,
            &request.revision,
            Some(&request.next_revision),
            request.batch,
        )
    }
}
