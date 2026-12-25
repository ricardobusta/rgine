//! Native modules of a game: their declaration, and their part of a tick.
use crate::{CookTarget, Defect, Manifest, Project, Snapshot, controls::Controls, script::Changes};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Requests and observations that a module can ask for in `capabilities`.
pub const MODULE_CAPABILITIES: [&str; 4] = ["checkpoint", "poses", "presentation", "scene-state"];
const INTERFACE: &str = "v1";
const MAX_MODULES: usize = 32;
/// Part of a checkpoint that belongs to the engine in games with modules.
const SAVED: &str = "modules";
const REBUILD: &str = "Run `rgine modules build`, then start the command again";

/// A Rust crate of the game that takes part in the ticks of some scenes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NativeModule {
    /// The stable ID that the crate exports. Saves refer to it.
    pub id: String,
    /// Folder of the crate, relative to the project. Packages leave it out.
    #[serde(rename = "crate", default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Interface version. This engine provides `v1`.
    pub interface: String,
    /// Schema version of the module's saved state, starting at 1.
    pub state_version: u32,
    /// Scenes that run the module.
    pub scenes: BTreeSet<String>,
    /// What the module may read and request beyond its own state.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub capabilities: BTreeSet<String>,
}

impl Manifest {
    pub(crate) fn validate_modules(&self) -> Result<()> {
        ensure!(
            self.modules.len() <= MAX_MODULES,
            "game.toml: more than {MAX_MODULES} modules"
        );
        let mut ids = BTreeSet::new();
        for module in &self.modules {
            let id = &module.id;
            ensure!(crate::project::valid_id(id), "invalid module ID {id:?}");
            ensure!(ids.insert(id), "duplicate module {id}");
            ensure!(
                module.interface == INTERFACE,
                "module {id} uses interface {}, this engine provides {INTERFACE}",
                module.interface
            );
            ensure!(
                module.state_version > 0,
                "module {id}: state_version starts at 1"
            );
            ensure!(!module.scenes.is_empty(), "module {id} names no scene");
            for scene in &module.scenes {
                ensure!(
                    self.scenes.contains_key(scene),
                    "module {id} names the unknown scene {scene}"
                );
            }
        }
        Ok(())
    }

    /// The modules of a scene. They run in the order of `game.toml`, unless the
    /// scene sets its own.
    pub(crate) fn scene_modules(&self, scene: &str, order: &[String]) -> Result<Vec<usize>> {
        let mut used: Vec<_> = (0..self.modules.len())
            .filter(|&index| self.modules[index].scenes.contains(scene))
            .collect();
        if !order.is_empty() {
            let place = |index: &usize| order.iter().position(|id| *id == self.modules[*index].id);
            ensure!(
                order.len() == used.len() && used.iter().all(|index| place(index).is_some()),
                "{scene}: module_order must name each module of the scene once"
            );
            used.sort_by_key(place);
        }
        Ok(used)
    }
}

impl Project {
    /// Every module runs on every target of the game. A target that lacks a
    /// capability fails the build.
    pub fn check_modules(&self, target: CookTarget) -> Result<()> {
        // All targets provide the same capabilities in version 1.
        for module in &self.manifest.modules {
            for capability in &module.capabilities {
                if !MODULE_CAPABILITIES.contains(&capability.as_str()) {
                    let target = json!(target);
                    return Err(failure(format!(
                        "module {} needs the capability {capability}, which the target {} does not provide. Available: {}",
                        module.id,
                        target.as_str().unwrap_or_default(),
                        MODULE_CAPABILITIES.join(", ")
                    )));
                }
            }
        }
        Ok(())
    }

    /// The module set for reports and replays.
    pub fn module_set(&self) -> Vec<Value> {
        let modules = self.manifest.modules.iter();
        modules
            .map(|module| {
                let mut entry = json!({"id":module.id, "interface":module.interface,
                    "stateVersion":module.state_version});
                if let Some(source) = self.module_sources.get(&module.id) {
                    entry["source"] = json!(source);
                }
                entry
            })
            .collect()
    }
}

fn failure(message: String) -> anyhow::Error {
    Defect::new(Defect::MODULE, message).into()
}

/// The save as the scene script wrote it.
pub(crate) fn script_part(manifest: &Manifest, saved: &Value) -> Value {
    let mut saved = saved.clone();
    if !manifest.modules.is_empty()
        && let Some(fields) = saved.as_object_mut()
    {
        fields.remove(SAVED);
    }
    saved
}

/// The results of all modules in one tick. The session commits them together
/// with the results of the script, or drops them.
#[derive(Default)]
pub(crate) struct ModuleTick {
    pub states: BTreeMap<String, Value>,
    pub digest: Option<String>,
    checkpoint: bool,
    poses: BTreeMap<String, [f64; 4]>,
    camera: Option<[f64; 5]>,
    sound: Option<String>,
}

impl ModuleTick {
    /// Join the requests with those of the script. Two participants cannot
    /// decide the same thing, so the order of the participants never matters.
    pub fn merge(
        &mut self,
        project: &Project,
        frame: &Snapshot,
        changes: &mut Changes,
        has_view: bool,
    ) -> Result<()> {
        // A scene that ends in this tick has no more presentation.
        if changes.scene.is_none() {
            let conflict = |what: &str| {
                failure(format!(
                    "the script and a module both set {what} in one tick"
                ))
            };
            for (id, pose) in std::mem::take(&mut self.poses) {
                if changes.poses.insert(id.clone(), pose).is_some() {
                    return Err(conflict(&format!("the pose of {id}")));
                }
            }
            if self.camera.is_some() || self.sound.is_some() {
                if has_view {
                    return Err(failure(
                        "a module set the camera or a sound. In a scene with a view function, only view can do that, because it differs between players".into(),
                    ));
                }
                if self.camera.is_some() && changes.camera.is_some() {
                    return Err(conflict("the camera"));
                }
                if self.sound.is_some() && changes.sound.is_some() {
                    return Err(conflict("a sound"));
                }
                changes.camera = changes.camera.or(self.camera);
                changes.sound = changes.sound.take().or(self.sound.take());
            }
        }
        if project.manifest.modules.is_empty() || !(self.checkpoint || changes.checkpoint.is_some())
        {
            return Ok(());
        }
        let script = changes.checkpoint.take();
        let mut payload = script
            .or_else(|| frame.script_save.clone())
            .unwrap_or_else(|| json!({}));
        let fields = payload
            .as_object_mut()
            .context("checkpoint must be an object")?;
        ensure!(
            !fields.contains_key(SAVED),
            "the checkpoint field {SAVED} belongs to the engine in a game with native modules"
        );
        let versions: BTreeMap<_, _> = project
            .manifest
            .modules
            .iter()
            .map(|module| (&module.id, module.state_version))
            .collect();
        let saved = self.states.iter().map(|(id, state)| {
            let record = json!({"interface":INTERFACE, "version":versions[id], "state":state});
            (id.clone(), record)
        });
        fields.insert(SAVED.into(), Value::Object(saved.collect()));
        changes.checkpoint = Some(payload);
        Ok(())
    }
}

/// Cost of the last call of a module.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModuleCost {
    pub time: std::time::Duration,
    pub state_bytes: usize,
    pub commands: usize,
}

#[cfg(feature = "game-modules")]
pub(crate) use linked::Modules;
#[cfg(feature = "game-modules")]
pub use linked::{LinkedModule, linked_modules};
#[cfg(not(feature = "game-modules"))]
pub(crate) use unlinked::Modules;

/// A program without game code. It opens only games that have no modules.
#[cfg(not(feature = "game-modules"))]
mod unlinked {
    use super::*;

    pub(crate) struct Modules;

    impl Modules {
        pub fn open(project: &Project) -> Result<Self> {
            project.check_modules(CookTarget::current())?;
            match project.manifest.modules.first() {
                None => Ok(Self),
                Some(module) => Err(failure(format!(
                    "this program does not contain the module {}. {REBUILD}",
                    module.id
                ))),
            }
        }

        pub fn check(&self) -> Result<()> {
            Ok(())
        }

        pub fn restore(&self, _: &Manifest, _: &Value, _: &mut Snapshot) -> Result<()> {
            Ok(())
        }

        pub fn run(&self, _: &Project, _: &Snapshot, _: &str, _: &Controls) -> Result<ModuleTick> {
            Ok(ModuleTick::default())
        }

        pub fn costs(&self) -> BTreeMap<String, ModuleCost> {
            BTreeMap::new()
        }
    }
}

#[cfg(feature = "game-modules")]
mod linked {
    use super::*;
    use crate::controls::ControlView;
    use rgine_module_api::{
        CommandV1, ControlsV1, GameModuleV1, ModuleErrorV1, ModuleV1, PhaseV1, PoseV1, RandomV1,
        StateV1, TickInputV1,
    };
    use std::{
        cell::{Cell, RefCell},
        panic::{AssertUnwindSafe, catch_unwind},
    };

    /// A module crate that was compiled into this program.
    pub struct LinkedModule {
        pub module: &'static ModuleV1,
        /// Hash of the crate's files at that time.
        pub source: &'static str,
    }

    // The final program defines this function, so a player without its modules
    // does not link, and no start-up order can miss them.
    unsafe extern "Rust" {
        safe fn rgine_game_modules() -> &'static [LinkedModule];
    }

    pub fn linked_modules() -> &'static [LinkedModule] {
        rgine_game_modules()
    }

    /// The modules of one session, in the order of `game.toml`.
    pub(crate) struct Modules {
        instances: Vec<Box<dyn GameModuleV1>>,
        panicked: Cell<bool>,
        costs: RefCell<BTreeMap<String, ModuleCost>>,
    }

    impl Modules {
        pub fn open(project: &Project) -> Result<Self> {
            project.check_modules(CookTarget::current())?;
            let instances = project.manifest.modules.iter().map(|declared| {
                let id = &declared.id;
                let linked = linked_modules()
                    .iter()
                    .find(|linked| linked.module.id == id)
                    .ok_or_else(|| {
                        failure(format!(
                            "this program does not contain the module {id}. {REBUILD}"
                        ))
                    })?;
                if let Some(source) = project.module_sources.get(id)
                    && source != linked.source
                {
                    return Err(failure(format!(
                        "the source of module {id} changed after this program was built. {REBUILD}"
                    )));
                }
                if declared.state_version != linked.module.state_version {
                    return Err(failure(format!(
                        "game.toml declares state version {} for module {id}, but its code has version {}",
                        declared.state_version, linked.module.state_version
                    )));
                }
                Ok((linked.module.create)())
            });
            Ok(Self {
                instances: instances.collect::<Result<_>>()?,
                panicked: Cell::new(false),
                costs: RefCell::default(),
            })
        }

        /// A panic can leave the module's data half written.
        pub fn check(&self) -> Result<()> {
            if self.panicked.get() {
                let message = "the session ended when a module panicked. Restart the game";
                return Err(Defect::new(Defect::PANIC, message).into());
            }
            Ok(())
        }

        fn guard<T>(
            &self,
            id: &str,
            phase: &str,
            call: impl FnOnce() -> std::result::Result<T, ModuleErrorV1>,
        ) -> Result<T> {
            // WebAssembly cannot unwind here. Its panic stops the whole player.
            let error = match catch_unwind(AssertUnwindSafe(call)) {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(error)) => failure(format!("module {id} failed in {phase}: {error}")),
                Err(payload) => {
                    self.panicked.set(true);
                    let name = format!("module {id} panicked in {phase}");
                    let message = crate::failure::name_panic(&name).unwrap_or_else(|| {
                        let text = payload.downcast_ref::<&str>().copied();
                        let text = text.or(payload.downcast_ref::<String>().map(String::as_str));
                        format!("{name}: {}", text.unwrap_or("no message"))
                    });
                    Defect::new(Defect::PANIC, message).into()
                }
            };
            Err(error)
        }

        /// Replace the states with those of a save, before the tick that reads it.
        pub fn restore(
            &self,
            manifest: &Manifest,
            saved: &Value,
            frame: &mut Snapshot,
        ) -> Result<()> {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Record {
                interface: String,
                version: u32,
                state: Value,
            }
            if manifest.modules.is_empty() {
                return Ok(());
            }
            frame.script_save = Some(script_part(manifest, saved));
            let records: BTreeMap<String, Record> = saved
                .get(SAVED)
                .map(BTreeMap::deserialize)
                .transpose()
                .map_err(|error| failure(format!("invalid modules in the save: {error}")))?
                .unwrap_or_default();
            // A module without a record is new in this version of the game.
            let mut states = BTreeMap::new();
            for (id, record) in records {
                let index = manifest.modules.iter().position(|module| module.id == id);
                let index = index.ok_or_else(|| {
                    failure(format!(
                        "the save needs the module {id}, which this game does not have"
                    ))
                })?;
                let current = manifest.modules[index].state_version;
                if record.interface != INTERFACE || record.version > current {
                    return Err(failure(format!(
                        "the save has state version {} ({}) of module {id}, and this game reads up to version {current} ({INTERFACE})",
                        record.version, record.interface
                    )));
                }
                let mut state = StateV1::new(record.state);
                state = self.guard(&id, "migrate", || {
                    state.normalize()?;
                    if record.version < current {
                        state = self.instances[index].migrate(record.version, state)?;
                        state.normalize()?;
                    }
                    Ok(state)
                })?;
                states.insert(id, state.into_value());
            }
            frame.modules = states;
            Ok(())
        }

        pub fn run(
            &self,
            project: &Project,
            frame: &Snapshot,
            phase: &str,
            controls: &Controls,
        ) -> Result<ModuleTick> {
            self.costs.borrow_mut().clear();
            let scene = &project.scenes[&frame.scene];
            let mut tick = ModuleTick {
                states: frame.modules.clone(),
                digest: frame.module_digest.clone(),
                ..Default::default()
            };
            if scene.modules.is_empty() || frame.suspended {
                return Ok(tick);
            }
            let kind = match phase {
                "enter" => PhaseV1::Enter,
                "reload" => PhaseV1::Reload,
                _ => PhaseV1::Step,
            };
            let input = TickInputV1 {
                tick: frame.tick,
                phase: kind,
                scene: frame.scene.clone(),
                controls: view(&controls.all),
                players: controls.players.iter().map(|p| view(&p.view)).collect(),
                entities: scene.entity_ids.clone(),
                scene_state: None,
                poses: None,
                random: RandomV1::new(0),
            };
            let mut digest = blake3::Hasher::new();
            digest.update(tick.digest.as_deref().unwrap_or_default().as_bytes());
            for &index in &scene.modules {
                let declared = &project.manifest.modules[index];
                let id = &declared.id;
                let allowed = |capability: &str| declared.capabilities.contains(capability);
                let mut input = input.clone();
                input.random = RandomV1::new(seed(frame, id, kind));
                if allowed("scene-state") {
                    input.scene_state = Some(Value::clone(&frame.state));
                }
                if allowed("poses") {
                    input.poses = Some(poses(scene, frame));
                }
                let state = frame.modules.get(id).cloned();
                let state = state.map(StateV1::new).unwrap_or_default();
                #[cfg(not(target_arch = "wasm32"))]
                let started = std::time::Instant::now();
                let (state, commands, state_bytes) = self.guard(id, phase, || {
                    let output = self.instances[index].update(input, state)?;
                    let (mut state, commands) = output.into_parts();
                    let bytes = state.normalize()?;
                    Ok((state.into_value(), commands, bytes))
                })?;
                self.costs.borrow_mut().insert(
                    id.clone(),
                    ModuleCost {
                        #[cfg(not(target_arch = "wasm32"))]
                        time: started.elapsed(),
                        #[cfg(target_arch = "wasm32")]
                        time: Default::default(),
                        state_bytes,
                        commands: commands.len(),
                    },
                );
                let mut record = Vec::with_capacity(commands.len());
                for command in commands {
                    record.push(
                        tick.request(&allowed, command)
                            .map_err(|message| failure(format!("module {id}: {message}")))?,
                    );
                }
                let entry = json!([frame.tick, phase, id, state, record]);
                digest.update(&serde_json::to_vec(&entry)?);
                tick.states.insert(id.clone(), state);
            }
            tick.digest = Some(digest.finalize().to_hex().to_string());
            Ok(tick)
        }

        pub fn costs(&self) -> BTreeMap<String, ModuleCost> {
            self.costs.borrow().clone()
        }
    }

    impl ModuleTick {
        /// Take one request, or say why it is invalid. The session checks the
        /// values together with those of the script. Returns the replay record.
        fn request(
            &mut self,
            allowed: &dyn Fn(&str) -> bool,
            command: CommandV1,
        ) -> std::result::Result<Value, String> {
            let capability = match command {
                CommandV1::Checkpoint => "checkpoint",
                _ => "presentation",
            };
            if !allowed(capability) {
                return Err(format!(
                    "the request needs the capability {capability} in game.toml"
                ));
            }
            let (record, repeated) = match command {
                CommandV1::Checkpoint => {
                    self.checkpoint = true;
                    (json!(["checkpoint"]), false)
                }
                CommandV1::Pose { entity, pose } => {
                    let [x, y, z] = pose.position;
                    let record = json!(["pose", entity, x, y, z, pose.yaw]);
                    let before = self.poses.insert(entity, [x, y, z, pose.yaw]);
                    (record, before.is_some())
                }
                CommandV1::Camera(camera) => (
                    json!(["camera", camera]),
                    self.camera.replace(camera).is_some(),
                ),
                CommandV1::Sound(id) => (json!(["sound", id]), self.sound.replace(id).is_some()),
                _ => return Err("unknown request".into()),
            };
            if repeated {
                return Err(format!("{record} repeats a request of this tick"));
            }
            Ok(record)
        }
    }

    fn view(controls: &ControlView) -> ControlsV1 {
        let axes = controls.axes.iter().map(|(name, value)| {
            let value = match *value {
                crate::AxisValue::Axis(value) => [value, 0.],
                crate::AxisValue::Stick(value) => value,
            };
            (name.clone(), value)
        });
        ControlsV1 {
            actions: controls.actions.clone(),
            held: controls.held.clone(),
            released: controls.released.clone(),
            movement: controls.movement,
            look: controls.look,
            axes: axes.collect(),
        }
    }

    fn seed(frame: &Snapshot, id: &str, phase: PhaseV1) -> u64 {
        let mut hash = blake3::Hasher::new();
        hash.update(&frame.seed.to_le_bytes())
            .update(&frame.tick.to_le_bytes())
            .update(&[phase as u8])
            .update(id.as_bytes());
        let bytes = hash.finalize();
        u64::from_le_bytes(bytes.as_bytes()[..8].try_into().expect("eight bytes"))
    }

    fn poses(scene: &crate::Scene, frame: &Snapshot) -> BTreeMap<String, PoseV1> {
        let movable = scene.entities.iter().filter(|entity| entity.movable);
        movable
            .map(|entity| {
                let pose = match frame.poses.get(&entity.id) {
                    Some(&[x, y, z, yaw]) => PoseV1 {
                        position: [x, y, z],
                        yaw,
                    },
                    None => PoseV1 {
                        position: entity.position.map(f64::from),
                        yaw: 0.,
                    },
                };
                (entity.id.clone(), pose)
            })
            .collect()
    }
}
