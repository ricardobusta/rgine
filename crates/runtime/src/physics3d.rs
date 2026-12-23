//! Optional fixed-step 3D rigid-body physics.
use crate::{PhysicsEvent, physics_events::EventQueue};
use anyhow::{Context, Result, ensure};
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::prelude as rp;
use std::sync::atomic::{AtomicU64, Ordering};

const FIXED_STEP: f32 = 1.0 / 60.0;
pub(crate) const MAX_MESH_VERTICES: usize = 65_536;
pub(crate) const MAX_MESH_TRIANGLES: usize = 65_536;
const MAX_MESH_COORDINATE: f32 = 1_000_000.;
static NEXT_WORLD_ID_3D: AtomicU64 = AtomicU64::new(1);

/// Collider shape with dimensions in world units.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PhysicsShape3D {
    Ball {
        radius: f32,
    },
    Box {
        half_extents: [f32; 3],
    },
    CapsuleY {
        half_height: f32,
        radius: f32,
    },
    /// Indexed triangles in body-local coordinates for a fixed solid collider.
    Trimesh {
        vertices: Vec<[f32; 3]>,
        triangles: Vec<[u32; 3]>,
    },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsBodyType3D {
    Fixed,
    Dynamic,
    KinematicPosition,
    KinematicVelocity,
}

/// Initial body pose and contact material. Rotation is a quaternion `[x,y,z,w]`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhysicsBodyDesc3D {
    pub body_type: PhysicsBodyType3D,
    pub shape: PhysicsShape3D,
    pub position: [f32; 3],
    #[serde(default = "crate::physics_scene::identity_rotation")]
    pub rotation: [f32; 4],
    #[serde(default = "crate::physics_scene::default_density")]
    pub density: f32,
    #[serde(default = "crate::physics_scene::default_friction")]
    pub friction: f32,
    #[serde(default)]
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

    fn validated_rotation(&self) -> Result<rp::Rotation> {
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

    pub(crate) fn validate(&self, sensor: bool) -> Result<rp::Rotation> {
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
        match &self.shape {
            PhysicsShape3D::Ball { radius } => {
                ensure!(
                    radius.is_finite() && *radius > 0.0,
                    "invalid 3D ball radius"
                )
            }
            PhysicsShape3D::Box { half_extents } => ensure!(
                half_extents.iter().all(|v| v.is_finite() && *v > 0.0),
                "invalid 3D box half extents"
            ),
            PhysicsShape3D::CapsuleY {
                half_height,
                radius,
            } => ensure!(
                half_height.is_finite()
                    && *half_height >= 0.0
                    && radius.is_finite()
                    && *radius > 0.0,
                "invalid 3D capsule dimensions"
            ),
            PhysicsShape3D::Trimesh {
                vertices,
                triangles,
            } => {
                ensure!(
                    self.body_type == PhysicsBodyType3D::Fixed && !sensor,
                    "triangle meshes require a fixed solid body"
                );
                validate_mesh(vertices, triangles)?;
            }
        }
        Ok(rotation)
    }
}

fn validate_mesh(vertices: &[[f32; 3]], triangles: &[[u32; 3]]) -> Result<()> {
    ensure!(
        (3..=MAX_MESH_VERTICES).contains(&vertices.len())
            && (1..=MAX_MESH_TRIANGLES).contains(&triangles.len()),
        "invalid triangle mesh size"
    );
    ensure!(
        vertices
            .iter()
            .flatten()
            .all(|v| v.abs() <= MAX_MESH_COORDINATE),
        "invalid triangle mesh vertex coordinates"
    );
    for (index, triangle) in triangles.iter().enumerate() {
        let [Some(a), Some(b), Some(c)] = triangle.map(|i| vertices.get(i as usize)) else {
            anyhow::bail!("triangle {index} index out of range");
        };
        let [a, b, c] = [*a, *b, *c].map(rp::Vector::from_array);
        let u = b - a;
        let v = c - a;
        let max_edge_squared = u
            .length_squared()
            .max(v.length_squared())
            .max((c - b).length_squared());
        let area_squared = u.cross(v).length_squared();
        ensure!(
            area_squared > (max_edge_squared * max_edge_squared * 1e-12).max(f32::MIN_POSITIVE),
            "degenerate triangle {index}"
        );
    }
    Ok(())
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsCharacterMove3D {
    pub translation: [f32; 3],
    pub grounded: bool,
    pub sliding_down_slope: bool,
}

/// Rapier-backed 3D physics world advanced at Rgine's 60 Hz fixed tick.
///
/// Enable `rgine-runtime/physics-3d` to include it in a build. Drop the world at
/// a scene boundary to release its bodies and colliders together.
pub struct PhysicsWorld3D {
    inner: rp::PhysicsWorld,
    events: EventQueue<rp::CollisionEvent, rp::ColliderHandle, PhysicsBodyHandle3D>,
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
            events: EventQueue::new(),
            world_id: NEXT_WORLD_ID_3D.fetch_add(1, Ordering::Relaxed),
            tick: 0,
        })
    }

    pub fn insert(&mut self, desc: PhysicsBodyDesc3D) -> Result<PhysicsBodyHandle3D> {
        self.insert_body(&desc, false)
    }

    /// Create a nonblocking trigger. Sensors participate in overlap events
    /// but are invisible to solid ray queries and character movement.
    pub fn insert_sensor(&mut self, desc: PhysicsBodyDesc3D) -> Result<PhysicsBodyHandle3D> {
        self.insert_body(&desc, true)
    }

    pub(crate) fn insert_body(
        &mut self,
        desc: &PhysicsBodyDesc3D,
        sensor: bool,
    ) -> Result<PhysicsBodyHandle3D> {
        let rotation = desc.validate(sensor)?;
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
        let collider = match &desc.shape {
            PhysicsShape3D::Ball { radius } => rp::ColliderBuilder::ball(*radius),
            PhysicsShape3D::Box { half_extents } => {
                rp::ColliderBuilder::cuboid(half_extents[0], half_extents[1], half_extents[2])
            }
            PhysicsShape3D::CapsuleY {
                half_height,
                radius,
            } => rp::ColliderBuilder::capsule_y(*half_height, *radius),
            PhysicsShape3D::Trimesh {
                vertices,
                triangles,
            } => rp::ColliderBuilder::trimesh_with_flags(
                vertices
                    .iter()
                    .copied()
                    .map(rp::Vector::from_array)
                    .collect(),
                triangles.clone(),
                rp::TriMeshFlags::FIX_INTERNAL_EDGES_TWO_SIDED
                    | rp::TriMeshFlags::DELETE_DUPLICATE_TRIANGLES,
            )
            .context("building triangle mesh collider")?,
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
        // End events arrive on the next step, after Rapier drops the collider.
        for &collider in self.inner.bodies[handle.handle].colliders() {
            self.events.retire(collider, handle);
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
        if !body.is_dynamic() && body.body_type() != rp::RigidBodyType::KinematicVelocityBased {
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
        if body.body_type() != rp::RigidBodyType::KinematicPositionBased {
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
        let (collider_handle, distance) = self.inner.cast_ray(
            &ray,
            max_distance,
            true,
            rp::QueryFilter::default().exclude_sensors(),
        )?;
        let collider = self.inner.colliders.get(collider_handle)?;
        Some(PhysicsRayHit3D {
            body: PhysicsBodyHandle3D {
                world_id: self.world_id,
                handle: collider.parent()?,
            },
            distance,
        })
    }

    pub(crate) fn foot_ground(&self, origin: [f32; 3], distance: f32) -> Option<f32> {
        if !origin.iter().all(|value| value.is_finite()) {
            return None;
        }
        let ray = rp::Ray::new(
            rp::Vector::new(origin[0], origin[1], origin[2]),
            -rp::Vector::Y,
        );
        let (_, hit) = self.inner.cast_ray_and_get_normal(
            &ray,
            distance,
            false,
            rp::QueryFilter::only_fixed().exclude_sensors(),
        )?;
        (hit.normal.y > 0.1).then_some(origin[1] - hit.time_of_impact)
    }

    /// Resolve one movement for a position-based kinematic body against the last
    /// stepped world. The body must have a collider. Small steps are enabled;
    /// rotation remains controlled separately by the caller.
    pub fn move_character(
        &mut self,
        handle: PhysicsBodyHandle3D,
        desired_translation: [f32; 3],
    ) -> Option<PhysicsCharacterMove3D> {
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
                rp::Vector::new(
                    desired_translation[0],
                    desired_translation[1],
                    desired_translation[2],
                ),
                |_| {},
            );
            (
                rp::Pose::from_parts(body.translation() + movement.translation, *body.rotation()),
                movement,
            )
        };
        self.inner
            .bodies
            .get_mut(handle.handle)?
            .set_next_kinematic_position(pose);
        Some(PhysicsCharacterMove3D {
            translation: [
                movement.translation.x,
                movement.translation.y,
                movement.translation.z,
            ],
            grounded: movement.grounded,
            sliding_down_slope: movement.is_sliding_down_slope,
        })
    }

    pub fn step(&mut self) {
        self.inner.step_with_events(&(), &self.events);
        self.tick = self.tick.saturating_add(1);
        self.events.finish(self.tick, |collider| {
            let handle = self.inner.colliders.get(collider)?.parent()?;
            Some(PhysicsBodyHandle3D {
                world_id: self.world_id,
                handle,
            })
        });
    }

    /// Events for the last completed tick, replaced on each step.
    pub fn events(&self) -> &[PhysicsEvent<PhysicsBodyHandle3D>] {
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

    fn valid(&self, handle: PhysicsBodyHandle3D) -> bool {
        self.world_id == handle.world_id
    }
}

#[cfg(feature = "scene-inspector")]
crate::physics_inspector::world_methods!(
    PhysicsWorld3D,
    PhysicsBodyHandle3D,
    PhysicsPose3D,
    |pose| rp::Pose::from_parts(
        rp::Vector::from_array(pose.position),
        rp::Rotation::from_array(pose.rotation),
    ),
    |body| body.angvel().to_array(),
    rp::Vector::ZERO
);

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
    fn transformed_mesh_uses_triangle_geometry_for_rays_and_character_movement() -> Result<()> {
        let mut world = PhysicsWorld3D::new([0., -9.81, 0.])?;
        let mut terrain = PhysicsBodyDesc3D::fixed_box([3., 1., -1.], [1.; 3]);
        terrain.rotation = rp::Rotation::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array();
        terrain.shape = PhysicsShape3D::Trimesh {
            vertices: vec![[-2., 0., -2.], [2., 0., -2.], [-2., 0., 2.]],
            triangles: vec![[0, 2, 1]],
        };
        let floor = world.insert(terrain)?;
        world.initialize_queries();

        for (origin, direction) in [([2., 3., 0.], [0., -1., 0.]), ([2., -1., 0.], [0., 1., 0.])] {
            let hit = world
                .cast_ray(origin, direction, 4.)
                .expect("inside the triangle");
            assert_eq!(hit.body, floor);
            assert!((hit.distance - 2.).abs() < 0.001);
        }
        assert!(
            world.cast_ray([4., 3., -2.], [0., -1., 0.], 4.).is_none(),
            "the empty half of the bounding box must not block rays"
        );

        let mut actor = PhysicsBodyDesc3D::dynamic_ball([2., 3., 0.], 0.25);
        actor.body_type = PhysicsBodyType3D::KinematicPosition;
        let actor = world.insert(actor)?;
        world.step();
        let movement = world
            .move_character(actor, [0., -3., 0.])
            .expect("kinematic actor");
        assert!(movement.grounded);
        assert!(
            (-1.76..-1.72).contains(&movement.translation[1]),
            "{movement:?}"
        );
        world.step();
        assert!(world.pose(actor).unwrap().position[1] > 1.24);
        Ok(())
    }

    #[test]
    fn invalid_rotation_and_stale_handles_are_rejected() {
        let mut world = PhysicsWorld3D::new([0.0, -9.81, 0.0]).unwrap();
        let mut desc = PhysicsBodyDesc3D::dynamic_ball([0.0, 1.0, 0.0], 0.5);
        desc.rotation = [0.0; 4];
        assert!(world.insert_body(&desc, false).is_err());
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

    #[test]
    fn character_controller_resolves_floor_contact_and_reports_grounded() {
        let mut world = PhysicsWorld3D::new([0.0, -9.81, 0.0]).unwrap();
        world
            .insert(PhysicsBodyDesc3D::fixed_box(
                [0.0, -0.5, 0.0],
                [8.0, 0.5, 8.0],
            ))
            .unwrap();
        let mut character = PhysicsBodyDesc3D::dynamic_ball([0.0, 2.0, 0.0], 0.5);
        character.body_type = PhysicsBodyType3D::KinematicPosition;
        let body = world.insert(character).unwrap();
        world.step();

        let movement = world.move_character(body, [0.0, -2.0, 0.0]).unwrap();
        assert!(movement.grounded);
        assert!(movement.translation[1] < -1.0 && movement.translation[1] > -2.0);
        world.step();
        assert!(world.pose(body).unwrap().position[1] >= 0.49);
    }
}

#[cfg(test)]
crate::physics_event_tests::event_tests!(PhysicsWorld3D, PhysicsBodyDesc3D, PhysicsBodyType3D, 3);
