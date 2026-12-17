//! Shared transition contract exercised against each physics backend.
macro_rules! event_tests {
    ($world:ident, $desc:ident, $kind:ident, $dim:literal) => {
        mod event_tests {
            use super::{$desc as Desc, $kind as BodyType, $world as World};
            use crate::PhysicsEvent;
            const DIM: usize = $dim;

            fn along_x(x: f32) -> [f32; DIM] {
                let mut vector = [0.0; DIM];
                vector[0] = x;
                vector
            }

            #[test]
            fn priming_queries_keeps_dynamic_bodies_under_gravity() {
                let mut world = World::new(along_x(9.81)).unwrap();
                let body = world.insert(Desc::dynamic_ball([0.0; DIM], 0.5)).unwrap();
                world.initialize_queries();
                assert_eq!(world.tick(), 0);
                world.step();
                assert!(world.pose(body).unwrap().position[0] > 0.);
                assert!(world.linear_velocity(body).unwrap()[0] > 0.);
            }

            #[test]
            fn sensors_ignore_rays_and_character_casts_and_emit_one_transition_per_boundary() {
                use crate::PhysicsEventKind::{SensorEntered, SensorExited};
                let mut world = World::new([0.0; DIM]).unwrap();
                let zone = Desc::fixed_box([0.0; DIM], [0.75; DIM]);
                let sensor = world.insert_sensor(zone).unwrap();
                let mut actor = Desc::dynamic_ball(along_x(-2.0), 0.25);
                actor.body_type = BodyType::KinematicPosition;
                let body = world.insert(actor).unwrap();
                let wall = world
                    .insert(Desc::fixed_box(along_x(3.0), [0.5; DIM]))
                    .unwrap();
                world.step();
                assert!(world.events().is_empty());
                assert_eq!(
                    world
                        .cast_ray(along_x(-1.0), along_x(1.0), 5.0)
                        .unwrap()
                        .body,
                    wall
                );
                assert!(!world.set_linear_velocity(body, [1.0; DIM]));
                let delta = along_x(2.0);
                assert_eq!(
                    world.move_character(body, delta).unwrap().translation,
                    delta
                );
                world.step();
                // The solver samples contacts before integrating this tick's movement.
                assert!(world.events().is_empty());
                world.step();
                assert_eq!(
                    world.events(),
                    &[PhysicsEvent {
                        tick: 3,
                        bodies: [sensor, body],
                        kind: SensorEntered,
                        removed: false
                    }]
                );
                world.step();
                assert!(world.events().is_empty());
                world.move_character(body, delta).unwrap();
                world.step();
                assert!(world.events().is_empty());
                world.step();
                assert_eq!(
                    world.events(),
                    &[PhysicsEvent {
                        tick: 6,
                        bodies: [sensor, body],
                        kind: SensorExited,
                        removed: false
                    }]
                );
                assert_eq!(world.pose(body).unwrap().position, delta);
            }

            #[test]
            fn sensor_removal_preserves_old_handles_and_orders_simultaneous_events() {
                use crate::PhysicsEventKind::{SensorEntered, SensorExited};
                let mut world = World::new([0.0; DIM]).unwrap();
                let zone = || Desc::fixed_box([0.0; DIM], [1.0; DIM]);
                let first = world.insert_sensor(zone()).unwrap();
                let second = world.insert_sensor(zone()).unwrap();
                let ball = || Desc::dynamic_ball([0.0; DIM], 0.25);
                let old = world.insert(ball()).unwrap();
                world.step();
                assert_eq!(world.events().len(), 2);
                assert_eq!(world.events()[0].bodies, [first, old]);
                assert_eq!(world.events()[1].bodies, [second, old]);
                assert!(world.remove(old));
                let new = world.insert(ball()).unwrap();
                assert_ne!(old, new);
                world.step();
                assert_eq!(world.events().len(), 4);
                for (pair, sensor) in world
                    .events()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip([first, second])
                {
                    assert_eq!(
                        pair[0],
                        PhysicsEvent {
                            tick: 2,
                            bodies: [sensor, old],
                            kind: SensorExited,
                            removed: true
                        }
                    );
                    assert_eq!(
                        pair[1],
                        PhysicsEvent {
                            tick: 2,
                            bodies: [sensor, new],
                            kind: SensorEntered,
                            removed: false
                        }
                    );
                }
                assert!(world.remove(new));
                assert!(world.remove(first));
                assert!(world.remove(second));
                world.step();
                assert_eq!(world.events().len(), 2);
                assert!(
                    world
                        .events()
                        .iter()
                        .all(|e| e.removed && e.kind == SensorExited)
                );
                world.step();
                assert!(world.events().is_empty());
            }

            #[test]
            fn solid_contact_starts_and_ends_on_separation() {
                use crate::PhysicsEventKind::{ContactEnded, ContactStarted};
                let mut world = World::new([0.0; DIM]).unwrap();
                let wall = world
                    .insert(Desc::fixed_box([0.0; DIM], [0.5; DIM]))
                    .unwrap();
                let body = world
                    .insert(Desc::dynamic_ball(along_x(0.74), 0.25))
                    .unwrap();
                world.step();
                assert_eq!(
                    world.events(),
                    &[PhysicsEvent {
                        tick: 1,
                        bodies: [wall, body],
                        kind: ContactStarted,
                        removed: false
                    }]
                );
                assert!(world.set_linear_velocity(body, along_x(6.0)));
                world.step();
                assert!(world.events().is_empty());
                world.step();
                assert_eq!(
                    world.events(),
                    &[PhysicsEvent {
                        tick: 3,
                        bodies: [wall, body],
                        kind: ContactEnded,
                        removed: false
                    }]
                );
                world.step();
                assert!(world.events().is_empty());
            }

            #[test]
            fn velocity_kinematics_reject_position_commands() {
                let mut world = World::new([0.0; DIM]).unwrap();
                let mut actor = Desc::dynamic_ball([0.0; DIM], 0.25);
                actor.body_type = BodyType::KinematicVelocity;
                let rotation = actor.rotation;
                let body = world.insert(actor).unwrap();
                assert!(world.set_linear_velocity(body, [6.0; DIM]));
                assert!(!world.set_kinematic_target(body, [2.0; DIM], rotation));
                assert!(world.move_character(body, [2.0; DIM]).is_none());
                world.step();
                assert!((world.pose(body).unwrap().position[0] - 0.1).abs() < 0.001);
            }
        }
    };
}
pub(crate) use event_tests;
