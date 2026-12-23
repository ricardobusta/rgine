//! Live body access for the development inspector. Ordinary builds omit it.
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Edited coordinates stay well inside the range the solver can square.
pub(crate) const MAX_COORDINATE: f32 = 1_000_000.;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum InspectorBodyEdit {
    Move { position: Vec<f32> },
    SetActive { active: bool },
    Reset,
}

/// Starting poses and the bodies that no longer follow the scene.
pub(crate) struct Edits<P> {
    pub authored: BTreeMap<String, P>,
    pub edited: BTreeSet<String>,
}

impl<P> Default for Edits<P> {
    fn default() -> Self {
        Self {
            authored: BTreeMap::new(),
            edited: BTreeSet::new(),
        }
    }
}

// The two Rapier crates have separate body and handle types.
macro_rules! world_methods {
    ($world:ident, $handle:ident, $pose:ident, |$value:ident| $rapier_pose:expr, |$body:ident| $angular:expr, $stopped:expr) => {
        impl $world {
            /// Solver state of one body, and the bodies touching it.
            pub(crate) fn inspect(
                &self,
                handle: $handle,
            ) -> Option<(serde_json::Value, Vec<$handle>)> {
                let $body = self
                    .inner
                    .bodies
                    .get(handle.handle)
                    .filter(|_| self.valid(handle))?;
                let phase = &self.inner.narrow_phase;
                let mut touching = Vec::new();
                for &collider in $body.colliders() {
                    let contacts = phase
                        .contact_pairs_with(collider)
                        .filter(|pair| pair.has_any_active_contact())
                        .map(|pair| (pair.collider1, pair.collider2));
                    let overlaps = phase
                        .intersection_pairs_with(collider)
                        .filter(|&(_, _, overlap)| overlap)
                        .map(|(a, b, _)| (a, b));
                    for (a, b) in contacts.chain(overlaps) {
                        let other = if a == collider { b } else { a };
                        let parent = self.inner.colliders.get(other).and_then(|c| c.parent());
                        touching.extend(parent.map(|handle| $handle {
                            world_id: self.world_id,
                            handle,
                        }));
                    }
                }
                let live = serde_json::json!({
                    "velocity": self.linear_velocity(handle),
                    "angularVelocity": $angular,
                    "mass": $body.mass(),
                    "sleeping": $body.is_sleeping(),
                });
                Some((live, touching))
            }

            pub(crate) fn enabled(&self, handle: $handle) -> bool {
                self.valid(handle)
                    && self
                        .inner
                        .bodies
                        .get(handle.handle)
                        .is_some_and(|body| body.is_enabled())
            }

            pub(crate) fn set_enabled(&mut self, handle: $handle, enabled: bool) {
                if self.valid(handle)
                    && let Some(body) = self.inner.bodies.get_mut(handle.handle)
                {
                    body.set_enabled(enabled);
                    self.wake_all();
                }
            }

            /// Teleport a body. A dynamic body starts from rest there.
            pub(crate) fn place(&mut self, handle: $handle, $value: $pose) {
                if self.valid(handle)
                    && let Some(body) = self.inner.bodies.get_mut(handle.handle)
                {
                    body.set_position($rapier_pose, true);
                    if body.is_dynamic() {
                        body.set_linvel(rp::Vector::ZERO, true);
                        body.set_angvel($stopped, true);
                    }
                    self.wake_all();
                }
            }

            // An edit can remove the support of a sleeping body.
            fn wake_all(&mut self) {
                for (_, body) in self.inner.bodies.iter_mut() {
                    if body.is_dynamic() && body.is_enabled() {
                        body.wake_up(true);
                    }
                }
            }
        }
    };
}
pub(crate) use world_methods;

#[cfg(all(test, feature = "physics-2d", feature = "physics-3d"))]
mod tests {
    use super::*;
    use crate::{Input, Project, Session};
    use anyhow::Result;
    use serde_json::{Value, json};

    fn game() -> Result<Session> {
        let project = Project::read(|name| {
            let text = match name {
                "game.toml" => {
                    r#"
version = 1
name = "Body inspector fixture"
description = "Engine-owned bodies"
entry = "yard"
actions = ["next"]
[scenes]
yard = "yard.json"
lane = "lane.json"
"#
                }
                "yard.json" => {
                    r#"{"version":1,"id":"yard","script":"yard.rhai","physics":{
                    "dimension":"3d","gravity":[0,-9.81,0],"bodies":{
                    "ball":{"desc":{"body_type":"dynamic","position":[0,0.6,0],
                        "shape":{"kind":"ball","radius":0.5}}},
                    "floor":{"desc":{"body_type":"fixed","position":[0,-0.5,0],
                        "shape":{"kind":"box","half_extents":[8,0.5,8]}}},
                    "hill":{"desc":{"body_type":"fixed","position":[20,0,0],
                        "shape":{"kind":"trimesh","vertices":[[0,0,0],[1,0,0],[0,0,1]],
                        "triangles":[[0,2,1]]}}}}}}"#
                }
                "lane.json" => {
                    r#"{"version":1,"id":"lane","script":"lane.rhai","physics":{
                    "dimension":"2d","gravity":[0,0],"bodies":{
                    "actor":{"desc":{"body_type":"kinematic_position","position":[-5,0],
                        "shape":{"kind":"ball","radius":0.25}}},
                    "zone":{"sensor":true,"desc":{"body_type":"fixed","position":[0,0],
                        "shape":{"kind":"box","half_extents":[0.5,1]}}}}}}"#
                }
                "yard.rhai" => {
                    r#"fn update(s,e) {
                    if "next" in e.input.actions { return #{state:s, scene:"lane"}; }
                    #{state:s}
                }"#
                }
                "lane.rhai" => {
                    r#"fn update(s,e) {
                    if e.phase == "enter" { s.entered = 0; }
                    if "next" in e.input.actions { return #{state:s, scene:"yard"}; }
                    if !e.physics.active { return #{state:s}; }
                    for hit in e.physics.events {
                        if hit.kind == "sensor_entered" { s.entered += 1; }
                    }
                    #{state:s, physics:#{actor:#{op:"move", vector:[0.125, 0.0]}}}
                }"#
                }
                _ => anyhow::bail!("unexpected project path {name}"),
            };
            Ok(text.as_bytes().to_vec())
        })?;
        Session::start(project, 7)
    }

    fn run(game: &mut Session, ticks: u32) -> Result<()> {
        for _ in 0..ticks {
            game.step(&Input::default())?;
        }
        Ok(())
    }

    fn next(game: &mut Session) -> Result<()> {
        game.step(&Input {
            actions: vec!["next".into()],
            ..Default::default()
        })?;
        Ok(())
    }

    fn move_to(position: &[f32]) -> InspectorBodyEdit {
        InspectorBodyEdit::Move {
            position: position.to_vec(),
        }
    }

    fn axis(body: &Value, axis: usize) -> f64 {
        body["worldPosition"][axis].as_f64().unwrap()
    }

    #[test]
    fn body_edits_change_the_solver_until_reset_or_scene_change() -> Result<()> {
        let mut game = game()?;
        assert_eq!(
            game.inspector_hierarchy()["bodies"],
            json!(["ball", "floor", "hill"])
        );
        let hill = game.inspector_body("yard", "hill")?;
        assert_eq!(
            hill["body"]["desc"]["shape"],
            json!({"kind":"trimesh","vertices":3,"triangles":1})
        );

        // Long enough for the ball to come to rest and fall asleep.
        run(&mut game, 600)?;
        let ball = game.inspector_body("yard", "ball")?;
        assert!((axis(&ball, 1) - 0.5).abs() < 0.03, "{ball}");
        assert_eq!(ball["live"]["touching"], json!(["floor"]));
        assert_eq!(ball["live"]["sleeping"], true);
        assert!(ball["live"]["mass"].as_f64().unwrap() > 0.);
        assert_eq!(ball["edited"], false);

        game.inspector_edit_body(
            "yard",
            "floor",
            InspectorBodyEdit::SetActive { active: false },
        )?;
        run(&mut game, 60)?;
        let ball = game.inspector_body("yard", "ball")?;
        assert!(axis(&ball, 1) < -2., "{ball}");
        assert_eq!(ball["live"]["touching"], json!([]));
        assert!(ball["live"]["velocity"][1].as_f64().unwrap() < -5.);
        let floor = game.inspector_body("yard", "floor")?;
        assert_eq!(
            (&floor["active"], &floor["edited"]),
            (&json!(false), &json!(true))
        );

        game.inspector_edit_body("yard", "floor", InspectorBodyEdit::Reset)?;
        game.inspector_edit_body("yard", "ball", move_to(&[2., 3., 1.]))?;
        let ball = game.inspector_body("yard", "ball")?;
        assert_eq!(ball["worldPosition"], json!([2.0, 3.0, 1.0]));
        assert_eq!(ball["live"]["velocity"], json!([0.0, 0.0, 0.0]));
        assert_eq!(ball["edited"], true);
        run(&mut game, 240)?;
        let ball = game.inspector_body("yard", "ball")?;
        assert!((axis(&ball, 1) - 0.5).abs() < 0.03, "{ball}");
        assert!((axis(&ball, 0) - 2.).abs() < 0.03, "{ball}");

        // A lowered floor takes the support away from a resting body.
        game.inspector_edit_body("yard", "floor", move_to(&[0., -2.5, 0.]))?;
        run(&mut game, 240)?;
        assert!((axis(&game.inspector_body("yard", "ball")?, 1) + 1.5).abs() < 0.03);

        game.inspector_edit_body("yard", "ball", InspectorBodyEdit::Reset)?;
        let ball = game.inspector_body("yard", "ball")?;
        assert!((axis(&ball, 1) - 0.6).abs() < 1e-6);
        assert_eq!(ball["edited"], false);

        for bad in [&[0., 1.][..], &[0., f32::NAN, 0.], &[0., 2e6, 0.]] {
            assert!(
                game.inspector_edit_body("yard", "ball", move_to(bad))
                    .is_err()
            );
        }
        assert!(game.inspector_body("yard", "ghost").is_err());
        next(&mut game)?;
        assert!(game.inspector_body("yard", "ball").is_err());
        next(&mut game)?;
        let floor = game.inspector_body("yard", "floor")?;
        assert_eq!((axis(&floor, 1), &floor["edited"]), (-0.5, &json!(false)));
        Ok(())
    }

    #[test]
    fn moved_character_raises_events_and_keeps_its_commands() -> Result<()> {
        let mut game = game()?;
        next(&mut game)?;
        let start = axis(&game.inspector_body("lane", "actor")?, 0);
        run(&mut game, 1)?;
        assert_eq!(game.frame.state["entered"], 0);
        assert!(axis(&game.inspector_body("lane", "actor")?, 0) > start);

        game.inspector_edit_body("lane", "actor", move_to(&[0., 0.]))?;
        run(&mut game, 2)?;
        assert_eq!(game.frame.state["entered"], 1);
        let actor = game.inspector_body("lane", "actor")?;
        assert_eq!(actor["worldPosition"], json!([0.25, 0.0]));
        assert_eq!(actor["live"]["touching"], json!(["zone"]));

        // Script commands for a disabled body stay valid.
        game.inspector_edit_body(
            "lane",
            "actor",
            InspectorBodyEdit::SetActive { active: false },
        )?;
        run(&mut game, 5)?;
        let actor = game.inspector_body("lane", "actor")?;
        assert_eq!(actor["live"]["touching"], json!([]));
        game.inspector_edit_body("lane", "actor", InspectorBodyEdit::Reset)?;
        let actor = game.inspector_body("lane", "actor")?;
        assert_eq!(actor["worldPosition"], json!([-5.0, 0.0]));
        assert_eq!(actor["active"], true);
        Ok(())
    }
}
