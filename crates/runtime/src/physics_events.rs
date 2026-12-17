//! Collision notifications shared by both optional physics worlds.
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsEventKind {
    ContactStarted,
    ContactEnded,
    SensorEntered,
    SensorExited,
}

/// A transition for a pair of bodies, in collider slot and generation order.
/// A removed body keeps its original handle here, even if its slot was reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicsEvent<H> {
    pub tick: u64,
    pub bodies: [H; 2],
    pub kind: PhysicsEventKind,
    pub removed: bool,
}

pub(crate) struct EventQueue<E, C, H> {
    pending: Mutex<Vec<E>>,
    retired: HashMap<C, H>,
    events: Vec<PhysicsEvent<H>>,
}

impl<E, C: Eq + std::hash::Hash, H> EventQueue<E, C, H> {
    pub(crate) fn new() -> Self {
        Self {
            pending: Mutex::default(),
            retired: HashMap::new(),
            events: Vec::new(),
        }
    }

    pub(crate) fn retire(&mut self, collider: C, body: H) {
        self.retired.insert(collider, body);
    }

    pub(crate) fn as_slice(&self) -> &[PhysicsEvent<H>] {
        &self.events
    }
}

// The two Rapier crates have separate event traits and handle types.
macro_rules! impl_events {
    ($rapier:ident, $module:ident) => {
        mod $module {
            use super::*;
            use $rapier::prelude as rp;

            impl<H: Send + Sync> rp::EventHandler
                for EventQueue<rp::CollisionEvent, rp::ColliderHandle, H>
            {
                fn handle_collision_event(
                    &self,
                    _: &rp::RigidBodySet,
                    _: &rp::ColliderSet,
                    event: rp::CollisionEvent,
                    _: Option<&rp::ContactPair>,
                ) {
                    self.pending.lock().unwrap().push(event);
                }

                fn handle_contact_force_event(
                    &self,
                    _: f32,
                    _: &rp::RigidBodySet,
                    _: &rp::ColliderSet,
                    _: &rp::ContactPair,
                    _: f32,
                ) {
                }

                fn handle_soft_body_tear_event(
                    &self,
                    _: &rp::SoftBodySet,
                    _: &rp::SoftBodyTearEvent,
                ) {
                }
            }

            fn pair(event: rp::CollisionEvent) -> [rp::ColliderHandle; 2] {
                let mut ids = [event.collider1(), event.collider2()];
                if ids[0].into_raw_parts() > ids[1].into_raw_parts() {
                    ids.swap(0, 1);
                }
                ids
            }

            impl<H: Copy> EventQueue<rp::CollisionEvent, rp::ColliderHandle, H> {
                pub(crate) fn finish(
                    &mut self,
                    tick: u64,
                    lookup: impl Fn(rp::ColliderHandle) -> Option<H>,
                ) {
                    self.events.clear();
                    let pending = self.pending.get_mut().unwrap();
                    // Stable sort preserves the callback order within each pair.
                    pending.sort_by_key(|e| pair(*e).map(|c| c.into_raw_parts()));
                    let resolve = |id| lookup(id).or_else(|| self.retired.get(&id).copied());
                    for event in pending.drain(..) {
                        let [a, b] = pair(event).map(resolve);
                        let (Some(a), Some(b)) = (a, b) else { continue };
                        let kind = match (event.sensor(), event.started()) {
                            (false, true) => PhysicsEventKind::ContactStarted,
                            (false, false) => PhysicsEventKind::ContactEnded,
                            (true, true) => PhysicsEventKind::SensorEntered,
                            (true, false) => PhysicsEventKind::SensorExited,
                        };
                        self.events.push(PhysicsEvent {
                            tick,
                            bodies: [a, b],
                            kind,
                            removed: event.removed(),
                        });
                    }
                    self.retired.clear();
                }
            }
        }
    };
}

#[cfg(feature = "physics-2d")]
impl_events!(rapier2d, events2d);
#[cfg(feature = "physics-3d")]
impl_events!(rapier3d, events3d);
