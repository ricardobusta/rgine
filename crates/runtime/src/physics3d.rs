//! Optional fixed-step 3D rigid-body physics.
use anyhow::{Result, ensure};
use rapier3d::prelude as rp;
use std::sync::atomic::{AtomicU64, Ordering};

const FIXED_STEP: f32 = 1.0 / 60.0;
static NEXT_WORLD_ID_3D: AtomicU64 = AtomicU64::new(1);

/// Primitive collider shape with dimensions in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PhysicsShape3D {
    Ball { radius: f32 },
    Box { half_extents: [f32; 3] },
    CapsuleY { half_height: f32, radius: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsBodyType3D {
    Fixed,
    Dynamic,
    KinematicPosition,
    KinematicVelocity,
}

/// Initial body pose and contact material. Rotation is a quaternion `[x,y,z,w]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsBodyDesc3D {
    pub body_type: PhysicsBodyType3D,
    pub shape: PhysicsShape3D,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub density: f32,
    pub friction: f32,
    pub restitution: f32,
}

impl PhysicsBodyDesc3D {
    pub fn fixed_box(position: [f32; 3], half_extents: [f32; 3]) -> Self {
        Self {
            body_type: PhysicsBodyType3D::Fixed,
            shape: PhysicsShape3D::Box { half_extents },
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            density: 1.0,
            friction: 0.7,
            restitution: 0.0,
        }
    }

    pub fn dynamic_ball(position: [f32; 3], radius: f32) -> Self {
        Self {
            body_type: PhysicsBodyType3D::Dynamic,
            shape: PhysicsShape3D::Ball { radius },
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            density: 1.0,
            friction: 0.7,
            restitution: 0.0,
        }
    }

    fn validated_rotation(self) -> Result<rp::Rotation> {
        ensure!(
            self.position.iter().all(|v| v.is_finite())
                && self.rotation.iter().all(|v| v.is_finite()),
            "invalid 3D body transform"
        );
        let [x, y, z, w] = self.rotation;
        let rotation = rp::Rotation::from_xyzw(x, y, z, w);
        let length_squared = rotation.length_squared();
        ensure!(
            length_squared.is_finite() && length_squared > f32::EPSILON,
            "invalid 3D rotation"
        );
        Ok(rotation.normalize())
    }

    fn validate(self) -> Result<rp::Rotation> {
        let rotation = self.validated_rotation()?;
        ensure!(
            self.density.is_finite()
                && self.density > 0.0
                && self.friction.is_finite()
                && (0.0..=1.0).contains(&self.friction)
                && self.restitution.is_finite()
                && (0.0..=1.0).contains(&self.restitution),
            "invalid 3D body material"
        );
        match self.shape {
            PhysicsShape3D::Ball { radius } => {
                ensure!(radius.is_finite() && radius > 0.0, "invalid 3D ball radius")
            }
            PhysicsShape3D::Box { half_extents } => ensure!(
                half_extents.iter().all(|v| v.is_finite() && *v > 0.0),
                "invalid 3D box half extents"
            ),
            PhysicsShape3D::CapsuleY {
                half_height,
                radius,
            } => ensure!(
                half_height.is_finite() && half_height >= 0.0 && radius.is_finite() && radius > 0.0,
                "invalid 3D capsule dimensions"
            ),
        }
        Ok(rotation)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// A body handle scoped to the `PhysicsWorld3D` that created it.
pub struct PhysicsBodyHandle3D {
    world_id: u64,
    handle: rp::RigidBodyHandle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsPose3D {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsRayHit3D {
    pub body: PhysicsBodyHandle3D,
    pub distance: f32,
}

/// Rapier-backed 3D physics world advanced at Rgine's 60 Hz fixed tick.
///
/// Enable `rgine-runtime/physics-3d` to include it in a build. Drop the world at
/// a scene boundary to release its bodies and colliders together.
pub struct PhysicsWorld3D {
    inner: rp::PhysicsWorld,
    world_id: u64,
    tick: u64,
}

impl PhysicsWorld3D {
    pub fn new(gravity: [f32; 3]) -> Result<Self> {
        ensure!(gravity.iter().all(|v| v.is_finite()), "invalid 3D gravity");
        let mut inner = rp::PhysicsWorld::new();
        inner.gravity = rp::Vector::new(gravity[0], gravity[1], gravity[2]);
        inner.integration_parameters.dt = FIXED_STEP;
        Ok(Self {
            inner,
            world_id: NEXT_WORLD_ID_3D.fetch_add(1, Ordering::Relaxed),
            tick: 0,
        })
    }

    pub fn insert(&mut self, desc: PhysicsBodyDesc3D) -> Result<PhysicsBodyHandle3D> {
        let rotation = desc.validate()?;
        let position = rp::Vector::new(desc.position[0], desc.position[1], desc.position[2]);
        let body = match desc.body_type {
            PhysicsBodyType3D::Fixed => rp::RigidBodyBuilder::fixed(),
            PhysicsBodyType3D::Dynamic => rp::RigidBodyBuilder::dynamic(),
            PhysicsBodyType3D::KinematicPosition => {
                rp::RigidBodyBuilder::kinematic_position_based()
            }
            PhysicsBodyType3D::KinematicVelocity => {
                rp::RigidBodyBuilder::kinematic_velocity_based()
            }
        }
        .pose(rp::Pose::from_parts(position, rotation));
        let collider = match desc.shape {
            PhysicsShape3D::Ball { radius } => rp::ColliderBuilder::ball(radius),
            PhysicsShape3D::Box { half_extents } => {
                rp::ColliderBuilder::cuboid(half_extents[0], half_extents[1], half_extents[2])
            }
            PhysicsShape3D::CapsuleY {
                half_height,
                radius,
            } => rp::ColliderBuilder::capsule_y(half_height, radius),
        }
        .density(desc.density)
        .friction(desc.friction)
        .restitution(desc.restitution);
        let (handle, _) = self.inner.insert(body, collider);
        Ok(PhysicsBodyHandle3D {
            world_id: self.world_id,
            handle,
        })
    }

    /// Remove a body and its collider. Returns false for stale or foreign handles.
    pub fn remove(&mut self, handle: PhysicsBodyHandle3D) -> bool {
        if !self.valid(handle) || !self.inner.bodies.contains(handle.handle) {
            return false;
        }
        self.inner.remove_body(handle.handle);
        true
    }

    /// Read a live body's world transform.
    pub fn pose(&self, handle: PhysicsBodyHandle3D) -> Option<PhysicsPose3D> {
        let body = self
            .inner
            .bodies
            .get(handle.handle)
            .filter(|_| self.valid(handle))?;
        let position = body.translation();
        Some(PhysicsPose3D {
            position: [position.x, position.y, position.z],
            rotation: body.rotation().to_array(),
        })
    }

    pub fn linear_velocity(&self, handle: PhysicsBodyHandle3D) -> Option<[f32; 3]> {
        let velocity = self
            .inner
            .bodies
            .get(handle.handle)
            .filter(|_| self.valid(handle))?
            .linvel();
        Some([velocity.x, velocity.y, velocity.z])
    }

    pub fn set_linear_velocity(&mut self, handle: PhysicsBodyHandle3D, velocity: [f32; 3]) -> bool {
        if !self.valid(handle) || !velocity.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if !body.is_dynamic() && !body.is_kinematic() {
            return false;
        }
        body.set_linvel(rp::Vector::new(velocity[0], velocity[1], velocity[2]), true);
        true
    }

    pub fn apply_impulse(&mut self, handle: PhysicsBodyHandle3D, impulse: [f32; 3]) -> bool {
        if !self.valid(handle) || !impulse.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if !body.is_dynamic() {
            return false;
        }
        body.apply_impulse(rp::Vector::new(impulse[0], impulse[1], impulse[2]), true);
        true
    }

    pub fn set_kinematic_target(
        &mut self,
        handle: PhysicsBodyHandle3D,
        position: [f32; 3],
        rotation: [f32; 4],
    ) -> bool {
        if !self.valid(handle) || !position.iter().all(|v| v.is_finite()) {
            return false;
        }
        let [x, y, z, w] = rotation;
        if !rotation.iter().all(|v| v.is_finite()) {
            return false;
        }
        let rotation = rp::Rotation::from_xyzw(x, y, z, w);
        let length_squared = rotation.length_squared();
        if !length_squared.is_finite() || length_squared <= f32::EPSILON {
            return false;
        }
        let Some(body) = self.inner.bodies.get_mut(handle.handle) else {
            return false;
        };
        if !body.is_kinematic() {
            return false;
        }
        body.set_next_kinematic_position(rp::Pose::from_parts(
            rp::Vector::new(position[0], position[1], position[2]),
            rotation.normalize(),
        ));
        true
    }

    pub fn cast_ray(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
    ) -> Option<PhysicsRayHit3D> {
        if !origin.iter().all(|v| v.is_finite())
            || !direction.iter().all(|v| v.is_finite())
            || !max_distance.is_finite()
            || max_distance <= 0.0
        {
            return None;
        }
        let direction = rp::Vector::new(direction[0], direction[1], direction[2]);
        let length_squared = direction.length_squared();
        if !length_squared.is_finite() || length_squared <= f32::EPSILON {
            return None;
        }
        let ray = rp::Ray::new(
            rp::Vector::new(origin[0], origin[1], origin[2]),
            direction.normalize(),
        );
        let (collider_handle, distance) =
            self.inner
                .cast_ray(&ray, max_distance, true, rp::QueryFilter::default())?;
        let collider = self.inner.colliders.get(collider_handle)?;
        Some(PhysicsRayHit3D {
            body: PhysicsBodyHandle3D {
                world_id: self.world_id,
                handle: collider.parent()?,
            },
            distance,
        })
    }

    pub fn step(&mut self) {
        self.inner.step();
        self.tick = self.tick.saturating_add(1);
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    fn valid(&self, handle: PhysicsBodyHandle3D) -> bool {
        self.world_id == handle.world_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_and_ball() -> (PhysicsWorld3D, PhysicsBodyHandle3D) {
        let mut world = PhysicsWorld3D::new([0.0, -9.81, 0.0]).unwrap();
        world
            .insert(PhysicsBodyDesc3D::fixed_box(
                [0.0, -0.5, 0.0],
                [8.0, 0.5, 8.0],
            ))
            .unwrap();
        let ball = world
            .insert(PhysicsBodyDesc3D::dynamic_ball([0.0, 3.0, 0.0], 0.5))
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
    fn ray_query_reports_body_and_world_distance() {
        let mut world = PhysicsWorld3D::new([0.0, 0.0, 0.0]).unwrap();
        let body = world
            .insert(PhysicsBodyDesc3D::fixed_box(
                [2.0, 0.0, 0.0],
                [0.5, 0.5, 0.5],
            ))
            .unwrap();
        world.step();
        let hit = world
            .cast_ray([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], 4.0)
            .unwrap();
        assert_eq!(hit.body, body);
        assert!((hit.distance - 1.5).abs() < 0.01);
    }

    #[test]
    fn invalid_rotation_and_stale_handles_are_rejected() {
        let mut world = PhysicsWorld3D::new([0.0, -9.81, 0.0]).unwrap();
        let mut desc = PhysicsBodyDesc3D::dynamic_ball([0.0, 1.0, 0.0], 0.5);
        desc.rotation = [0.0; 4];
        assert!(world.insert(desc).is_err());
        desc.rotation = [0.0, 0.0, 0.0, 1.0];
        let body = world.insert(desc).unwrap();
        assert!(world.remove(body));
        assert_eq!(world.pose(body), None);
        assert!(!world.set_linear_velocity(body, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn handles_are_world_scoped_and_fixed_bodies_reject_impulses() {
        let mut a = PhysicsWorld3D::new([0.0, 0.0, 0.0]).unwrap();
        let mut b = PhysicsWorld3D::new([0.0, 0.0, 0.0]).unwrap();
        let fixed = a
            .insert(PhysicsBodyDesc3D::fixed_box([0.0, 0.0, 0.0], [1.0; 3]))
            .unwrap();
        b.insert(PhysicsBodyDesc3D::dynamic_ball([0.0, 2.0, 0.0], 0.5))
            .unwrap();
        assert!(!a.apply_impulse(fixed, [1.0, 0.0, 0.0]));
        assert_eq!(b.pose(fixed), None);
        assert!(!b.remove(fixed));
    }

    #[test]
    fn kinematic_body_accepts_a_normalized_target_pose() {
        let mut world = PhysicsWorld3D::new([0.0, 0.0, 0.0]).unwrap();
        let mut desc = PhysicsBodyDesc3D::fixed_box([2.0, 0.0, 0.0], [0.5; 3]);
        desc.body_type = PhysicsBodyType3D::KinematicPosition;
        let body = world.insert(desc).unwrap();
        assert!(world.set_kinematic_target(body, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 2.0]));
        world.step();
        assert!((world.pose(body).unwrap().position[0] - 1.0).abs() < 0.001);
        assert!(!world.set_kinematic_target(body, [0.0; 3], [f32::INFINITY, 0.0, 0.0, 1.0]));
    }
}
