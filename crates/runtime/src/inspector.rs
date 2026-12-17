use crate::{Entity, Scene};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum InspectorEdit {
    Move { position: [f32; 3] },
    SetActive { active: bool },
    Reset,
}

#[derive(Clone, Default)]
pub(crate) struct Overrides {
    moves: BTreeMap<String, [f32; 3]>,
    offsets: BTreeMap<String, [f32; 3]>,
    active: BTreeMap<String, bool>,
}

impl Overrides {
    pub fn apply(&mut self, scene: &Scene, id: &str, edit: InspectorEdit) -> Result<()> {
        ensure!(
            scene.entities.iter().any(|entity| entity.id == id),
            "unknown entity {id}"
        );
        match edit {
            InspectorEdit::SetActive { active } => {
                self.active.insert(id.to_owned(), active);
            }
            InspectorEdit::Move { position } => {
                ensure!(
                    position.iter().all(|axis| axis.is_finite()),
                    "position must be finite"
                );
                let mut moves = self.moves.clone();
                moves.insert(id.to_owned(), position);
                self.offsets = offsets(scene, &moves)?;
                self.moves = moves;
            }
            InspectorEdit::Reset => {
                let mut moves = self.moves.clone();
                moves.remove(id);
                self.offsets = offsets(scene, &moves)?;
                self.moves = moves;
                self.active.remove(id);
            }
        }
        Ok(())
    }

    pub fn active(&self, id: &str) -> Option<bool> {
        self.active.get(id).copied()
    }

    pub fn position(&self, entity: &Entity, authored: [f32; 3]) -> [f32; 3] {
        if let Some(position) = self.moves.get(&entity.id) {
            return *position;
        }
        if let Some(offset) = self.offsets.get(&entity.id) {
            let moved = std::array::from_fn(|axis| authored[axis] + offset[axis]);
            if moved.iter().all(|axis| axis.is_finite()) {
                return moved;
            }
        }
        authored
    }

    pub fn edited(&self, id: &str) -> bool {
        self.moves.contains_key(id) || self.active.contains_key(id)
    }
}

fn offsets(
    scene: &Scene,
    moves: &BTreeMap<String, [f32; 3]>,
) -> Result<BTreeMap<String, [f32; 3]>> {
    if moves.is_empty() {
        return Ok(BTreeMap::new());
    }
    let entities: BTreeMap<_, _> = scene
        .entities
        .iter()
        .map(|entity| (entity.id.as_str(), entity))
        .collect();
    let mut offsets = BTreeMap::<String, [f32; 3]>::new();
    for entity in &scene.entities {
        let mut current = entity;
        let mut chain = Vec::new();
        let offset = loop {
            if let Some(&offset) = offsets.get(&current.id) {
                break offset;
            }
            chain.push(current);
            if let Some(position) = moves.get(&current.id) {
                break std::array::from_fn(|axis| position[axis] - current.position[axis]);
            }
            let Some(parent) = current.parent.as_deref() else {
                break [0.; 3];
            };
            current = entities.get(parent).context("invalid scene hierarchy")?;
        };
        for child in chain {
            ensure!(
                (0..3).all(|axis| (child.position[axis] + offset[axis]).is_finite()),
                "position exceeds the scene coordinate range"
            );
            offsets.insert(child.id.clone(), offset);
        }
    }
    offsets.retain(|_, offset| *offset != [0.; 3]);
    Ok(offsets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Project, Session};
    use serde_json::json;

    #[test]
    fn live_override_updates_target_and_hierarchy_only_for_the_active_scene() -> Result<()> {
        let project = Project::read(|name| {
            let text = match name {
                "game.toml" => {
                    r#"
version = 1
name = "Inspector fixture"
description = "Engine-owned hierarchy"
entry = "room"
actions = ["next", "back"]
[scenes]
room = "room.json"
hall = "hall.json"
"#
                }
                "room.json" => {
                    r#"{"version":1,"id":"room","script":"room.rhai","entities":[
                    {"id":"anchor","position":[0,0,-1]},
                    {"id":"door","parent":"anchor","position":[0,0,0],
                     "components":{"bounds":[1,2,1],"color":[200,50,20],"solid":true}}
                ]}"#
                }
                "hall.json" => r#"{"version":1,"id":"hall","script":"hall.rhai"}"#,
                "room.rhai" => {
                    r#"fn update(s,e) {
                    if "next" in e.input.actions { return #{state:s, scene:"hall"}; }
                    #{state:s}
                }"#
                }
                "hall.rhai" => {
                    r#"fn update(s,e) {
                    if "back" in e.input.actions { return #{state:s, scene:"room"}; }
                    #{state:s}
                }"#
                }
                _ => anyhow::bail!("unexpected project path {name}"),
            };
            Ok(text.as_bytes().to_vec())
        })?;
        let mut session = Session::start(project, 7)?;
        assert_eq!(session.frame.target.as_deref(), Some("door"));
        assert_eq!(
            session.inspector_hierarchy()["entities"][1]["parent"],
            "anchor"
        );
        session.inspector_edit(
            "room",
            "anchor",
            InspectorEdit::Move {
                position: [7., 0., -1.],
            },
        )?;
        assert_eq!(
            session.inspector_entity("room", "door")?["worldPosition"],
            json!([7.0, 0.0, -1.0])
        );
        assert_eq!(session.frame.target, None);
        assert_eq!(
            session.project.scenes["room"].entities[1].position,
            [0., 0., -1.]
        );

        session.inspector_edit(
            "room",
            "door",
            InspectorEdit::Move {
                position: [0., 0., -1.],
            },
        )?;
        assert_eq!(session.frame.target.as_deref(), Some("door"));
        session.inspector_edit("room", "door", InspectorEdit::SetActive { active: false })?;
        assert_eq!(session.frame.target, None);
        assert_eq!(session.inspector_entity("room", "door")?["active"], false);
        assert!(
            session
                .inspector_edit(
                    "room",
                    "door",
                    InspectorEdit::Move {
                        position: [f32::INFINITY, 0., 0.]
                    }
                )
                .is_err()
        );
        session.inspector_edit("room", "door", InspectorEdit::Reset)?;
        assert_eq!(
            session.inspector_entity("room", "door")?["worldPosition"],
            json!([7.0, 0.0, -1.0])
        );
        session.step(&Input {
            actions: vec!["next".into()],
            ..Default::default()
        })?;
        assert!(
            session
                .inspector_edit("room", "door", InspectorEdit::Reset)
                .is_err()
        );
        session.step(&Input {
            actions: vec!["back".into()],
            ..Default::default()
        })?;
        assert_eq!(session.frame.target.as_deref(), Some("door"));
        assert_eq!(session.inspector_entity("room", "anchor")?["edited"], false);
        assert!(session.snapshot().get("inspector").is_none());
        let forward = Input {
            movement: [0., 1.],
            ..Default::default()
        };
        for _ in 0..60 {
            session.step(&forward)?;
        }
        assert!(session.frame.blocked);
        session.inspector_edit("room", "door", InspectorEdit::SetActive { active: false })?;
        for _ in 0..60 {
            session.step(&forward)?;
        }
        assert!(session.frame.position[2] < -1.);
        Ok(())
    }
}
