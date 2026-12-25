use crate::{
    ActionSource, AxisValue, Manifest, PlayerInput, PlayerStatus, Project, Residency, Scene,
    SpatialSound,
    controls::{Controls, Values, validate_sources},
    math::sin_cos,
    modules::Modules,
    script::{Changes, LOCAL_EVENT, LOCAL_INPUT, ScriptState, json_fits},
    spatial_audio::SpatialAudio,
};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const TICK_RATE: u32 = 60;
/// Pointer events that one tick accepts.
pub const MAX_POINTERS: usize = 256;

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    /// Buttons pressed during this tick. With one player, these fields hold
    /// that player's input. With more, they hold devices without a player.
    pub actions: Vec<String>,
    /// Buttons that are down. The engine derives presses and releases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<Value>,
    pub movement: [f32; 2],
    pub look: [f32; 2],
    /// Values of the axes declared in `input.controls`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub axes: BTreeMap<String, AxisValue>,
    /// Input by player number, starting at 1.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub players: BTreeMap<u8, PlayerInput>,
    /// The devices behind the presses of this tick.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ActionSource>,
    /// Pointer events in the order they happened.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pointers: Vec<Pointer>,
    /// The latest press came from a touch screen, on the HUD or the scene.
    pub touch: bool,
    pub viewport: Option<Viewport>,
    /// Device pixels for each unit of `viewport` and `pointers`. A pixel grid
    /// needs it to scale by whole device pixels. Defaults to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_ratio: Option<f64>,
    pub calendar: Option<i64>,
    /// Language of this screen, recorded when it changes. Only `view` reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// The player this screen belongs to, recorded when it changes. 0 is a
    /// screen that all players share. Only `view` reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_player: Option<u8>,
    pub lifecycle: Option<Lifecycle>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<crate::ServiceResult>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    Suspend,
    Resume,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pointer {
    pub id: u32,
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(PartialEq, Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub insets: [u32; 4],
}

impl Input {
    pub(crate) fn values(&self) -> Values<'_> {
        Values {
            actions: &self.actions,
            held: &self.held,
            movement: self.movement,
            look: self.look,
            axes: &self.axes,
        }
    }

    /// The input of the remaining ticks of a replay step. Held buttons, sticks,
    /// axes and the touch flag stay in place. Everything else happens once.
    pub fn held(&self) -> Self {
        Self {
            touch: self.touch,
            held: self.held.clone(),
            movement: self.movement,
            axes: self.axes.clone(),
            players: self
                .players
                .iter()
                .map(|(player, input)| (*player, input.held()))
                .collect(),
            ..Default::default()
        }
    }

    pub fn validate(&self, manifest: &Manifest) -> Result<()> {
        manifest.services.validate_callbacks(&self.services)?;
        if let Some(saved) = &self.saved {
            validate_checkpoint(manifest, saved)?;
        }
        self.values().validate(manifest)?;
        validate_sources(manifest, self)?;
        ensure!(
            self.pointers.len() <= MAX_POINTERS,
            "more than {MAX_POINTERS} pointer events in one tick"
        );
        ensure!(
            self.pixel_ratio
                .is_none_or(|ratio| self.viewport.is_some() && (0.1..=16.).contains(&ratio)),
            "pixel_ratio needs a viewport and a value from 0.1 to 16"
        );
        if let Some(tag) = &self.locale {
            ensure!(
                manifest
                    .localization
                    .as_ref()
                    .is_some_and(|localization| localization.locales.contains_key(tag)),
                "undeclared locale {tag}"
            );
        }
        let players = manifest.input.as_ref().map_or(1, |input| input.max_players);
        ensure!(
            self.local_player.is_none_or(|player| player <= players),
            "local player outside 0 to {players}"
        );
        if let Some(v) = self.viewport {
            let [top, right, bottom, left] = v.insets;
            ensure!(
                top.saturating_add(bottom) < v.height && left.saturating_add(right) < v.width,
                "invalid safe area"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub scene: String,
    pub tick: u64,
    pub seed: u32,
    pub calendar: i64,
    pub suspended: bool,
    pub blocked: bool,
    pub viewport: Viewport,
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub target: Option<String>,
    pub state: ScriptState,
    /// State of the scene's `view` function. It belongs to this screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_state: Option<ScriptState>,
    /// Committed state of each native module that has run.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub modules: BTreeMap<String, Value>,
    /// Hash over the results of all module calls so far. Two replays that have
    /// the same one had the same states and requests in every tick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_digest: Option<String>,
    /// The script's part of the last checkpoint, for a module that saves alone.
    #[serde(skip)]
    pub(crate) script_save: Option<Value>,
    /// The selected locale, or an empty string without localization.
    #[serde(skip)]
    pub locale: String,
    #[serde(skip)]
    pub local_player: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sprites: Vec<crate::Sprite>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sprite_camera: Option<[i32; 2]>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub poses: std::collections::BTreeMap<String, [f64; 4]>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<String, u32>,
    /// The distance LOD chosen for each streaming actor in the committed frame.
    #[serde(skip)]
    pub lod_levels: BTreeMap<usize, usize>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub crowds: BTreeMap<String, crate::CrowdControl>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    inactive_entities: BTreeSet<String>,
    #[cfg(feature = "scene-inspector")]
    #[serde(skip)]
    inspector: crate::inspector::Overrides,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<[f64; 5]>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub cameras: BTreeMap<String, [f64; 5]>,
    /// Entities outlined on this screen.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub highlight: Vec<String>,
    pub sound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound_playback: Option<crate::SoundPlayback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<SpatialAudio>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Value>,
}

#[derive(Default)]
struct SceneSimulation {
    animation: crate::animation::Animation,
    presentation: Option<crate::presentation_pool::ScenePresentation>,
    tilemap: Option<crate::TilemapState>,
    particles: Option<crate::particles::SceneParticles>,
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    world: Option<crate::physics_scene::SceneWorld>,
}

impl SceneSimulation {
    fn place_feet(&mut self, scene: &Scene, frame: &Snapshot) {
        self.animation
            .place_feet(scene, frame, |_origin, _distance| {
                #[cfg(feature = "physics-3d")]
                return self
                    .world
                    .as_ref()
                    .and_then(|world| world.foot_ground(_origin, _distance));
                #[cfg(not(feature = "physics-3d"))]
                None
            });
    }
}

/// The display that the main camera draws to.
#[derive(Clone, Copy)]
struct Surface {
    viewport: Viewport,
    pixel_ratio: f64,
}

impl Surface {
    /// The main camera's layout, and the layout pixels in a unit of `viewport`.
    fn layout(self, scene: &Scene) -> (crate::Presentation, f64) {
        let view = scene.main_view();
        if view.grid.is_none() {
            return (view.layout(self.viewport), 1.);
        }
        let physical = |n: u32| (f64::from(n) * self.pixel_ratio).round() as u32;
        let layout = view.layout(Viewport {
            width: physical(self.viewport.width).max(1),
            height: physical(self.viewport.height).max(1),
            insets: self.viewport.insets.map(physical),
        });
        (layout, self.pixel_ratio)
    }
}

pub struct Session {
    simulation: SceneSimulation,
    pub project: Project,
    pub frame: Snapshot,
    motion: crate::motion::Motion,
    pub assets: Residency,
    controls: Controls,
    surface: Surface,
    services: crate::services::Services,
    presentation_overflows: u64,
    particle_overflows: u64,
    #[cfg(not(target_arch = "wasm32"))]
    particle_timer: Option<Option<std::time::Duration>>,
    overflowed: Vec<crate::Pool>,
    log: ScriptLog,
    modules: Modules,
    /// The asset that a host is loading ahead, and its missing sources.
    preload: Option<(String, Vec<String>)>,
}

/// Script output waits here until its tick commits or fails. A tick that only
/// paused to load content runs again, so its first output is dropped.
#[derive(Default)]
struct ScriptLog {
    log: crate::Log,
    quiet: bool,
    off: bool,
    waiting: std::cell::RefCell<Vec<(String, u64, String, crate::script::Output)>>,
}

impl ScriptLog {
    fn collect(&self, frame: &Snapshot, path: &str, script: &crate::Script) {
        if self.off {
            return;
        }
        let output = script.take_output();
        if output.is_empty() {
            return;
        }
        let mut waiting = self.waiting.borrow_mut();
        waiting.extend(
            output
                .into_iter()
                .map(|line| (frame.scene.clone(), frame.tick, path.to_owned(), line)),
        );
    }

    fn settle(&mut self, result: &Result<()>, retry: bool) {
        let waiting = self.waiting.get_mut();
        if waiting.is_empty() {
            return;
        }
        let paused = retry
            || result.as_ref().is_err_and(|error| {
                error.is::<crate::AssetRequest>() || error.is::<crate::DecodeRequest>()
            });
        for (scene, tick, path, output) in waiting.drain(..) {
            if paused {
                continue;
            }
            let source = match output.line {
                Some(line) => format!("{path}:{line}"),
                None => path,
            };
            self.log
                .write(output.level, &scene, tick, &source, &output.text);
        }
    }
}

impl Session {
    pub fn start(project: Project, seed: u32) -> Result<Self> {
        let mut session = Self::initial(project, seed)?;
        match session.enter() {
            Ok(()) => Ok(session),
            Err(error) => Err(crate::LoggedError::attach(error, session.log())),
        }
    }

    pub fn player_status(&self, player: u8) -> Option<PlayerStatus> {
        let index = usize::from(player).checked_sub(1)?;
        self.controls.players.get(index).map(|player| player.status)
    }

    pub fn surface_viewport(&self) -> Viewport {
        self.surface.viewport
    }

    pub(crate) fn initial(project: Project, seed: u32) -> Result<Self> {
        let modules = Modules::open(&project)?;
        let scene = &project.scenes[&project.manifest.entry];
        let mut frame = Snapshot {
            scene: scene.id.clone(),
            tick: 0,
            seed,
            calendar: 0,
            suspended: false,
            blocked: false,
            viewport: Viewport {
                width: 1280,
                height: 720,
                insets: [0; 4],
            },
            position: scene.spawn,
            yaw: scene.yaw,
            pitch: 0.,
            target: None,
            state: json!({}).into(),
            view_state: None,
            modules: BTreeMap::new(),
            module_digest: None,
            script_save: None,
            locale: default_locale(&project.manifest),
            local_player: 0,
            sprites: Vec::new(),
            sprite_camera: None,
            poses: Default::default(),
            frames: BTreeMap::new(),
            lod_levels: BTreeMap::new(),
            crowds: BTreeMap::new(),
            inactive_entities: BTreeSet::new(),
            #[cfg(feature = "scene-inspector")]
            inspector: Default::default(),
            camera: None,
            cameras: BTreeMap::new(),
            highlight: Vec::new(),
            sound: None,
            sound_playback: None,
            audio: None,
            checkpoint: None,
        };
        let surface = Surface {
            viewport: frame.viewport,
            pixel_ratio: 1.,
        };
        frame.viewport = surface.layout(scene).0.viewport;
        Ok(Self {
            modules,
            simulation: SceneSimulation::default(),
            controls: Controls::new(&project.manifest),
            project,
            frame,
            motion: Default::default(),
            assets: Residency::default(),
            surface,
            services: crate::services::Services::default(),
            presentation_overflows: 0,
            particle_overflows: 0,
            #[cfg(not(target_arch = "wasm32"))]
            particle_timer: None,
            overflowed: Vec::new(),
            log: ScriptLog::default(),
            preload: None,
        })
    }

    // A deferred entry may be retried after each asset or decode batch.
    pub(crate) fn enter(&mut self) -> Result<()> {
        let result = self.try_enter();
        self.log.settle(&result, false);
        result
    }

    fn try_enter(&mut self) -> Result<()> {
        let mut frame = self.frame.clone();
        let mut assets = Residency::default();
        self.simulation = activate(
            &self.project,
            &mut frame,
            &mut assets,
            &self.controls.rest(),
            &self.modules,
            &self.log,
        )?;
        self.project.discard_transfers();
        self.frame = frame;
        self.motion.stop();
        self.assets = assets;
        Ok(())
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_hierarchy(&self) -> Value {
        let scene = &self.project.scenes[&self.frame.scene];
        json!({"scene":scene.id, "entities":scene.entities.iter().map(|entity| {
            json!({"id":entity.id, "parent":entity.parent})
        }).collect::<Vec<_>>(), "bodies":self.inspector_bodies()})
    }

    #[cfg(feature = "scene-inspector")]
    fn inspector_bodies(&self) -> Vec<&String> {
        #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
        if let Some(physics) = &self.project.scenes[&self.frame.scene].physics {
            return physics.body_ids();
        }
        Vec::new()
    }

    #[cfg(all(
        feature = "scene-inspector",
        any(feature = "physics-2d", feature = "physics-3d")
    ))]
    pub fn inspector_body(&self, scene: &str, id: &str) -> Result<Value> {
        ensure!(scene == self.frame.scene, "active scene changed");
        let world = self.simulation.world.as_ref();
        let mut body = world.context("scene has no physics")?.inspect(id)?;
        let physics = self.project.scenes[scene].physics.as_ref();
        body["body"] = physics.context("scene has no physics")?.authored_body(id)?;
        body["tick"] = json!(self.frame.tick);
        Ok(body)
    }

    /// Edit the live Rapier world. The edit lasts until a reset or a scene
    /// change. A physics checkpoint replays commands and does not contain it.
    #[cfg(all(
        feature = "scene-inspector",
        any(feature = "physics-2d", feature = "physics-3d")
    ))]
    pub fn inspector_edit_body(
        &mut self,
        scene: &str,
        id: &str,
        edit: crate::InspectorBodyEdit,
    ) -> Result<()> {
        ensure!(scene == self.frame.scene, "active scene changed");
        let world = self.simulation.world.as_mut();
        world.context("scene has no physics")?.edit(id, edit)
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_entity(&self, scene: &str, id: &str) -> Result<Value> {
        ensure!(scene == self.frame.scene, "active scene changed");
        let entity = self.project.scenes[scene]
            .entities
            .iter()
            .find(|entity| entity.id == id)
            .with_context(|| format!("unknown entity {id}"))?;
        let base = self.frame.poses.get(id).map_or(entity.position, |pose| {
            [pose[0] as f32, pose[1] as f32, pose[2] as f32]
        });
        Ok(
            json!({"entity":entity, "worldPosition":self.frame.inspector_position(entity, base),
            "active":self.frame.entity_active(id), "edited":self.frame.inspector.edited(id),
            "tick":self.frame.tick}),
        )
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_edit(
        &mut self,
        scene: &str,
        id: &str,
        edit: crate::InspectorEdit,
    ) -> Result<()> {
        ensure!(scene == self.frame.scene, "active scene changed");
        let scene = &self.project.scenes[scene];
        self.frame.inspector.apply(scene, id, edit)?;
        self.motion.stop();
        self.frame.target = pick(scene, &self.frame);
        self.simulation.place_feet(scene, &self.frame);
        Ok(())
    }

    pub fn reload(&mut self, candidate: Project) -> Result<()> {
        let result = self.try_reload(candidate);
        self.log.settle(&result, false);
        result
    }

    fn try_reload(&mut self, mut candidate: Project) -> Result<()> {
        ensure!(
            self.project.manifest.services == candidate.manifest.services,
            "service provider configuration changed, restart required"
        );
        ensure!(
            self.project.manifest.tier == candidate.manifest.tier,
            "rendering tier changed, restart required"
        );
        self.modules.check()?;
        ensure!(
            self.project.manifest.modules == candidate.manifest.modules
                && self.project.module_sources == candidate.module_sources,
            "native modules changed. Run `rgine modules build` and restart"
        );
        let scene = candidate
            .scenes
            .get(&self.frame.scene)
            .context("active scene removed, restart required")?;
        let mut frame = self.frame.clone();
        #[cfg(feature = "scene-inspector")]
        {
            frame.inspector = Default::default();
        }
        if !candidate
            .manifest
            .localization
            .as_ref()
            .is_some_and(|localization| localization.locales.contains_key(&frame.locale))
        {
            frame.locale = default_locale(&candidate.manifest);
        }
        frame.viewport = self.surface.layout(scene).0.viewport;
        frame
            .inactive_entities
            .retain(|id| scene.entities.iter().any(|entity| &entity.id == id));
        frame.target = pick(scene, &frame);
        #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
        ensure!(
            scene.physics == self.project.scenes[&self.frame.scene].physics,
            "physics configuration changed, restart required"
        );
        let mut controls = self.controls.clone();
        controls.resize(&candidate.manifest);
        let old_scene = &self.project.scenes[&frame.scene];
        let mut animation = self.simulation.animation.reloaded(old_scene, scene);
        let mut update = dispatch(
            &candidate,
            &frame,
            "reload",
            (&Input::default(), &controls.rest()),
            (&self.simulation, &animation),
            &[],
            (&self.modules, &self.log),
        )?;
        ensure!(update.scene.is_none(), "reload requires a scene restart");
        let replace_particles = scene.particles != old_scene.particles
            || scene.atlas != old_scene.atlas
            || scene.atlas_size != old_scene.atlas_size;
        let replacement_particles = if replace_particles {
            scene
                .particles
                .as_ref()
                .map(|config| crate::particles::SceneParticles::new(config, frame.tick))
                .transpose()?
        } else {
            None
        };
        let replace_tiles =
            scene.tilemap != old_scene.tilemap || scene.atlas_size != old_scene.atlas_size;
        let replacement_tiles = if replace_tiles {
            scene
                .tilemap
                .as_ref()
                .map(|map| crate::TilemapState::new(map, frame.tick))
        } else {
            None
        };
        let tile_patch = crate::TilemapState::plan(
            if replace_tiles {
                replacement_tiles.as_ref()
            } else {
                self.simulation.tilemap.as_ref()
            },
            scene.tilemap.as_ref(),
            scene.atlas_size,
            &update.tiles,
            update.tilemap_offset,
        )?;
        frame.camera = update.camera;
        frame.cameras = std::mem::take(&mut update.cameras);
        frame.poses = std::mem::take(&mut update.poses);
        frame.select_lod(scene);
        let assets = loop {
            let result =
                self.assets
                    .reload(&self.project, &candidate, scene, &update, &frame.lod_levels);
            if !result
                .as_ref()
                .is_err_and(|error| self.assets.evict_for(error))
            {
                break result?;
            }
        };
        validate_skin_meshes(scene, &assets)?;
        crate::memory::admit_scene(&candidate, scene, &assets, &frame)?;
        animation.play(scene, &update.animations);
        let replacement_presentation = if scene.presentation_capacity
            != self.project.scenes[&frame.scene].presentation_capacity
        {
            Some(crate::presentation_pool::ScenePresentation::new(
                scene.presentation_capacity,
            )?)
        } else {
            None
        };
        frame.state = update.state;
        frame.view_state = update.view_state;
        frame.modules = update.modules.states;
        frame.module_digest = update.modules.digest;
        frame.sprites = update.sprites;
        frame.sprite_camera = update.sprite_camera;
        frame.frames = update.frames;
        frame.crowds = update.crowds;
        frame.highlight = update.highlight;
        frame.apply_activity(scene, update.active);
        frame.sound = None;
        frame.sound_playback = None;
        if let Some(audio) = &mut frame.audio {
            audio.clear();
        }
        frame.checkpoint = None;
        candidate.discard_transfers();
        self.controls = controls;
        self.project = candidate;
        self.assets = assets;
        self.preload = None;
        self.simulation.animation = animation;
        if replace_tiles {
            self.simulation.tilemap = replacement_tiles;
        }
        if replace_particles {
            self.simulation.particles = replacement_particles;
        }
        if let Some(patch) = tile_patch {
            self.simulation
                .tilemap
                .as_mut()
                .expect("validated tilemap")
                .apply(patch);
        }
        self.simulation
            .place_feet(&self.project.scenes[&frame.scene], &frame);
        if let Some(presentation) = replacement_presentation {
            self.simulation.presentation = presentation;
        }
        self.frame = frame;
        self.motion.stop();
        Ok(())
    }

    /// Choose the moment that the renderer shows: 0 is the tick before the
    /// last one and 1 the last one, which is also what a new session shows.
    /// Displays refresh at other rates than the simulation, so a player sets
    /// this for each image. It never changes the simulation.
    pub fn show_between(&mut self, moment: f32) {
        self.motion.moment = moment.clamp(0., 1.);
    }

    /// Whether a camera, an actor or a crowd moved in the last tick.
    pub fn in_motion(&self) -> bool {
        self.motion.moves()
    }

    /// Position and direction of a camera at the shown moment.
    pub fn shown_camera(&self, camera: &crate::SceneView) -> (Vec3, Vec3) {
        self.motion.camera(&self.frame, camera)
    }

    /// Position and yaw of an actor at the shown moment.
    pub fn shown_actor(&self, entity: &crate::Entity) -> ([f32; 3], f32) {
        self.motion.actor(&self.frame, entity)
    }

    /// Figures of a crowd, and the tick of their walk at the shown moment.
    pub fn shown_crowd(&self, id: &str, crowd: &crate::Crowd) -> (u32, f64) {
        self.motion.crowd(&self.frame, id, crowd)
    }

    /// The frame's HUD values with what only the session knows.
    pub fn hud_values(&self) -> HudValues<'_> {
        HudValues {
            session: Some(self),
            ..self.frame.hud_values()
        }
    }

    pub fn snapshot(&self) -> Value {
        let mut frame = json!(self.frame);
        if let Some(tiles) = self.tilemap() {
            let scene = &self.project.scenes[&self.frame.scene];
            frame["tilemap"] = tiles.report(scene.tilemap.as_ref().expect("active tilemap"));
        }
        let scene = &self.project.scenes[&self.frame.scene];
        if scene.main_view().grid.is_some() {
            frame["presentation"] = json!(self.surface.layout(scene).0);
        }
        if let Some(music) = &self.project.scenes[&self.frame.scene].music {
            frame["music"] = json!(music);
        }
        frame["appliedRevision"] = json!(self.project.revision);
        frame["assets"] = self.assets.report();
        if self.controls.players.len() > 1 {
            frame["players"] = self
                .controls
                .players
                .iter()
                .map(|player| json!(player.status))
                .collect();
        }
        if !self.project.manifest.services.is_empty() {
            frame["services"] = self.services.report(&self.project.manifest.services);
        }
        if let Some(presentation) = &self.simulation.presentation {
            frame["presentationPool"] = json!(presentation.stats());
            frame["presentationCue"] = json!(presentation.latest());
        }
        if let Some(particles) = &self.simulation.particles {
            frame["particlePool"] = json!(particles.stats());
            frame["particleFirst"] = json!(particles.draws(self.frame.tick).next());
        }
        if let Some(poses) = self
            .simulation
            .animation
            .report(&self.project.scenes[&self.frame.scene])
        {
            frame["skeletons"] = poses;
        }
        if let Some(actors) = self
            .simulation
            .animation
            .actors_snapshot(&self.project.scenes[&self.frame.scene])
        {
            frame["animations"] = actors;
        }
        if let Some(feet) = self
            .simulation
            .animation
            .feet_report(&self.project.scenes[&self.frame.scene], &self.frame)
        {
            frame["footIk"] = feet;
        }
        #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
        if let Some(world) = &self.simulation.world {
            frame["physics"] = world.snapshot(true);
        }
        frame
    }

    /// Everything that must be equal on every screen of one match: the scene,
    /// its tick, script state, world and controls. Compare it between two
    /// sessions with the same inputs to find a difference.
    pub fn shared_state(&self) -> Value {
        let frame = &self.frame;
        let shared = json!({
            "scene":frame.scene, "tick":frame.tick, "seed":frame.seed,
            "position":frame.position, "yaw":frame.yaw, "pitch":frame.pitch,
            "blocked":frame.blocked, "state":frame.state, "modules":frame.modules, "poses":frame.poses,
            "inactive":frame.inactive_entities, "controls":self.controls,
            "animation":self.simulation.animation.tick,
            "animations":self.simulation.animation.actors_snapshot(&self.project.scenes[&frame.scene]),
            "tiles":self.tilemap().map(|tiles| tiles.cells()),
        });
        #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
        if let Some(world) = &self.simulation.world {
            let mut shared = shared;
            shared["physics"] = world.snapshot(true);
            return shared;
        }
        shared
    }

    /// What each native module cost when it last ran.
    pub fn module_costs(&self) -> BTreeMap<String, crate::ModuleCost> {
        self.modules.costs()
    }

    pub fn presentation_pool_stats(&self) -> Option<crate::PresentationPoolStats> {
        self.simulation
            .presentation
            .as_ref()
            .map(|pool| pool.stats())
    }

    pub fn tilemap(&self) -> Option<&crate::TilemapState> {
        self.simulation.tilemap.as_ref()
    }

    pub fn particle_stats(&self) -> Option<crate::PresentationPoolStats> {
        self.simulation
            .particles
            .as_ref()
            .map(crate::particles::SceneParticles::stats)
    }

    pub fn particle_overflows(&self) -> u64 {
        self.particle_overflows
    }

    /// Duration of the last particle update since the previous call. The first
    /// call turns the timer on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn time_particles(&mut self) -> Option<std::time::Duration> {
        self.particle_timer.replace(None).flatten()
    }

    pub fn particles(&self) -> impl Iterator<Item = crate::ParticleDraw> {
        self.simulation
            .particles
            .iter()
            .flat_map(|pool| pool.draws(self.frame.tick))
    }

    /// Rejected presentation cue insertions since the session began.
    pub fn presentation_overflows(&self) -> u64 {
        self.presentation_overflows
    }

    /// Clip tick and skinning matrices for the committed rig pose.
    pub fn skin_palette(&self, skeleton: &str) -> Option<(u32, &[glam::Mat4])> {
        self.simulation.animation.palette(skeleton)
    }

    /// Skinning palette and change key for a specific scene entity.
    pub fn entity_skin_palette(&self, index: usize) -> Option<(u64, &[glam::Mat4])> {
        self.simulation.animation.entity_palette(index).or_else(|| {
            let skin = self.project.scenes[&self.frame.scene]
                .entities
                .get(index)?
                .skin
                .as_ref()?;
            self.skin_palette(&skin.skeleton)
                .map(|(tick, palette)| (u64::from(tick), palette))
        })
    }

    pub fn retain(&mut self, tag: &str, id: &str) -> Result<()> {
        ensure!(!tag.is_empty() && tag.len() <= 128, "invalid retention tag");
        let scene = &self.project.scenes[&self.frame.scene];
        ensure!(
            scene
                .required
                .iter()
                .chain(&scene.streamed)
                .any(|v| v == id),
            "asset not declared by active scene"
        );
        self.assets
            .acquire(&self.project, &format!("retain/{tag}"), &[id.into()])
    }

    pub fn release(&mut self, tag: &str) {
        self.assets.release(&format!("retain/{tag}"));
    }

    /// Take the next step of the scene's preload list. A failure only means that
    /// the next scene loads the asset itself.
    fn advance_preload(&mut self) {
        let scene = &self.project.scenes[&self.frame.scene];
        let Some(id) = self.assets.next_preload(scene) else {
            self.preload = None;
            return;
        };
        if self.preload.as_ref().is_some_and(|(asked, _)| asked == id) {
            return;
        }
        let id = id.clone();
        self.preload = None;
        if let Err(error) = self.assets.preload(&self.project, &id) {
            match error.downcast::<crate::AssetRequest>() {
                Ok(request) => self.preload = Some((id, request.0)),
                Err(error) => self.skip_preload_of(&id, &error),
            }
        }
    }

    fn skip_preload_of(&mut self, id: &str, error: &anyhow::Error) {
        self.assets.skip_preload(id);
        let message = format!("Skipped {id}: {error:#}");
        self.write_log(crate::Level::Warning, "preload", &message);
    }

    /// Sources that the scene's preload list waits for. Load them without
    /// pausing the game, supply them to `project` and call `finish_preload`.
    pub fn preload_request(&self) -> Option<&[String]> {
        self.preload.as_ref().map(|(_, paths)| paths.as_slice())
    }

    /// Continue after the host supplied the requested sources, or after it
    /// failed to load them. No tick may wait for assets at that time. The
    /// result of an old request changes nothing.
    pub fn finish_preload(&mut self, paths: &[String], result: Result<()>) {
        if self.preload_request() == Some(paths)
            && let Some((id, _)) = self.preload.take()
            && let Err(error) = result.and_then(|()| self.assets.preload(&self.project, &id))
        {
            self.skip_preload_of(&id, &error);
        }
        self.project.discard_transfers();
        self.advance_preload();
    }

    /// The limits that this session enforces.
    pub fn memory_limits(&self) -> crate::MemoryLimits {
        let target = crate::CookTarget::current();
        self.project.manifest.memory_limits(target)
    }

    /// CPU, GPU and audio memory, each with its limit.
    pub fn memory(&self) -> Value {
        self.assets.memory_report(self.memory_limits())
    }

    /// Script output and engine messages since the session began.
    pub fn log(&self) -> &crate::Log {
        &self.log.log
    }

    pub fn step(&mut self, input: &Input) -> Result<()> {
        let before = [self.particle_overflows, self.presentation_overflows];
        let result = loop {
            let result = self.try_step(input);
            let retry = result
                .as_ref()
                .is_err_and(|error| self.assets.evict_for(error));
            self.log.settle(&result, retry);
            if !retry {
                break result;
            }
        };
        if result.is_ok() {
            self.advance_preload();
        } else {
            // The clock runs on while a tick waits for content.
            self.motion.stop();
        }
        if self.particle_overflows != before[0] {
            self.pool_overflow(crate::Pool::Particles);
        }
        if self.presentation_overflows != before[1] {
            self.pool_overflow(crate::Pool::Presentation);
        }
        result
    }

    /// Log entries dropped from a full pool. `check_pools` reports them as an
    /// error once, after the tick that dropped them has committed.
    pub fn pool_overflow(&mut self, pool: crate::Pool) {
        let message = "The pool is full. New entries were dropped";
        self.write_log(crate::Level::Warning, pool.name(), message);
        if !self.overflowed.contains(&pool) {
            self.overflowed.push(pool);
        }
    }

    pub fn check_pools(&mut self) -> Result<()> {
        if self.overflowed.is_empty() {
            return Ok(());
        }
        let allowed = &self.project.manifest.allow_overflow;
        let pool = self.overflowed.iter().find(|pool| !allowed.contains(pool));
        let failure = pool.filter(|_| !self.log.quiet).map(|&pool| {
            let detail = match pool {
                crate::Pool::Particles => self.particle_stats(),
                crate::Pool::Presentation => self.presentation_pool_stats(),
                _ => None,
            }
            .map_or_else(
                || "at its limit".into(),
                |stats| format!("capacity {}", stats.capacity),
            );
            crate::Defect::full_pool(pool, &detail)
        });
        self.overflowed.clear();
        failure.map_or(Ok(()), |defect| Err(defect.into()))
    }

    pub fn write_log(&mut self, level: crate::Level, source: &str, message: &str) {
        let frame = &self.frame;
        self.log
            .log
            .write(level, &frame.scene, frame.tick, source, message);
    }

    /// Release sessions skip script output and keep playing when a pool fills.
    pub fn set_mode(&mut self, mode: crate::BuildMode) {
        self.log.quiet = mode == crate::BuildMode::Release;
    }

    /// Keep no script output at all. Only a measurement of the log's own cost
    /// needs this. Players always log.
    pub fn disable_script_log(&mut self) {
        self.log.quiet = true;
        self.log.off = true;
    }

    fn try_step(&mut self, input: &Input) -> Result<()> {
        self.modules.check()?;
        input.validate(&self.project.manifest)?;
        let surface = input.viewport.map_or(self.surface, |viewport| Surface {
            viewport,
            pixel_ratio: input.pixel_ratio.unwrap_or(1.),
        });
        let (layout, unit) = surface.layout(&self.project.scenes[&self.frame.scene]);
        let mut mapped;
        let size = |viewport: Viewport| [viewport.width, viewport.height];
        let moved = layout.scale != unit || layout.left != 0 || layout.top != 0;
        let input = if moved || size(layout.viewport) != size(surface.viewport) {
            mapped = input.clone();
            for pointer in &mut mapped.pointers {
                let logical = |at: f32, start: u32| {
                    ((f64::from(at) * unit - f64::from(start)) / layout.scale) as f32
                };
                pointer.x = logical(pointer.x, layout.left);
                pointer.y = logical(pointer.y, layout.top);
            }
            if mapped.viewport.is_some() {
                mapped.viewport = Some(layout.viewport);
            }
            &mapped
        } else {
            input
        };
        let mut next = self.frame.clone();
        next.viewport = layout.viewport;
        if let Some(t) = input.calendar {
            next.calendar = t;
        }
        if let Some(tag) = &input.locale {
            next.locale.clone_from(tag);
        }
        if let Some(player) = input.local_player {
            next.local_player = player;
        }
        if let Some(event) = input.lifecycle {
            next.suspended = matches!(event, Lifecycle::Suspend);
        }
        ensure!(
            input.services.is_empty() || !next.suspended,
            "service callbacks require an active tick"
        );
        let controls = self.controls.next(input);
        if !next.suspended {
            next.tick += 1;
            let scene = &self.project.scenes[&next.scene];
            advance(scene, &mut next, controls.all.movement, controls.all.look);
            next.target = pick(scene, &next);
        }
        next.sound = None;
        next.sound_playback = None;
        next.checkpoint = None;
        if let Some(saved) = &input.saved {
            self.modules
                .restore(&self.project.manifest, saved, &mut next)?;
        }
        if !next.suspended || input.lifecycle.is_some() {
            let service_step = self.services.process(&input.services);
            let mut update = dispatch(
                &self.project,
                &next,
                "step",
                (input, &controls),
                (&self.simulation, &self.simulation.animation),
                &service_step.events,
                (&self.modules, &self.log),
            )?;
            let service_request = update.services.pop();
            if let Some(request) = &service_request {
                self.services.validate_request(&service_step, request)?;
            }
            let left_scene = update.scene.is_some();
            let scene = &self.project.scenes[&next.scene];
            let tile_patch = crate::TilemapState::plan(
                self.simulation.tilemap.as_ref(),
                scene.tilemap.as_ref(),
                scene.atlas_size,
                &update.tiles,
                update.tilemap_offset,
            )?;
            ensure!(
                tile_patch.is_none() || (!left_scene && !next.suspended),
                "tile updates require an active scene without a transition"
            );
            let cue: Option<SpatialSound> = update
                .spatial_sound
                .take()
                .map(serde_json::from_value)
                .transpose()
                .context("invalid spatial sound")?;
            if let Some(cue) = &cue {
                cue.validate()?;
                ensure!(
                    scene.required.contains(&cue.asset) || scene.streamed.contains(&cue.asset),
                    "undeclared spatial sound asset {}",
                    cue.asset
                );
            }
            let (clip, playback) = sound_event(&self.project, &next, "step", update.sound.take());
            let sound = clip.as_ref().or(cue.as_ref().map(|cue| &cue.asset));
            // Stage owner changes and scene activation together. A failed decode,
            // budget check or enter script must leave the old session playable.
            let mut staged = None;
            if update.scene.is_some()
                || update.stream.is_some()
                || !update.retain.is_empty()
                || !update.release.is_empty()
                || self.assets.has_sound()
                || sound.is_some_and(|id| !scene.required.contains(id))
            {
                let mut assets = self.assets.stage();
                assets.apply_script(&self.project, &self.project.scenes[&next.scene], &update)?;
                if update.scene.is_none() {
                    assets.sound(&self.project, &self.project.scenes[&next.scene], sound)?;
                }
                staged = Some(assets);
            }
            next.state = update.state;
            if update.view_state.is_some() {
                next.view_state = update.view_state;
            }
            next.sprites = update.sprites;
            next.sprite_camera = update.sprite_camera;
            next.poses = update.poses;
            next.frames = update.frames;
            next.crowds = update.crowds;
            next.camera = update.camera;
            next.cameras = update.cameras;
            next.highlight = update.highlight;
            next.sound = clip;
            next.sound_playback = playback;
            next.modules = update.modules.states;
            next.module_digest = update.modules.digest;
            next.checkpoint = update.checkpoint;
            next.keep_script_save(&self.project.manifest);
            next.apply_activity(scene, update.active);
            if !left_scene && !scene.streamed_lod_entities.is_empty() {
                next.select_lod(scene);
                if next.lod_levels != self.frame.lod_levels {
                    let assets = staged.get_or_insert_with(|| self.assets.stage());
                    assets.select_lod(&self.project, scene, &next.lod_levels)?;
                    crate::memory::admit_scene(&self.project, scene, assets, &next)?;
                }
            }
            if let Some(cue) = cue {
                let assets = staged.as_ref().unwrap_or(&self.assets);
                let payload = assets.payload(&cue.asset);
                next.audio
                    .get_or_insert_with(SpatialAudio::default)
                    .start(cue, next.tick, payload)?;
            }
            let listener = next.audio.as_ref().map(|_| next.view().0);
            let yaw = next.camera.map_or(next.yaw, |camera| camera[3] as f32);
            if let (Some(audio), Some(listener)) = (&mut next.audio, listener) {
                if next.suspended {
                    audio.clear();
                } else {
                    audio.update(next.tick, listener, yaw);
                }
            }
            if let Some(id) = update.scene {
                next.scene = id;
                if let Some(scene) = self.project.scenes.get(&next.scene) {
                    next.viewport = surface.layout(scene).0.viewport;
                }
                self.simulation = activate(
                    &self.project,
                    &mut next,
                    staged.as_mut().unwrap(),
                    &controls.rest(),
                    &self.modules,
                    &self.log,
                )?;
            } else {
                #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
                if let Some(world) = &mut self.simulation.world {
                    if let Some(saved) = update.restore_physics {
                        let declaration =
                            scene.physics.as_ref().expect("active physics declaration");
                        let checkpoint =
                            serde_json::from_value(saved).context("invalid physics checkpoint")?;
                        *world = declaration.restore(&scene.id, checkpoint)?;
                    } else {
                        let save = update
                            .save_physics
                            .then(|| next.checkpoint.as_mut().expect("validated checkpoint"));
                        world.advance(update.physics, !next.suspended, save)?;
                        next.keep_script_save(&self.project.manifest);
                    }
                }
                if !scene.skeletons.is_empty() && (!next.suspended || !update.animations.is_empty())
                {
                    if !next.suspended {
                        self.simulation.animation.advance(scene);
                    }
                    self.simulation.animation.play(scene, &update.animations);
                    self.simulation.place_feet(scene, &next);
                }
                if let Some(patch) = tile_patch {
                    self.simulation
                        .tilemap
                        .as_mut()
                        .expect("validated tilemap")
                        .apply(patch);
                }
                if !next.suspended
                    && let (Some(config), Some(pool)) =
                        (&scene.particles, &mut self.simulation.particles)
                {
                    let before = pool.stats().rejected_insertions;
                    #[cfg(not(target_arch = "wasm32"))]
                    let started = self.particle_timer.map(|_| std::time::Instant::now());
                    pool.step(config, next.tick, next.seed, &update.emit_particles);
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(started) = started {
                        self.particle_timer = Some(Some(started.elapsed()));
                    }
                    self.particle_overflows = self
                        .particle_overflows
                        .saturating_add(pool.stats().rejected_insertions - before);
                }
                if !next.suspended
                    && let Some(pool) = &mut self.simulation.presentation
                {
                    let before = pool.stats().rejected_insertions;
                    pool.step(next.tick, update.present);
                    self.presentation_overflows = self
                        .presentation_overflows
                        .saturating_add(pool.stats().rejected_insertions - before);
                }
            }
            if let Some(assets) = staged {
                self.assets = assets.commit();
            }
            self.services
                .commit(service_step, service_request, left_scene);
            self.controls = controls;
        }
        let last = std::mem::replace(&mut self.frame, next);
        let crowds = !self.project.scenes[&self.frame.scene].crowds.is_empty();
        self.motion.follow(last, &self.frame, crowds, input);
        self.surface = surface;
        self.project.discard_transfers();
        Ok(())
    }
}

fn activate(
    project: &Project,
    frame: &mut Snapshot,
    assets: &mut Residency,
    controls: &Controls,
    modules: &Modules,
    log: &ScriptLog,
) -> Result<SceneSimulation> {
    #[cfg(feature = "scene-inspector")]
    {
        frame.inspector = Default::default();
    }
    let scene = project
        .scenes
        .get(&frame.scene)
        .with_context(|| format!("unknown scene {}", frame.scene))?;
    frame.position = scene.spawn;
    frame.blocked = false;
    frame.yaw = scene.yaw;
    frame.pitch = 0.;
    frame.camera = None;
    frame.cameras.clear();
    frame.highlight.clear();
    if let Some(audio) = &mut frame.audio {
        audio.clear();
    }
    frame.inactive_entities.clear();
    frame.target = pick(scene, frame);
    let mut simulation = SceneSimulation {
        animation: crate::animation::Animation::new(scene, 0),
        tilemap: scene
            .tilemap
            .as_ref()
            .map(|map| crate::TilemapState::new(map, frame.tick)),
        presentation: crate::presentation_pool::ScenePresentation::new(
            scene.presentation_capacity,
        )?,
        particles: scene
            .particles
            .as_ref()
            .map(|config| crate::particles::SceneParticles::new(config, frame.tick))
            .transpose()?,
        #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
        world: scene
            .physics
            .as_ref()
            .map(|physics| physics.build(&scene.id, project.manifest.save_id.is_some()))
            .transpose()?,
    };
    let change = dispatch(
        project,
        frame,
        "enter",
        (&Input::default(), controls),
        (&simulation, &simulation.animation),
        &[],
        (modules, log),
    )?;
    ensure!(
        change.scene.is_none(),
        "enter cannot trigger a nested scene change"
    );
    if let Some(patch) = crate::TilemapState::plan(
        simulation.tilemap.as_ref(),
        scene.tilemap.as_ref(),
        scene.atlas_size,
        &change.tiles,
        change.tilemap_offset,
    )? {
        simulation
            .tilemap
            .as_mut()
            .expect("validated tilemap")
            .apply(patch);
    }
    assets.acquire(project, "scene", &scene.required)?;
    validate_skin_meshes(scene, assets)?;
    assets.change_scene();
    assets.apply_script(project, scene, &change)?;
    let (clip, playback) = sound_event(project, frame, "enter", change.sound);
    assets.sound(project, scene, clip.as_ref())?;
    assets.keep_preloads(scene);
    frame.state = change.state;
    frame.view_state = change.view_state;
    frame.modules = change.modules.states;
    frame.module_digest = change.modules.digest;
    frame.sprites = change.sprites;
    frame.sprite_camera = change.sprite_camera;
    frame.poses = change.poses;
    frame.frames = change.frames;
    frame.crowds = change.crowds;
    frame.camera = change.camera;
    frame.cameras = change.cameras;
    frame.highlight = change.highlight;
    frame.apply_activity(scene, change.active);
    frame.select_lod(scene);
    assets.select_lod(project, scene, &frame.lod_levels)?;
    crate::memory::admit_scene(project, scene, assets, frame)?;
    frame.sound = clip;
    frame.sound_playback = playback;
    if change.checkpoint.is_some() {
        frame.checkpoint = change.checkpoint;
        frame.keep_script_save(&project.manifest);
    }
    simulation.animation.play(scene, &change.animations);
    simulation.place_feet(scene, frame);
    Ok(simulation)
}

fn sound_event(
    project: &Project,
    frame: &Snapshot,
    phase: &str,
    id: Option<String>,
) -> (Option<String>, Option<crate::SoundPlayback>) {
    if let Some(id) = &id
        && let Some(cue) = project.manifest.audio_cues.get(id)
    {
        let (clip, playback) = cue.sample(&frame.scene, id, phase, frame.seed, frame.tick);
        return (Some(clip), Some(playback));
    }
    (id, None)
}

fn validate_skin_meshes(scene: &Scene, assets: &Residency) -> Result<()> {
    for entity in scene.entities.iter().filter(|entity| entity.skin.is_some()) {
        let mesh = entity
            .components
            .asset
            .as_ref()
            .and_then(|id| assets.mesh(id))
            .with_context(|| format!("missing skin mesh on {}", entity.id))?;
        ensure!(
            mesh.vertices.len() == entity.skin_weights.len(),
            "one skin weight record required per mesh vertex on {}",
            entity.id
        );
    }
    Ok(())
}

fn validate_checkpoint(manifest: &Manifest, payload: &Value) -> Result<()> {
    ensure!(
        manifest.save_id.is_some(),
        "checkpoint requires save_id in game.toml"
    );
    validate_checkpoint_size(payload)
}

pub(crate) fn validate_checkpoint_size(payload: &Value) -> Result<()> {
    ensure!(
        payload.is_object() && json_fits(payload, 256 * 1024),
        "checkpoint must be an object up to 256 KiB"
    );
    Ok(())
}

fn default_locale(manifest: &Manifest) -> String {
    manifest
        .localization
        .as_ref()
        .map_or_else(String::new, |localization| localization.default.clone())
}

fn dispatch(
    project: &Project,
    frame: &Snapshot,
    phase: &str,
    (input, controls): (&Input, &Controls),
    (_simulation, animation): (&SceneSimulation, &crate::animation::Animation),
    service_events: &[crate::ServiceResult],
    (modules, log): (&Modules, &ScriptLog),
) -> Result<Changes> {
    let scene = &project.scenes[&frame.scene];
    let target = scene
        .entities
        .iter()
        .find(|e| Some(&e.id) == frame.target.as_ref());
    // Modules and the script see the same committed values, and none sees what
    // another one returns in this tick.
    let mut module_tick = modules.run(project, frame, phase, controls)?;
    let saved = input
        .saved
        .as_ref()
        .map(|saved| crate::modules::script_part(&project.manifest, saved));
    let (origin, direction) = frame.view();
    let aim = json!({"origin":origin.to_array(), "direction":direction.to_array()});
    let mut event = json!({"phase":phase,"tick":frame.tick,"seed":frame.seed,"dt":1./TICK_RATE as f64,
        "data":(phase != "step").then_some(&scene.data),
        "target":target,"aim":aim,"input":controls,"viewport":frame.viewport,"calendar":frame.calendar,
        "modules":frame.modules,"services":service_events,"animations":animation.actors_event(scene)});
    #[cfg(feature = "scene-inspector")]
    if let Some(target) = target {
        event["target"]["position"] = json!(frame.scene_position(target));
    }
    // Every documented field is present, because reading a missing one is an error.
    for (name, value) in [
        ("pointers", json!(input.pointers)),
        ("touch", json!(input.touch)),
        ("saved", json!(saved)),
        ("viewport", json!(input.viewport)),
        ("calendar", json!(input.calendar)),
        ("lifecycle", json!(input.lifecycle)),
    ] {
        event["input"][name] = value;
    }
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    let event = {
        let mut event = event;
        event["physics"] = Value::Null;
        if let Some(world) = &_simulation.world {
            event["physics"] = world.snapshot(phase == "step" && !frame.suspended);
            event["physics"]["active"] = json!(phase == "step" && !frame.suspended);
        }
        event
    };
    let script = &project.scripts[&frame.scene];
    let changes = if script.has_view() {
        let mut shared = event.clone();
        let fields = shared.as_object_mut().expect("event object");
        fields.retain(|name, _| !LOCAL_EVENT.contains(&name.as_str()));
        let fields = shared["input"].as_object_mut().expect("event input");
        fields.retain(|name, _| !LOCAL_INPUT.contains(&name.as_str()));
        let changes = script.update(&frame.state, &shared, !log.quiet);
        changes.and_then(|mut changes| {
            // The next scene presents itself when it is entered.
            if changes.scene.is_none() {
                let mut event = event;
                event["locale"] = json!(frame.locale);
                event["local_player"] = json!(frame.local_player);
                let empty = json!({}).into();
                let view = frame.view_state.as_ref().unwrap_or(&empty);
                script.view(&mut changes, view, &event)?;
            }
            Ok(changes)
        })
    } else {
        script.update(&frame.state, &event, !log.quiet)
    };
    log.collect(frame, &scene.script, script);
    let mut changes = changes?;
    module_tick.merge(project, frame, &mut changes, script.has_view())?;
    changes.modules = module_tick;
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    {
        let in_world = phase == "step" && _simulation.world.is_some() && changes.scene.is_none();
        ensure!(
            changes.physics.is_empty() || (in_world && !frame.suspended),
            "physics commands require an active step without a scene transition"
        );
        ensure!(
            !changes.save_physics || (in_world && changes.checkpoint.is_some()),
            "saving physics requires a checkpoint in the active physics scene"
        );
        ensure!(
            changes.restore_physics.is_none()
                || (in_world
                    && !frame.suspended
                    && input.saved.is_some()
                    && _simulation
                        .world
                        .as_ref()
                        .is_some_and(|world| world.tick() == 0)
                    && changes.physics.is_empty()
                    && !changes.save_physics),
            "restoring physics requires saved input in a fresh world without physics commands"
        );
    }
    ensure!(
        changes.active.is_empty() || changes.scene.is_none(),
        "{}: apply entity activation in the current scene before changing scenes",
        scene.script
    );
    for id in changes.active.keys() {
        ensure!(
            scene.entities.iter().any(|entity| &entity.id == id),
            "{}: unknown entity {id} in active",
            scene.script
        );
    }
    ensure!(
        changes.animations.is_empty() || changes.scene.is_none(),
        "{}: select animations in the current scene before changing scenes",
        scene.script
    );
    crate::animation::validate_plays(scene, &changes.animations)
        .with_context(|| scene.script.clone())?;
    for (id, pose) in &changes.poses {
        ensure!(
            scene.entities.iter().any(|e| e.movable && &e.id == id)
                && pose.iter().all(|&n| (n as f32).is_finite()),
            "{}: invalid pose for {id}",
            scene.script
        );
    }
    for (id, index) in &changes.frames {
        let entity = scene.entities.iter().find(|e| &e.id == id);
        ensure!(
            entity.is_some_and(|e| *index as usize <= e.components.frames.len()),
            "{}: {id} has no mesh frame {index}",
            scene.script
        );
    }
    for (id, control) in &changes.crowds {
        ensure!(
            scene.crowds.get(id).is_some_and(|crowd| {
                crowd.shown(*control) <= crowd.count
                    && control.tick.is_none_or(|tick| tick.abs() <= 1.0e12)
            }),
            "{}: crowds names an unknown crowd {id}, or a count or tick out of range",
            scene.script
        );
    }
    ensure!(
        changes.highlight.len() <= crate::MAX_HIGHLIGHTS,
        "{}: highlight can name at most {} entities",
        scene.script,
        crate::MAX_HIGHLIGHTS
    );
    for id in &changes.highlight {
        let entity = scene.entities.iter().find(|e| &e.id == id);
        let entity = entity
            .with_context(|| format!("{}: unknown entity {id} in highlight", scene.script))?;
        ensure!(
            entity.components.can_highlight(),
            "{}: highlight needs a solid mesh or a coloured box. {id} has neither",
            scene.script
        );
    }
    if let Some(camera) = changes.camera {
        ensure!(
            crate::display::valid_pose(&camera),
            "{}: invalid camera",
            scene.script
        );
    }
    for (id, pose) in &changes.cameras {
        ensure!(
            scene.views.iter().any(|view| view.id == *id && !view.main),
            "{}: cameras has no camera {id}. Set the pose of the main camera in camera",
            scene.script
        );
        ensure!(
            crate::display::valid_pose(pose),
            "{}: invalid pose for camera {id}",
            scene.script
        );
    }
    crate::sprite::validate(scene, &changes.sprites)?;
    if let Some(id) = &changes.sound {
        let clips = project
            .manifest
            .audio_cues
            .get(id)
            .map_or(std::slice::from_ref(id), |cue| &cue.clips);
        for clip in clips {
            ensure!(
                scene.required.contains(clip) || scene.streamed.contains(clip),
                "undeclared audio asset {clip}"
            );
        }
    }
    ensure!(
        changes.spatial_sound.is_none()
            || (phase == "step"
                && !frame.suspended
                && changes.scene.is_none()
                && changes.sound.is_none()),
        "spatial sound requires an active step without a scene change or another sound"
    );
    if let Some(payload) = &changes.checkpoint {
        validate_checkpoint(&project.manifest, payload)?;
    }
    ensure!(
        changes.present.is_empty()
            || (phase == "step" && !frame.suspended && changes.scene.is_none()),
        "presentation cues require an active step without a scene transition"
    );
    crate::presentation_pool::validate_cues(scene.presentation_capacity, &changes.present)?;
    ensure!(
        changes.emit_particles.is_empty()
            || (phase == "step" && !frame.suspended && changes.scene.is_none()),
        "particle bursts require an active step without a scene transition"
    );
    crate::Particles::validate_bursts(scene.particles.as_ref(), &changes.emit_particles)?;
    ensure!(
        changes.services.is_empty()
            || (changes.services.len() == 1
                && phase == "step"
                && !frame.suspended
                && changes.scene.is_none()
                && project
                    .manifest
                    .services
                    .provider(changes.services[0].capability)
                    == Some(crate::RewardProvider::Fake)),
        "one service request is allowed on an active step with a configured fake provider"
    );
    Ok(changes)
}

fn advance(scene: &Scene, frame: &mut Snapshot, movement: [f32; 2], look: [f32; 2]) {
    if scene.fixed_camera {
        return;
    }
    frame.yaw = (frame.yaw + look[0]).rem_euclid(360.);
    frame.pitch = (frame.pitch + look[1]).clamp(-89., 89.);
    let (sin, cos) = sin_cos(frame.yaw.to_radians());
    let [x, z] = movement;
    let velocity = Vec3::new(x * cos + z * sin, 0., x * sin - z * cos).clamp_length_max(1.);
    let mut pos = Vec3::from_array(frame.position);
    frame.blocked = false;
    let distance = scene.move_speed / TICK_RATE as f32;
    let steps = (distance / 0.20).ceil().max(1.) as u32;
    for _ in 0..steps {
        for axis in [0, 2] {
            if velocity[axis].abs() < 0.000001 {
                continue;
            }
            let mut candidate = pos;
            candidate[axis] += velocity[axis] * distance / steps as f32;
            if scene.entities.iter().any(|entity| {
                if entity.components.solid != Some(true) || !frame.entity_active(&entity.id) {
                    return false;
                }
                let half = Vec3::from_array(entity.components.bounds.unwrap()) * 0.5;
                // Test the distance between a vertical capsule segment and a static box.
                let delta = (candidate - Vec3::from_array(frame.scene_position(entity))).abs();
                let gap = (delta - half - Vec3::Y * 0.6).max(Vec3::ZERO);
                gap.length_squared() < 0.25 * 0.25
            }) {
                frame.blocked = true;
                continue;
            }
            pos = candidate;
        }
    }
    frame.position = pos.to_array();
}

pub fn view_direction(yaw: f32, pitch: f32) -> Vec3 {
    let (sin, cos) = sin_cos(yaw.to_radians());
    let (up, flat) = sin_cos(pitch.to_radians());
    Vec3::new(sin * flat, up, -cos * flat)
}

/// Values that the HUD binds to. A key of the view state comes first.
#[derive(Clone, Copy)]
pub struct HudValues<'a> {
    view: Option<&'a Value>,
    state: &'a Value,
    session: Option<&'a Session>,
}

impl<'a> HudValues<'a> {
    pub fn get(self, key: &str) -> Option<&'a Value> {
        self.view
            .and_then(|view| view.get(key))
            .or_else(|| self.state.get(key))
    }

    /// Text of the latest presentation cue.
    pub fn cue(self) -> Option<&'a str> {
        let presentation = self.session?.simulation.presentation.as_ref()?;
        presentation.latest().map(|cue| cue.text.as_str())
    }

    /// The last callback of a platform service, in words.
    pub fn callback(self) -> Option<String> {
        self.session?.services.last_callback()
    }
}

impl<'a> From<&'a Value> for HudValues<'a> {
    fn from(state: &'a Value) -> Self {
        Self {
            view: None,
            state,
            session: None,
        }
    }
}

impl Snapshot {
    fn keep_script_save(&mut self, manifest: &Manifest) {
        if !manifest.modules.is_empty()
            && let Some(payload) = &self.checkpoint
        {
            self.script_save = Some(crate::modules::script_part(manifest, payload));
        }
    }

    pub fn hud_values(&self) -> HudValues<'_> {
        HudValues {
            view: self.view_state.as_deref(),
            state: &self.state,
            session: None,
        }
    }

    pub fn spatial_voices(&self) -> &[crate::SpatialVoice] {
        self.audio
            .as_ref()
            .map_or(&[], |audio| audio.voices.as_slice())
    }

    pub fn entity_active(&self, id: &str) -> bool {
        #[cfg(feature = "scene-inspector")]
        if let Some(active) = self.inspector.active(id) {
            return active;
        }
        !self.inactive_entities.contains(id) && self.state["hidden"][id] != true
    }

    #[inline]
    pub fn scene_position(&self, entity: &crate::Entity) -> [f32; 3] {
        #[cfg(feature = "scene-inspector")]
        return self.inspector_position(entity, entity.position);
        #[cfg(not(feature = "scene-inspector"))]
        entity.position
    }

    pub fn actor_pose(&self, entity: &crate::Entity) -> ([f32; 3], f32) {
        let [x, y, z] = entity.position;
        let [x, y, z, yaw] = self
            .poses
            .get(&entity.id)
            .map(|values| values.map(|value| value as f32))
            .unwrap_or([x, y, z, 0.]);
        let position = [x, y, z];
        #[cfg(feature = "scene-inspector")]
        let position = self.inspector_position(entity, position);
        (position, yaw)
    }

    /// How many figures of a crowd show, and at which tick of their walk.
    pub fn crowd(&self, id: &str, crowd: &crate::Crowd) -> (u32, f64) {
        let control = self.crowds.get(id).copied().unwrap_or_default();
        (
            crowd.shown(control),
            control.tick.unwrap_or(self.tick as f64),
        )
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_position(&self, entity: &crate::Entity, position: [f32; 3]) -> [f32; 3] {
        self.inspector.position(entity, position)
    }

    fn apply_activity(&mut self, scene: &Scene, changes: BTreeMap<String, bool>) {
        let mut changed = false;
        for (id, active) in changes {
            changed |= if active {
                self.inactive_entities.remove(&id)
            } else {
                self.inactive_entities.insert(id)
            };
        }
        if changed {
            self.target = pick(scene, self);
        }
    }

    /// Select the same LOD family for every view using the main camera eye.
    fn select_lod(&mut self, scene: &Scene) {
        self.lod_levels.clear();
        if scene.streamed_lod_entities.is_empty() {
            return;
        }
        let (eye, _) = self.camera_view(scene.main_view());
        for &index in &scene.streamed_lod_entities {
            let entity = &scene.entities[index];
            let (position, _) = self.actor_pose(entity);
            let distance_sq = Vec3::from_array(position).distance_squared(eye);
            let level = entity.components.lod.partition_point(|level| {
                let distance = level.distance.expect("validated distance rule");
                distance_sq >= distance * distance
            });
            self.lod_levels.insert(index, level);
        }
    }

    /// Position and direction of the main camera.
    pub fn view(&self) -> (Vec3, Vec3) {
        self.camera.map_or_else(
            || {
                (
                    Vec3::from_array(self.position) + Vec3::Y * 0.55,
                    view_direction(self.yaw, self.pitch),
                )
            },
            look,
        )
    }

    /// Position and direction of any camera of the scene.
    pub fn camera_view(&self, camera: &crate::SceneView) -> (Vec3, Vec3) {
        let pose = self.cameras.get(&camera.id).copied().or(camera.pose);
        pose.map_or_else(|| self.view(), look)
    }
}

fn look([x, y, z, yaw, pitch]: [f64; 5]) -> (Vec3, Vec3) {
    (
        Vec3::new(x as f32, y as f32, z as f32),
        view_direction(yaw as f32, pitch as f32),
    )
}

fn pick(scene: &Scene, frame: &Snapshot) -> Option<String> {
    let (origin, ray) = frame.view();
    let mut closest = 3.0_f32;
    let mut target = None;
    for entity in &scene.entities {
        let Some(size) = entity.components.bounds else {
            continue;
        };
        if !frame.entity_active(&entity.id) {
            continue;
        }
        let half = Vec3::from_array(size) * 0.5;
        let center = Vec3::from_array(frame.scene_position(entity)) - origin;
        let (mut near, mut far) = (0f32, closest);
        for axis in 0..3 {
            if ray[axis].abs() < 1e-6 {
                if center[axis].abs() > half[axis] {
                    far = -1.;
                    break;
                }
            } else {
                let a = (center[axis] - half[axis]) / ray[axis];
                let b = (center[axis] + half[axis]) / ray[axis];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        if near <= far && near < closest {
            closest = near;
            target = Some(entity.id.clone());
        }
    }
    target
}
