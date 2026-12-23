//! Scene-owned simulation. Scripts read the previous committed tick and submit
//! one batch of commands. All fallible checks precede changes to the live world.
use crate::project::valid_id;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn default_density() -> f32 {
    1.0
}
pub(crate) fn default_friction() -> f32 {
    0.7
}
#[cfg(feature = "physics-3d")]
pub(crate) fn identity_rotation() -> [f32; 4] {
    [0., 0., 0., 1.]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Body<D> {
    #[serde(default)]
    pub sensor: bool,
    pub desc: D,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "dimension", deny_unknown_fields)]
pub enum PhysicsScene {
    #[cfg(feature = "physics-2d")]
    #[serde(rename = "2d")]
    Two {
        gravity: [f32; 2],
        bodies: BTreeMap<String, Body<crate::PhysicsBodyDesc2D>>,
    },
    #[cfg(feature = "physics-3d")]
    #[serde(rename = "3d")]
    Three {
        gravity: [f32; 3],
        bodies: BTreeMap<String, Body<crate::PhysicsBodyDesc3D>>,
    },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub op: Operation,
    pub vector: Vec<f64>,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Velocity,
    Impulse,
    Move,
}

pub type Commands = BTreeMap<String, Command>;

trait Simulation {
    fn tick(&self) -> u64;
    fn snapshot(&self, include_events: bool) -> Value;
    fn step(&mut self, commands: &Commands) -> Result<()>;
    #[cfg(feature = "scene-inspector")]
    fn inspect(&self, id: &str) -> Result<Value>;
    #[cfg(feature = "scene-inspector")]
    fn edit(&mut self, id: &str, edit: crate::InspectorBodyEdit) -> Result<()>;
    #[cfg(feature = "physics-3d")]
    fn foot_ground(&self, _origin: [f32; 3], _distance: f32) -> Option<f32> {
        None
    }
}

const CHECKPOINT_VERSION: u16 = 1;
const MAX_TICKS: u64 = 21_600;
const MAX_REPLAY_WORK: u64 = 1_000_000;
const MAX_JOURNAL_BYTES: usize = 64 * 1024;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Batch<C = Commands> {
    tick: u64,
    commands: C,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Checkpoint {
    version: u16,
    layout: String,
    tick: u64,
    journal: Vec<Batch>,
}

struct History {
    layout: String,
    bytes: usize,
    journal: Vec<Batch>,
}

pub(crate) struct SceneWorld {
    simulation: Box<dyn Simulation>,
    history: Option<History>,
    tick_limit: u64,
}

impl SceneWorld {
    #[cfg(feature = "physics-3d")]
    pub(crate) fn foot_ground(&self, origin: [f32; 3], distance: f32) -> Option<f32> {
        self.simulation.foot_ground(origin, distance)
    }
    pub(crate) fn tick(&self) -> u64 {
        self.simulation.tick()
    }

    #[cfg(feature = "scene-inspector")]
    pub(crate) fn inspect(&self, id: &str) -> Result<Value> {
        self.simulation.inspect(id)
    }

    #[cfg(feature = "scene-inspector")]
    pub(crate) fn edit(&mut self, id: &str, edit: crate::InspectorBodyEdit) -> Result<()> {
        self.simulation.edit(id, edit)
    }

    pub(crate) fn snapshot(&self, include_events: bool) -> Value {
        self.simulation.snapshot(include_events)
    }

    pub(crate) fn advance(
        &mut self,
        mut commands: Commands,
        tick_world: bool,
        save: Option<&mut Value>,
    ) -> Result<()> {
        let tick = self.tick() + u64::from(tick_world);
        if self.history.is_some() {
            for command in commands.values_mut() {
                // Persist the coordinates at the precision the solver consumes.
                for value in &mut command.vector {
                    *value = f64::from(*value as f32);
                }
            }
        }
        let pending = (tick_world && !commands.is_empty()).then_some(Batch {
            tick,
            commands: &commands,
        });
        let bytes = match (pending.as_ref(), self.history.as_ref()) {
            (Some(batch), Some(_)) => serde_json::to_vec(batch)?.len() + 1,
            _ => 0,
        };
        let can_record = self.history.as_ref().is_some_and(|history| {
            tick <= self.tick_limit && history.bytes + bytes <= MAX_JOURNAL_BYTES
        });

        // Validate the completed payload before changing the solver. Size does
        // not depend on physics output because only inputs are stored.
        if let Some(payload) = save {
            ensure!(can_record, "physics checkpoint exceeds the replay budget");
            ensure!(
                payload.get("physics").is_none(),
                "checkpoint.physics is reserved for the physics journal"
            );
            let history = self.history.as_ref().expect("recordable history exists");
            let mut journal = serde_json::to_value(&history.journal)?;
            if let Some(batch) = &pending {
                journal
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::to_value(batch)?);
            }
            payload["physics"] = json!({
                "version": CHECKPOINT_VERSION, "layout": history.layout, "tick": tick,
                "journal": journal,
            });
            crate::session::validate_checkpoint_size(payload)?;
        }

        if tick_world {
            self.simulation.step(&commands)?;
            if can_record {
                if pending.is_some() {
                    let history = self.history.as_mut().expect("recordable history exists");
                    history.bytes += bytes;
                    history.journal.push(Batch { tick, commands });
                }
            } else {
                // An over-budget journal cannot be resumed. Keep play available.
                self.history = None;
            }
        }
        Ok(())
    }
}

struct World<W, H, P> {
    inner: W,
    handles: BTreeMap<String, (H, Mode)>,
    names: HashMap<H, String>,
    movements: BTreeMap<String, Value>,
    #[cfg(feature = "scene-inspector")]
    edits: crate::physics_inspector::Edits<P>,
    #[cfg(not(feature = "scene-inspector"))]
    pose: std::marker::PhantomData<P>,
}

#[derive(Clone, Copy)]
enum Mode {
    Fixed,
    Dynamic,
    Position,
    Velocity,
    PositionSensor,
}

impl PhysicsScene {
    #[cfg(feature = "physics-3d")]
    fn mesh_counts(bodies: &BTreeMap<String, Body<crate::PhysicsBodyDesc3D>>) -> (usize, usize) {
        bodies.values().fold((0, 0), |(v, t), body| {
            if let crate::PhysicsShape3D::Trimesh {
                vertices,
                triangles,
            } = &body.desc.shape
            {
                (v + vertices.len(), t + triangles.len())
            } else {
                (v, t)
            }
        })
    }

    /// Body IDs in the order the inspector lists them.
    #[cfg(feature = "scene-inspector")]
    pub(crate) fn body_ids(&self) -> Vec<&String> {
        match self {
            #[cfg(feature = "physics-2d")]
            Self::Two { bodies, .. } => bodies.keys().collect(),
            #[cfg(feature = "physics-3d")]
            Self::Three { bodies, .. } => bodies.keys().collect(),
        }
    }

    /// Authored body data. A triangle mesh reports its size instead of its
    /// geometry, because the inspector reads the body several times a second.
    #[cfg(feature = "scene-inspector")]
    pub(crate) fn authored_body(&self, id: &str) -> Result<Value> {
        let missing = || format!("unknown physics body {id}");
        Ok(match self {
            #[cfg(feature = "physics-2d")]
            Self::Two { bodies, .. } => {
                serde_json::to_value(bodies.get(id).with_context(missing)?)?
            }
            #[cfg(feature = "physics-3d")]
            Self::Three { bodies, .. } => {
                let body = bodies.get(id).with_context(missing)?;
                let crate::PhysicsShape3D::Trimesh {
                    vertices,
                    triangles,
                } = &body.desc.shape
                else {
                    return Ok(serde_json::to_value(body)?);
                };
                let desc = &body.desc;
                json!({"sensor":body.sensor, "desc":{
                    "body_type":desc.body_type, "position":desc.position,
                    "rotation":desc.rotation, "density":desc.density,
                    "friction":desc.friction, "restitution":desc.restitution,
                    "shape":{"kind":"trimesh", "vertices":vertices.len(),
                        "triangles":triangles.len()},
                }})
            }
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        macro_rules! validate {
            ($gravity:expr, $bodies:expr, |$body:ident| $check:expr) => {{
                ensure!($gravity.iter().all(|v| v.is_finite()), "invalid gravity");
                ensure!(
                    $bodies.len() <= 2048,
                    "physics exceeds the script map limit"
                );
                for (id, $body) in $bodies {
                    ensure!(valid_id(id), "invalid body ID {id:?}");
                    $check.with_context(|| format!("body {id}"))?;
                }
            }};
        }
        match self {
            #[cfg(feature = "physics-2d")]
            Self::Two { gravity, bodies } => {
                validate!(gravity, bodies, |body| body.desc.validate())
            }
            #[cfg(feature = "physics-3d")]
            Self::Three { gravity, bodies } => {
                let (vertices, triangles) = Self::mesh_counts(bodies);
                ensure!(
                    vertices <= crate::physics3d::MAX_MESH_VERTICES
                        && triangles <= crate::physics3d::MAX_MESH_TRIANGLES,
                    "scene exceeds the triangle mesh geometry budget"
                );
                validate!(gravity, bodies, |body| body.desc.validate(body.sensor));
            }
        }
        Ok(())
    }

    fn instantiate(&self) -> Result<Box<dyn Simulation>> {
        match self {
            #[cfg(feature = "physics-2d")]
            Self::Two { gravity, bodies } => build_2d(*gravity, bodies),
            #[cfg(feature = "physics-3d")]
            Self::Three { gravity, bodies } => build_3d(*gravity, bodies),
        }
    }

    pub(crate) fn build(&self, scene_id: &str, track_history: bool) -> Result<SceneWorld> {
        let (count, triangles) = match self {
            #[cfg(feature = "physics-2d")]
            Self::Two { bodies, .. } => (bodies.len() as u64, 0_u64),
            #[cfg(feature = "physics-3d")]
            Self::Three { bodies, .. } => (bodies.len() as u64, Self::mesh_counts(bodies).1 as u64),
        };
        // Also charge for indexed geometry when admitting a synchronous restore.
        let replay_cost = count.max(1).pow(2) + triangles.div_ceil(32);
        let tick_limit = MAX_TICKS.min(MAX_REPLAY_WORK / replay_cost);
        let history = if track_history {
            let layout = serde_json::to_vec(&(scene_id, self))?;
            Some(History {
                layout: blake3::hash(&layout).to_hex().to_string(),
                bytes: 2,
                journal: Vec::new(),
            })
        } else {
            None
        };
        Ok(SceneWorld {
            simulation: self.instantiate()?,
            history,
            tick_limit,
        })
    }

    pub(crate) fn restore(&self, scene_id: &str, saved: Checkpoint) -> Result<SceneWorld> {
        ensure!(
            saved.version == CHECKPOINT_VERSION,
            "unsupported physics checkpoint version"
        );
        let mut world = self.build(scene_id, true)?;
        let history = world.history.as_mut().expect("fresh replay history");
        ensure!(
            saved.layout == history.layout,
            "physics checkpoint layout does not match this scene"
        );
        ensure!(
            saved.tick <= world.tick_limit,
            "physics checkpoint exceeds the replay budget"
        );
        let mut previous = 0;
        for batch in &saved.journal {
            ensure!(
                batch.tick > previous && batch.tick <= saved.tick && !batch.commands.is_empty(),
                "invalid physics checkpoint journal order"
            );
            previous = batch.tick;
            history.bytes += serde_json::to_vec(batch)?.len() + 1;
            ensure!(
                history.bytes <= MAX_JOURNAL_BYTES,
                "physics checkpoint journal is too large"
            );
        }
        let mut batches = saved.journal.iter().peekable();
        let empty = Commands::new();
        for tick in 1..=saved.tick {
            let commands = if batches.peek().is_some_and(|batch| batch.tick == tick) {
                &batches.next().expect("matched batch").commands
            } else {
                &empty
            };
            world
                .simulation
                .step(commands)
                .with_context(|| format!("invalid physics checkpoint tick {tick}"))?;
        }
        history.journal = saved.journal;
        Ok(world)
    }
}

macro_rules! backend {
    ($build:ident, $n:literal, $world:ident, $handle:ident, $desc:ident, $kind:ident, $pose:ident $(, $foot_ground:ident)?) => {
        fn $build(gravity: [f32; $n], bodies: &BTreeMap<String, Body<crate::$desc>>) -> Result<Box<dyn Simulation>> {
            use crate::$kind as Kind;
            let mut world = World {
                inner: crate::$world::new(gravity)?,
                handles: BTreeMap::new(),
                names: HashMap::new(),
                movements: BTreeMap::new(),
                #[cfg(feature = "scene-inspector")]
                edits: Default::default(),
                #[cfg(not(feature = "scene-inspector"))]
                pose: std::marker::PhantomData,
            };
            for (id, body) in bodies {
                let mode = match body.desc.body_type {
                    Kind::Fixed => Mode::Fixed,
                    Kind::Dynamic => Mode::Dynamic,
                    Kind::KinematicVelocity => Mode::Velocity,
                    Kind::KinematicPosition if body.sensor => Mode::PositionSensor,
                    Kind::KinematicPosition => Mode::Position,
                };
                let handle = world.inner.insert_body(&body.desc, body.sensor)
                    .with_context(|| format!("body {id}"))?;
                world.handles.insert(id.clone(), (handle, mode));
                world.names.insert(handle, id.clone());
                #[cfg(feature = "scene-inspector")]
                world.edits.authored.insert(id.clone(), world.inner.pose(handle).expect("new body"));
            }
            world.inner.initialize_queries();
            Ok(Box::new(world))
        }

        impl Simulation for World<crate::$world, crate::$handle, crate::$pose> {
            $(
                fn foot_ground(&self, origin: [f32; 3], distance: f32) -> Option<f32> {
                    self.inner.$foot_ground(origin, distance)
                }
            )?
            fn tick(&self) -> u64 {
                self.inner.tick()
            }

            fn snapshot(&self, include_events: bool) -> Value {
                let mut bodies = serde_json::Map::new();
                for (id, &(handle, _)) in &self.handles {
                    let pose = self.inner.pose(handle).expect("scene owns all bodies");
                    bodies.insert(id.clone(), json!({
                        "position":pose.position, "rotation":pose.rotation,
                        "velocity":self.inner.linear_velocity(handle),
                    }));
                }
                let events: Vec<_> = self.inner.events().iter().filter(|_| include_events).map(|event| {
                    let [a, b] = event.bodies;
                    json!({"tick": event.tick, "kind": event.kind, "bodies":[self.names[&a],self.names[&b]]})
                }).collect();
                json!({"tick":self.inner.tick(), "bodies":bodies, "events":events, "movements":self.movements})
            }

            fn step(&mut self, commands: &Commands) -> Result<()> {
                for (id, command) in commands {
                    let &(_, mode) = self.handles.get(id).with_context(|| format!("unknown physics body {id}"))?;
                    ensure!(command.vector.len() == $n && command.vector.iter().all(|v| (*v as f32).is_finite()),
                        "body {id} needs {} finite coordinates", $n);
                    ensure!(matches!((command.op, mode),
                        (Operation::Velocity, Mode::Dynamic | Mode::Velocity)
                        | (Operation::Impulse, Mode::Dynamic)
                        | (Operation::Move, Mode::Position)
                    ), "unsupported physics command for {id}");
                }
                self.movements.clear();
                for (id, command) in commands {
                    let (handle, _) = self.handles[id];
                    let v = std::array::from_fn(|axis| command.vector[axis] as f32);
                    match command.op {
                        Operation::Velocity => { self.inner.set_linear_velocity(handle, v); }
                        Operation::Impulse => { self.inner.apply_impulse(handle, v); }
                        Operation::Move => {
                            let result = self.inner.move_character(handle, v).expect("validated character");
                            self.movements.insert(id.clone(), json!({
                                "translation":result.translation, "grounded":result.grounded,
                                "sliding_down_slope":result.sliding_down_slope
                            }));
                        }
                    }
                }
                self.inner.step();
                Ok(())
            }

            #[cfg(feature = "scene-inspector")]
            fn inspect(&self, id: &str) -> Result<Value> {
                let &(handle, _) = self.handles.get(id).with_context(|| format!("unknown physics body {id}"))?;
                let (mut live, touching) = self.inner.inspect(handle).expect("scene owns all bodies");
                let pose = self.inner.pose(handle).expect("scene owns all bodies");
                live["rotation"] = json!(pose.rotation);
                let touching: std::collections::BTreeSet<_> = touching.iter().map(|body| &self.names[body]).collect();
                live["touching"] = json!(touching);
                Ok(json!({"worldPosition":pose.position, "active":self.inner.enabled(handle),
                    "edited":self.edits.edited.contains(id), "live":live}))
            }

            #[cfg(feature = "scene-inspector")]
            fn edit(&mut self, id: &str, edit: crate::InspectorBodyEdit) -> Result<()> {
                use crate::InspectorBodyEdit as Edit;
                let &(handle, _) = self.handles.get(id).with_context(|| format!("unknown physics body {id}"))?;
                match edit {
                    Edit::Move { position } => {
                        let limit = crate::physics_inspector::MAX_COORDINATE;
                        let position: [f32; $n] = position.try_into().ok()
                            .filter(|position: &[f32; $n]| position.iter().all(|axis| axis.abs() <= limit))
                            .with_context(|| format!("body {id} needs {} coordinates within {limit}", $n))?;
                        let pose = self.inner.pose(handle).expect("scene owns all bodies");
                        self.inner.place(handle, crate::$pose { position, ..pose });
                    }
                    Edit::SetActive { active } => self.inner.set_enabled(handle, active),
                    Edit::Reset => {
                        self.inner.set_enabled(handle, true);
                        self.inner.place(handle, self.edits.authored[id]);
                        self.edits.edited.remove(id);
                        return Ok(());
                    }
                }
                self.edits.edited.insert(id.to_owned());
                Ok(())
            }
        }
    };
}

#[cfg(feature = "physics-2d")]
backend!(
    build_2d,
    2,
    PhysicsWorld2D,
    PhysicsBodyHandle2D,
    PhysicsBodyDesc2D,
    PhysicsBodyType2D,
    PhysicsPose2D
);
#[cfg(feature = "physics-3d")]
backend!(
    build_3d,
    3,
    PhysicsWorld3D,
    PhysicsBodyHandle3D,
    PhysicsBodyDesc3D,
    PhysicsBodyType3D,
    PhysicsPose3D,
    foot_ground
);

#[cfg(all(test, feature = "physics-2d"))]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_bounds_fail_before_advancing_and_allow_play_to_continue() -> Result<()> {
        let scene = PhysicsScene::Two {
            gravity: [0., -9.81],
            bodies: BTreeMap::new(),
        };
        let mut world = scene.build("room", true)?;
        world.tick_limit = 1;

        let mut oversized = json!({"text":"a".repeat(262135)});
        let before = world.snapshot(true);
        assert!(
            world
                .advance(Commands::new(), true, Some(&mut oversized))
                .is_err()
        );
        assert_eq!(before, world.snapshot(true));

        let mut saved = json!({"version": 1});
        world.advance(Commands::new(), true, Some(&mut saved))?;
        assert_eq!(saved["physics"]["tick"], 1);
        assert_eq!(world.tick(), 1);
        assert!(
            world
                .advance(Commands::new(), true, Some(&mut json!({})))
                .is_err()
        );
        assert_eq!(world.tick(), 1);

        world.advance(Commands::new(), false, Some(&mut json!({})))?;
        assert_eq!(world.tick(), 1);
        world.advance(Commands::new(), true, None)?;
        assert_eq!(world.tick(), 2);
        assert!(world.history.is_none());
        Ok(())
    }
}
