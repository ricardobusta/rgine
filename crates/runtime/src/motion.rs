//! What the renderer shows between two ticks.
//!
//! The simulation runs at a fixed rate. A display that refreshes more often
//! would repeat each image, and one that is slightly off would skip some. The
//! eye follows a moving view and sees both as a second, trailing edge.
use crate::{Crowd, Entity, Input, SceneView, Snapshot};
use glam::Vec3;

/// A longer way in one tick is a jump to another place. Do not sweep over it.
const JUMP: f32 = 2.;
/// A larger change of a crowd's clock in one tick is a jump.
const CLOCK_JUMP: f64 = 4.;

pub(crate) struct Motion {
    /// The tick before the current one, while the scene plays on.
    last: Option<Snapshot>,
    moves: bool,
    pub moment: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            last: None,
            moves: false,
            moment: 1.,
        }
    }
}

impl Motion {
    /// Show the current tick only, until the next one.
    pub fn stop(&mut self) {
        self.last = None;
        self.moves = false;
    }

    pub fn follow(&mut self, last: Snapshot, now: &Snapshot, crowds: bool, input: &Input) {
        if last.scene != now.scene || now.tick != last.tick + 1 || input.saved.is_some() {
            return self.stop();
        }
        self.moves = last.view() != now.view()
            || last.cameras != now.cameras
            || last.poses != now.poses
            || crowds;
        self.last = Some(last);
    }

    pub fn moves(&self) -> bool {
        self.moves
    }

    fn last(&self) -> Option<&Snapshot> {
        self.last.as_ref().filter(|_| self.moment < 1.)
    }

    pub fn camera(&self, now: &Snapshot, camera: &SceneView) -> (Vec3, Vec3) {
        let (eye, direction) = now.camera_view(camera);
        let Some((from, facing)) = self.last().map(|last| last.camera_view(camera)) else {
            return (eye, direction);
        };
        // A cut can also turn around on the spot.
        if from.distance_squared(eye) > JUMP * JUMP || facing.dot(direction) <= 0. {
            return (eye, direction);
        }
        (
            from.lerp(eye, self.moment),
            facing.lerp(direction, self.moment).normalize(),
        )
    }

    pub fn actor(&self, now: &Snapshot, entity: &Entity) -> ([f32; 3], f32) {
        let (position, yaw) = now.actor_pose(entity);
        let Some(last) = self.last() else {
            return (position, yaw);
        };
        let (from, facing) = last.actor_pose(entity);
        if from == position && facing == yaw {
            return (position, yaw);
        }
        let (from, to) = (Vec3::from(from), Vec3::from(position));
        // An actor that just appeared was somewhere else before.
        if from.distance_squared(to) > JUMP * JUMP || !last.entity_active(&entity.id) {
            return (position, yaw);
        }
        // Turn the short way.
        let turn = (yaw - facing + 180.).rem_euclid(360.) - 180.;
        (
            from.lerp(to, self.moment).to_array(),
            facing + turn * self.moment,
        )
    }

    pub fn crowd(&self, now: &Snapshot, id: &str, crowd: &Crowd) -> (u32, f64) {
        let (count, tick) = now.crowd(id, crowd);
        let Some((_, from)) = self.last().map(|last| last.crowd(id, crowd)) else {
            return (count, tick);
        };
        if (tick - from).abs() > CLOCK_JUMP {
            return (count, tick);
        }
        (count, from + (tick - from) * f64::from(self.moment))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Input, Project, Session};
    use anyhow::Result;
    use std::collections::BTreeMap;

    fn game(script: &str) -> Result<Session> {
        let files = BTreeMap::from([
            (
                "game.toml",
                r#"version = 1
name = "Motion"
description = "Moments between two ticks"
entry = "room"
actions = ["jump", "leave"]
[scenes]
room = "room.json"
other = "other.json"
[assets.mark]
path = "mark.rgm"
"#,
            ),
            (
                "room.json",
                r#"{"version":1,"id":"room","script":"room.rhai","required":["mark"],"entities":[
                    {"id":"actor","position":[0,0,-5],"movable":true,"components":{"asset":"mark"}}]}"#,
            ),
            (
                "other.json",
                r#"{"version":1,"id":"other","script":"room.rhai"}"#,
            ),
            ("room.rhai", script),
        ]);
        let mut mesh = b"RGM1".to_vec();
        for [x, y] in [[0., 0.], [1., 0.], [0., 1_f32]] {
            for value in [x, y, 0., 1., 1., 1.] {
                mesh.extend(value.to_le_bytes());
            }
        }
        let project = Project::read(|path| {
            Ok(match path {
                "mark.rgm" => mesh.clone(),
                _ => files[path].as_bytes().to_vec(),
            })
        })?;
        Session::start(project, 1)
    }

    const WALK: &str = r#"fn update(s, e) {
        if e.phase == "enter" { return #{state:#{at:0.0}}; }
        if "leave" in e.input.actions { return #{state:s, scene:"other"}; }
        s.at += if "jump" in e.input.actions { 50.0 } else { 0.5 };
        #{state:s, camera:[s.at, 1.0, 0.0, 350.0 + s.at * 40.0, 0.0],
          poses:#{actor:[s.at, 0.0, -5.0, 350.0 + s.at * 40.0]}}
    }"#;

    fn shown(game: &Session) -> (f32, f32, f32) {
        let scene = &game.project.scenes[&game.frame.scene];
        let (eye, _) = game.shown_camera(scene.main_view());
        let ([x, ..], yaw) = game.shown_actor(&scene.entities[0]);
        (eye.x, x, yaw.rem_euclid(360.))
    }

    fn act(action: &str) -> Input {
        Input {
            actions: vec![action.into()],
            ..Default::default()
        }
    }

    #[test]
    fn camera_and_actors_share_each_moment_between_two_ticks() -> Result<()> {
        let mut game = game(WALK)?;
        game.step(&Input::default())?;
        game.step(&Input::default())?;
        let committed = game.shared_state();
        assert!(game.in_motion());
        // Nothing changes for a host that never asks for a moment.
        assert_eq!(shown(&game), (1., 1., 30.));
        for (moment, x, yaw) in [(0., 0.5, 10.), (0.5, 0.75, 20.), (1., 1., 30.)] {
            game.show_between(moment);
            let (eye, actor, turned) = shown(&game);
            assert_eq!((eye, actor), (x, x));
            assert!((turned - yaw).abs() < 1e-3, "{turned} at {moment}");
        }
        assert_eq!(game.shared_state(), committed);
        Ok(())
    }

    #[test]
    fn actors_turn_the_short_way() -> Result<()> {
        let mut game = game(
            r#"fn update(s, e) {
                #{state:s, poses:#{actor:[0.0, 0.0, -5.0, if e.tick == 1 { 350.0 } else { 10.0 }]}}
            }"#,
        )?;
        game.step(&Input::default())?;
        game.step(&Input::default())?;
        game.show_between(0.5);
        let turned = shown(&game).2;
        assert!(turned.min(360. - turned) < 1e-3, "{turned}");
        Ok(())
    }

    #[test]
    fn jumps_new_scenes_and_reloads_do_not_sweep() -> Result<()> {
        let mut game = game(WALK)?;
        game.step(&Input::default())?;
        game.show_between(0.);
        game.step(&act("jump"))?;
        assert_eq!(shown(&game).0, 50.5);
        game.step(&Input::default())?;
        assert_eq!(shown(&game).0, 50.5);
        assert!(game.in_motion());
        // The clock of the host runs on while a failed tick waits.
        assert!(game.step(&act("unknown")).is_err());
        assert_eq!(shown(&game).0, 51.);
        game.step(&Input::default())?;
        game.step(&act("leave"))?;
        assert!(!game.in_motion());
        Ok(())
    }

    #[test]
    fn a_still_scene_is_not_in_motion() -> Result<()> {
        let mut game = game("fn update(s, e) { #{state:s} }")?;
        game.step(&Input::default())?;
        game.step(&Input::default())?;
        assert!(!game.in_motion());
        Ok(())
    }
}
