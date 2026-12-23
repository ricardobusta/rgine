//! Optional fixed-step 2D rigid-body physics.
use crate::{PhysicsEvent, physics_events::EventQueue};
use anyhow::{Result, ensure};
use glam::Vec2;
use rapier2d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier2d::prelude as rp;
use std::sync::atomic::{AtomicU64, Ordering};

const FIXED_STEP: f32 = 1.0 / 60.0;
static NEXT_WORLD_ID: AtomicU64 = AtomicU64::new(1);

/// Shape attached to a 2D rigid body. Dimensions use world units and must be
/// finite and positive, except capsule half-height which may be zero.
#[derive(
    Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PhysicsShape2D {
    Ball { radius: f32 },
    Box { half_extents: [f32; 2] },
    CapsuleY { half_height: f32, radius: f32 },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsBodyType2D {
    Fixed,
    Dynamic,
    KinematicPosition,
    KinematicVelocity,
}

/// Material and initial transform for one collider-backed rigid body.
#[derive(
    Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PhysicsBodyDesc2D {
    pub body_type: PhysicsBodyType2D,
    pub shape: PhysicsShape2D,
    pub position: [f32; 2],
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "crate::physics_scene::default_density")]
    pub density: f32,
    #[serde(default = "crate::physics_scene::default_friction")]
    pub friction: f32,
    #[serde(default)]
    pub restitution: f32,
}

impl PhysicsBodyDesc2D {
    pub fn fixed_box(position: [f32; 2], half_extents: [f32; 2]) -> Self {
        Self {
            body_type: PhysicsBodyType2D::Fixed,
            shape: PhysicsShape2D::Box { half_extents },
            position,
            rotation: 0.0,
            density: 1.0,
            friction: 0.7,
            restitution: 0.0,
        }
    }

    pub fn dynamic_ball(position: [f32; 2], radius: f32) -> Self {
        Self {
            body_type: PhysicsBodyType2D::Dynamic,
            shape: PhysicsShape2D::Ball { radius },
            position,
            rotation: 0.0,
            density: 1.0,
            friction: 0.7,
            restitution: 0.0,
        }
    }

    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            self.position.iter().all(|v| v.is_finite()) && self.rotation.is_finite(),
            "invalid 2D body transform"
        );
        ensure!(
            self.density.is_finite()
                && self.density > 0.0
                && self.friction.is_finite()
                && (0.0..=1.0).contains(&self.friction)
                && self.restitution.is_finite()
                && (0.0..=1.0).contains(&self.restitution),
            "invalid 2D body material"
        );
        match self.shape {
            PhysicsShape2D::Ball { radius } => {
                ensure!(radius.is_finite() && radius > 0.0, "invalid 2D ball radius")
            }
            PhysicsShape2D::Box { half_extents } => ensure!(
                half_extents.iter().all(|v| v.is_finite() && *v > 0.0),
                "invalid 2D box half extents"
            ),
            PhysicsShape2D::CapsuleY {
                half_height,
                radius,
            } => ensure!(
                half_height.is_finite() && half_height >= 0.0 && radius.is_finite() && radius > 0.0,
                "invalid 2D capsule dimensions"
            ),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// A body handle scoped to the `PhysicsWorld2D` that created it.
pub struct PhysicsBodyHandle2D {
    world_id: u64,
    handle: rp::RigidBodyHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsPose2D {
    pub position: [f32; 2],
    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsRayHit2D {
    pub body: PhysicsBodyHandle2D,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsCharacterMove2D {
    pub translation: [f32; 2],
    pub grounded: bool,
    pub sliding_down_slope: bool,
}

/// Rapier-backed 2D physics world advanced at Rgine's 60 Hz fixed tick.
///
/// This module is optional (`rgine-runtime/physics-2d`) so projects can leave
/// its code and dependencies out of lean builds. A world owns its bodies; drop
/// it at a scene boundary when the scene's physics should be unloaded.
pub struct PhysicsWorld2D {
    inner: rp::PhysicsWorld,
    events: EventQueue<rp::CollisionEvent, rp::ColliderHandle, PhysicsBodyHandle2D>,
    world_id: u64,
    tick: u64,
}

impl PhysicsWorld2D {
    pub fn new(gravity: [f32; 2]) -> Result<Self> {
        ensure!(gravity.iter().all(|v| v.is_finite()), "invalid 2D gravity");
        let mut inner = rp::PhysicsWorld::new();
        inner.gravity = rp::Vector::new(gravity[0], gravity[1]);
        inner.integration_parameters.dt = FIXED_STEP;
        Ok(Self {
            inner,
            events: EventQueue::new(),
            world_id: NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed),
            tick: 0,
        })
    }

    pub fn insert(&mut self, desc: PhysicsBodyDesc2D) -> Result<PhysicsBodyHandle2D> {
        self.insert_body(&desc, false)
    }

    /// Create a nonblocking trigger. Sensors participate in overlap events
    /// but are invisible to solid ray queries and character movement.
    pub fn insert_sensor(&mut self, desc: PhysicsBodyDesc2D) -> Result<PhysicsBodyHandle2D> {
        self.insert_body(&desc, true)
    }

    pub(crate) fn insert_body(
        &mut self,
        desc: &PhysicsBodyDesc2D,
        sensor: bool,
    ) -> Result<PhysicsBodyHandle2D> {
        desc.validate()?;
        let position = rp::Vector::new(desc.position[0], desc.position[1]);
        let body = match desc.body_type {
            PhysicsBodyType2D::Fixed => rp::RigidBodyBuilder::fixed(),
            PhysicsBodyType2D::Dynamic => rp::RigidBodyBuilder::dynamic(),
            PhysicsBodyType2D::KinematicPosition => {
                rp::RigidBodyBuilder::kinematic_position_based()
            }
            PhysicsBodyType2D::KinematicVelocity => {
                rp::RigidBodyBuilder::kinematic_velocity_based()
            }
        }
        .translation(position)
        .rotation(desc.rotation);
        let collider = match desc.shape {
            PhysicsShape2D::Ball { radius } => rp::ColliderBuilder::ball(radius),
            PhysicsShape2D::Box { half_extents } => {
                rp::ColliderBuilder::cuboid(half_extents[0], half_extents[1])
            }
            PhysicsShape2D::CapsuleY {
                half_height,
                radius,
            } => rp::ColliderBuilder::capsule_y(half_height, radius),
        }
        .sensor(sensor)
        .active_events(rp::ActiveEvents::COLLISION_EVENTS)
        .active_collision_types(if sensor {
            rp::ActiveCollisionTypes::default()
                | rp::ActiveCollisionTypes::KINEMATIC_FIXED
                | rp::ActiveCollisionTypes::KINEMATIC_KINEMATIC
        } else {
            rp::ActiveCollisionTypes::default()
        })
        .density(desc.density)
        .friction(desc.friction)
        .restitution(desc.restitution);
        let (handle, _) = self.inner.insert(body, collider);
        Ok(PhysicsBodyHandle2D {
            world_id: self.world_id,
            handle,
        })
    }

    /// Remove a body and its attached collider. Returns false for stale or
    /// foreign-world handles.
    pub fn remove(&mut self, handle: PhysicsBodyHandle2D) -> bool {
        if !self.valid(handle) || !self.inner.bodies.contains(handle.handle) {
            return false;
        }
        // End events arrive on the next step, after Rapier drops the collider.
        for &collider in self.inner.bodies[handle.handle].colliders() {
            self.events.retire(collider, handle);
        }
        self.inner.remove_body(handle.handle);
        true
    }

    /// Read a live body's world transform.
    pub fn pose(&self, handle: PhysicsBodyHandle2D) -> Option<PhysicsPose2D> {
        let body = self
            .inner
            .bodies
            .get(handle.handle)
            .filter(|_| self.valid(handle))?;
        let position = body.translation();
        Some(PhysicsPose2D {
            position: [position.x, position.y],
            rotation: body.rotation().angle(),
        })
    }

    /// Read a live body's linear velocity in world units per second.
    pub fn linear_velocity(&self, handle: PhysicsBodyHandle2D) -> Option<[f32; 2]> {
        let velocity = self
            .inner
            .bodies
            .get(handle.handle)
            .filter(|_| self.valid(handle))?
            .linvel();
        Some([velocity.x, velocity.y])
    }

    /// Set velocity on a dynamic or velocity-based kinematic body. Invalid values and handles
    /// return false.
    pub fn set_linear_velocity(&mut self, handle: PhysicsBodyHandle2D, velocity: [f32; 2]) -> bool {
        if !velocity.iter().all(|v| v.is_finite()) {
            return false;
        }
        if !self.valid(handle) {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if !body.is_dynamic() && body.body_type() != rp::RigidBodyType::KinematicVelocityBased {
            return false;
        }
        body.set_linvel(rp::Vector::new(velocity[0], velocity[1]), true);
        true
    }

    /// Apply an instantaneous impulse to a dynamic body.
    pub fn apply_impulse(&mut self, handle: PhysicsBodyHandle2D, impulse: [f32; 2]) -> bool {
        if !impulse.iter().all(|v| v.is_finite()) {
            return false;
        }
        if !self.valid(handle) {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if !body.is_dynamic() {
            return false;
        }
        body.apply_impulse(rp::Vector::new(impulse[0], impulse[1]), true);
        true
    }

    /// Move a position-based kinematic body toward a target pose over the next fixed step.
    pub fn set_kinematic_target(
        &mut self,
        handle: PhysicsBodyHandle2D,
        position: [f32; 2],
        rotation: f32,
    ) -> bool {
        if !position.iter().all(|v| v.is_finite()) || !rotation.is_finite() {
            return false;
        }
        if !self.valid(handle) {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if body.body_type() != rp::RigidBodyType::KinematicPositionBased {
            return false;
        }
        body.set_next_kinematic_position(rp::Pose::new(
            rp::Vector::new(position[0], position[1]),
            rotation,
        ));
        true
    }

    /// Cast against the current world state. The input direction is normalized
    /// and the returned distance is in world units.
    pub fn cast_ray(
        &self,
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
    ) -> Option<PhysicsRayHit2D> {
        if !origin.iter().all(|v| v.is_finite())
            || !direction.iter().all(|v| v.is_finite())
            || !max_distance.is_finite()
            || max_distance <= 0.0
        {
            return None;
        }
        let direction = Vec2::from_array(direction);
        let length_squared = direction.length_squared();
        if !length_squared.is_finite() || length_squared <= f32::EPSILON {
            return None;
        }
        let ray = rp::Ray::new(
            rp::Vector::new(origin[0], origin[1]),
            rp::Vector::new(direction.x, direction.y).normalize(),
        );
        let (collider_handle, distance) = self.inner.cast_ray(
            &ray,
            max_distance,
            true,
            rp::QueryFilter::default().exclude_sensors(),
        )?;
        let collider = self.inner.colliders.get(collider_handle)?;
        Some(PhysicsRayHit2D {
            body: PhysicsBodyHandle2D {
                world_id: self.world_id,
                handle: collider.parent()?,
            },
            distance,
        })
    }

    /// Resolve one movement for a position-based kinematic body against the last
    /// stepped world. The body must have a collider. Small steps are enabled;
    /// rotation remains controlled separately by the caller.
    pub fn move_character(
        &mut self,
        handle: PhysicsBodyHandle2D,
        desired_translation: [f32; 2],
    ) -> Option<PhysicsCharacterMove2D> {
        if !self.valid(handle) || !desired_translation.iter().all(|v| v.is_finite()) {
            return None;
        }
        let (pose, movement) = {
            let body = self.inner.bodies.get(handle.handle)?;
            if body.body_type() != rp::RigidBodyType::KinematicPositionBased {
                return None;
            }
            let collider = self.inner.colliders.get(*body.colliders().first()?)?;
            if collider.is_sensor() {
                return None;
            }
            let queries = self.inner.query_pipeline_with_filter(
                rp::QueryFilter::default()
                    .exclude_sensors()
                    .exclude_rigid_body(handle.handle),
            );
            let controller = KinematicCharacterController {
                autostep: Some(CharacterAutostep {
                    max_height: CharacterLength::Absolute(0.25),
                    min_width: CharacterLength::Absolute(0.5),
                    include_dynamic_bodies: false,
                }),
                ..KinematicCharacterController::default()
            };
            let movement = controller.move_shape(
                FIXED_STEP,
                &queries,
                collider.shape(),
                body.position(),
                rp::Vector::new(desired_translation[0], desired_translation[1]),
                |_| {},
            );
            (
                rp::Pose::new(
                    body.translation() + movement.translation,
                    body.rotation().angle(),
                ),
                movement,
            )
        };
        self.inner
            .bodies
            .get_mut(handle.handle)?
            .set_next_kinematic_position(pose);
        Some(PhysicsCharacterMove2D {
            translation: [movement.translation.x, movement.translation.y],
            grounded: movement.grounded,
            sliding_down_slope: movement.is_sliding_down_slope,
        })
    }

    /// Advance one deterministic 1/60-second simulation step.
    pub fn step(&mut self) {
        self.inner.step_with_events(&(), &self.events);
        self.tick = self.tick.saturating_add(1);
        self.events.finish(self.tick, |collider| {
            let handle = self.inner.colliders.get(collider)?.parent()?;
            Some(PhysicsBodyHandle2D {
                world_id: self.world_id,
                handle,
            })
        });
    }

    /// Events for the last completed tick, replaced on each step.
    pub fn events(&self) -> &[PhysicsEvent<PhysicsBodyHandle2D>] {
        self.events.as_slice()
    }

    // Prime scene queries without consuming a simulation tick. Keep initial
    // overlap notifications queued for the first completed step.
    pub(crate) fn initialize_queries(&mut self) {
        self.inner.detect_collisions(&(), &self.events);
        // The collision-only pass consumes the insertion updates without
        // enrolling the bodies in solver islands. Queue them for the first tick.
        for (_, body) in self
            .inner
            .bodies
            .iter_mut()
            .filter(|(_, body)| body.is_dynamic())
        {
            body.wake_up(true);
        }
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    fn valid(&self, handle: PhysicsBodyHandle2D) -> bool {
        self.world_id == handle.world_id
    }
}

#[cfg(feature = "scene-inspector")]
crate::physics_inspector::world_methods!(
    PhysicsWorld2D,
    PhysicsBodyHandle2D,
    PhysicsPose2D,
    |pose| rp::Pose::new(rp::Vector::from_array(pose.position), pose.rotation),
    |body| body.angvel(),
    0.
);

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_and_ball() -> (PhysicsWorld2D, PhysicsBodyHandle2D) {
        let mut world = PhysicsWorld2D::new([0.0, -9.81]).unwrap();
        world
            .insert(PhysicsBodyDesc2D::fixed_box([0.0, -0.5], [8.0, 0.5]))
            .unwrap();
        let ball = world
            .insert(PhysicsBodyDesc2D::dynamic_ball([0.0, 3.0], 0.5))
            .unwrap();
        (world, ball)
    }

    #[test]
    fn dynamic_body_falls_and_contacts_static_geometry() {
        let (mut world, ball) = floor_and_ball();
        for _ in 0..240 {
            world.step();
        }
        let pose = world.pose(ball).unwrap();
        assert!((pose.position[1] - 0.5).abs() < 0.03, "{pose:?}");
        assert_eq!(world.tick(), 240);
    }

    #[test]
    fn fixed_step_replays_the_same_local_simulation() {
        let (mut a, body_a) = floor_and_ball();
        let (mut b, body_b) = floor_and_ball();
        for _ in 0..180 {
            a.step();
            b.step();
        }
        assert_eq!(a.pose(body_a), b.pose(body_b));
        assert_eq!(a.linear_velocity(body_a), b.linear_velocity(body_b));
    }

    #[test]
    fn kinematic_target_moves_and_ray_returns_body_handle() {
        let mut world = PhysicsWorld2D::new([0.0, 0.0]).unwrap();
        let mut desc = PhysicsBodyDesc2D::fixed_box([2.0, 0.0], [0.5, 0.5]);
        desc.body_type = PhysicsBodyType2D::KinematicPosition;
        let body = world.insert(desc).unwrap();
        assert!(world.set_kinematic_target(body, [1.0, 0.0], 0.0));
        world.step();
        assert!((world.pose(body).unwrap().position[0] - 1.0).abs() < 0.001);
        let hit = world.cast_ray([0.0, 0.0], [3.0, 0.0], 4.0).unwrap();
        assert_eq!(hit.body, body);
        assert!((hit.distance - 0.5).abs() < 0.01);
    }

    #[test]
    fn rejects_invalid_descriptions_and_stale_handles() {
        let mut world = PhysicsWorld2D::new([0.0, -9.81]).unwrap();
        let mut invalid = PhysicsBodyDesc2D::dynamic_ball([0.0, 1.0], 0.0);
        assert!(world.insert(invalid).is_err());
        invalid = PhysicsBodyDesc2D::dynamic_ball([0.0, 1.0], 0.5);
        let body = world.insert(invalid).unwrap();
        assert!(world.remove(body));
        assert!(!world.remove(body));
        assert_eq!(world.pose(body), None);
        assert!(!world.set_linear_velocity(body, [1.0, 0.0]));
    }

    #[test]
    fn handles_cannot_be_reused_in_another_world() {
        let mut a = PhysicsWorld2D::new([0.0, 0.0]).unwrap();
        let mut b = PhysicsWorld2D::new([0.0, 0.0]).unwrap();
        let body_a = a
            .insert(PhysicsBodyDesc2D::dynamic_ball([0.0, 1.0], 0.5))
            .unwrap();
        b.insert(PhysicsBodyDesc2D::dynamic_ball([0.0, 2.0], 0.5))
            .unwrap();
        assert_eq!(b.pose(body_a), None);
        assert!(!b.remove(body_a));
        assert!(!b.apply_impulse(body_a, [1.0, 0.0]));
    }

    #[test]
    fn fixed_bodies_reject_dynamic_commands() {
        let mut world = PhysicsWorld2D::new([0.0, 0.0]).unwrap();
        let body = world
            .insert(PhysicsBodyDesc2D::fixed_box([0.0, 0.0], [1.0, 1.0]))
            .unwrap();
        assert!(!world.set_linear_velocity(body, [1.0, 0.0]));
        assert!(!world.apply_impulse(body, [1.0, 0.0]));
    }

    #[test]
    fn character_controller_resolves_floor_contact_and_reports_grounded() {
        let mut world = PhysicsWorld2D::new([0.0, -9.81]).unwrap();
        world
            .insert(PhysicsBodyDesc2D::fixed_box([0.0, -0.5], [8.0, 0.5]))
            .unwrap();
        let mut character = PhysicsBodyDesc2D::dynamic_ball([0.0, 2.0], 0.5);
        character.body_type = PhysicsBodyType2D::KinematicPosition;
        let body = world.insert(character).unwrap();
        world.step();
        let movement = world.move_character(body, [0.0, -2.0]).unwrap();
        assert!(movement.grounded);
        assert!(movement.translation[1] > -2.0 && movement.translation[1] < -1.0);
        world.step();
        assert!(world.pose(body).unwrap().position[1] >= 0.49);
    }
}

#[cfg(test)]
crate::physics_event_tests::event_tests!(PhysicsWorld2D, PhysicsBodyDesc2D, PhysicsBodyType2D, 2);
