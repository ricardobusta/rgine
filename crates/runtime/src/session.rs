use crate::{Manifest, Project, Residency, Scene, script::Changes};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const TICK_RATE: u32 = 60;

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub actions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<Value>,
    pub movement: [f32; 2],
    pub look: [f32; 2],
    pub pointer: Option<Pointer>,
    pub viewport: Option<Viewport>,
    pub calendar: Option<i64>,
    pub lifecycle: Option<Lifecycle>,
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub insets: [u32; 4],
}

impl Input {
    pub fn validate(&self, manifest: &Manifest) -> Result<()> {
        if let Some(saved) = &self.saved {
            validate_checkpoint(manifest, saved)?;
        }
        ensure!(
            self.movement.iter().all(|v| (-1.0..=1.0).contains(v)),
            "movement outside [-1,1]"
        );
        ensure!(
            self.look.iter().all(|v| v.is_finite()),
            "invalid look delta"
        );
        for action in &self.actions {
            ensure!(
                manifest.actions.contains(action),
                "undeclared action {action}"
            );
        }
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
    pub state: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sprites: Vec<[i32; 6]>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub poses: std::collections::BTreeMap<String, [f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<[f64; 5]>,
    pub sound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Value>,
}

pub struct Session {
    pub project: Project,
    pub frame: Snapshot,
    pub assets: Residency,
    surface: Viewport,
}

impl Session {
    pub fn start(project: Project, seed: u32) -> Result<Self> {
        let mut session = Self::initial(project, seed);
        session.enter()?;
        Ok(session)
    }

    pub(crate) fn initial(project: Project, seed: u32) -> Self {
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
            state: json!({}),
            sprites: Vec::new(),
            poses: Default::default(),
            camera: None,
            sound: None,
            checkpoint: None,
        };
        let surface = frame.viewport;
        if let Some(grid) = project.manifest.pixel {
            frame.viewport = grid.layout(surface).viewport;
        }
        Self {
            project,
            frame,
            assets: Residency::default(),
            surface,
        }
    }

    // A deferred entry may be retried after each asset or decode batch.
    pub(crate) fn enter(&mut self) -> Result<()> {
        let mut frame = self.frame.clone();
        let mut assets = Residency::default();
        activate(&self.project, &mut frame, &mut assets)?;
        self.project.discard_transfers();
        self.frame = frame;
        self.assets = assets;
        Ok(())
    }

    pub fn reload(&mut self, mut candidate: Project) -> Result<()> {
        let scene = candidate
            .scenes
            .get(&self.frame.scene)
            .context("active scene removed, restart required")?;
        let mut frame = self.frame.clone();
        frame.viewport = candidate
            .manifest
            .pixel
            .map_or(self.surface, |grid| grid.layout(self.surface).viewport);
        frame.target = pick(scene, &frame);
        let update = dispatch(&candidate, &frame, "reload", &Input::default())?;
        ensure!(update.scene.is_none(), "reload requires a scene restart");
        let assets = self
            .assets
            .reload(&self.project, &candidate, scene, &update)?;
        frame.state = update.state;
        frame.sprites = update.sprites;
        frame.poses = update.poses;
        frame.camera = update.camera;
        frame.sound = None;
        frame.checkpoint = None;
        candidate.discard_transfers();
        self.project = candidate;
        self.assets = assets;
        self.frame = frame;
        Ok(())
    }

    pub fn snapshot(&self) -> Value {
        let mut frame = json!(self.frame);
        if let Some(grid) = self.project.manifest.pixel {
            frame["presentation"] = json!(grid.layout(self.surface));
        }
        frame["appliedRevision"] = json!(self.project.revision);
        frame["assets"] = self.assets.report();
        frame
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

    pub fn step(&mut self, input: &Input) -> Result<()> {
        input.validate(&self.project.manifest)?;
        let surface = input.viewport.unwrap_or(self.surface);
        let mut mapped;
        let input = if let Some(grid) = self.project.manifest.pixel {
            let layout = grid.layout(surface);
            mapped = input.clone();
            if mapped.viewport.is_some() {
                mapped.viewport = Some(layout.viewport);
            }
            if let Some(pointer) = &mut mapped.pointer {
                pointer.x = ((f64::from(pointer.x) - f64::from(layout.left)) / layout.scale) as f32;
                pointer.y = ((f64::from(pointer.y) - f64::from(layout.top)) / layout.scale) as f32;
            }
            &mapped
        } else {
            input
        };
        let mut next = self.frame.clone();
        if let Some(v) = input.viewport {
            next.viewport = v;
        }
        if let Some(t) = input.calendar {
            next.calendar = t;
        }
        if let Some(event) = input.lifecycle {
            next.suspended = matches!(event, Lifecycle::Suspend);
        }
        if !next.suspended {
            next.tick += 1;
            let scene = &self.project.scenes[&next.scene];
            advance(scene, &mut next, input);
            next.target = pick(scene, &next);
        }
        next.sound = None;
        next.checkpoint = None;
        if !next.suspended || input.lifecycle.is_some() {
            let update = dispatch(&self.project, &next, "step", input)?;
            // Stage owner changes and scene activation together. A failed decode,
            // budget check or enter script must leave the old session playable.
            let mut staged = None;
            if update.scene.is_some()
                || update.stream.is_some()
                || !update.retain.is_empty()
                || !update.release.is_empty()
                || self.assets.has_sound()
                || update
                    .sound
                    .as_ref()
                    .is_some_and(|id| !self.project.scenes[&next.scene].required.contains(id))
            {
                let mut assets = self.assets.stage();
                assets.apply_script(&self.project, &self.project.scenes[&next.scene], &update)?;
                if update.scene.is_none() {
                    assets.sound(
                        &self.project,
                        &self.project.scenes[&next.scene],
                        update.sound.as_ref(),
                    )?;
                }
                staged = Some(assets);
            }
            next.state = update.state;
            next.sprites = update.sprites;
            next.poses = update.poses;
            next.camera = update.camera;
            next.sound = update.sound;
            next.checkpoint = update.checkpoint;
            if let Some(id) = update.scene {
                next.scene = id;
                activate(&self.project, &mut next, staged.as_mut().unwrap())?;
            }
            if let Some(assets) = staged {
                self.assets = assets.commit();
            }
        }
        self.frame = next;
        self.surface = surface;
        self.project.discard_transfers();
        Ok(())
    }
}

fn activate(project: &Project, frame: &mut Snapshot, assets: &mut Residency) -> Result<()> {
    let scene = project
        .scenes
        .get(&frame.scene)
        .with_context(|| format!("unknown scene {}", frame.scene))?;
    frame.position = scene.spawn;
    frame.blocked = false;
    frame.yaw = scene.yaw;
    frame.pitch = 0.;
    frame.camera = None;
    frame.target = pick(scene, frame);
    let change = dispatch(project, frame, "enter", &Input::default())?;
    ensure!(
        change.scene.is_none(),
        "enter cannot trigger a nested scene change"
    );
    assets.acquire(project, "scene", &scene.required)?;
    assets.release("stream");
    assets.apply_script(project, scene, &change)?;
    assets.sound(project, scene, change.sound.as_ref())?;
    frame.state = change.state;
    frame.sprites = change.sprites;
    frame.poses = change.poses;
    frame.camera = change.camera;
    frame.sound = change.sound;
    if change.checkpoint.is_some() {
        frame.checkpoint = change.checkpoint;
    }
    Ok(())
}

fn validate_checkpoint(manifest: &Manifest, payload: &Value) -> Result<()> {
    ensure!(
        manifest.save_id.is_some(),
        "checkpoint requires save_id in game.toml"
    );
    ensure!(
        payload.is_object() && serde_json::to_vec(payload)?.len() <= 262144,
        "checkpoint must be an object up to 256 KiB"
    );
    Ok(())
}

fn dispatch(project: &Project, frame: &Snapshot, phase: &str, input: &Input) -> Result<Changes> {
    let scene = &project.scenes[&frame.scene];
    let target = scene
        .entities
        .iter()
        .find(|e| Some(&e.id) == frame.target.as_ref());
    let event = json!({"phase":phase,"tick":frame.tick,"seed":frame.seed,"dt":1./TICK_RATE as f64,
        "data":(phase != "step").then_some(&scene.data),
        "target":target,"input":input,"viewport":frame.viewport,"calendar":frame.calendar});
    let changes = project.scripts[&frame.scene]
        .update(&frame.state, &event)
        .with_context(|| scene.script.clone())?;
    let [width, height] = scene.atlas_size;
    for (id, pose) in &changes.poses {
        ensure!(
            scene.entities.iter().any(|e| e.movable && &e.id == id)
                && pose.iter().all(|&n| (n as f32).is_finite()),
            "{}: invalid pose for {id}",
            scene.script
        );
    }
    if let Some(camera) = changes.camera {
        ensure!(
            camera.iter().all(|&n| (n as f32).is_finite()) && camera[4].abs() < 90.,
            "{}: invalid camera",
            scene.script
        );
    }
    ensure!(changes.sprites.len() <= 4096, "too many sprites");
    for &[x, y, w, h, _, _] in &changes.sprites {
        ensure!(
            x >= 0
                && y >= 0
                && w > 0
                && h > 0
                && x.saturating_add(w) <= width as i32
                && y.saturating_add(h) <= height as i32,
            "{}: sprite outside scene atlas",
            scene.script
        );
    }
    if let Some(id) = &changes.sound {
        ensure!(
            scene.required.contains(id) || scene.streamed.contains(id),
            "undeclared audio asset {id}"
        );
    }
    if let Some(payload) = &changes.checkpoint {
        validate_checkpoint(&project.manifest, payload)?;
    }
    Ok(changes)
}

fn advance(scene: &Scene, frame: &mut Snapshot, input: &Input) {
    if scene.fixed_camera {
        return;
    }
    frame.yaw = (frame.yaw + input.look[0]).rem_euclid(360.);
    frame.pitch = (frame.pitch + input.look[1]).clamp(-89., 89.);
    let (sin, cos) = frame.yaw.to_radians().sin_cos();
    let [x, z] = input.movement;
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
                if entity.components.solid != Some(true)
                    || frame.state["hidden"][&entity.id] == true
                {
                    return false;
                }
                let half = Vec3::from_array(entity.components.bounds.unwrap()) * 0.5;
                // Test the distance between a vertical capsule segment and a static box.
                let delta = (candidate - Vec3::from_array(entity.position)).abs();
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
    let (sin, cos) = yaw.to_radians().sin_cos();
    let (up, flat) = pitch.to_radians().sin_cos();
    Vec3::new(sin * flat, up, -cos * flat)
}

impl Snapshot {
    pub fn view(&self) -> (Vec3, Vec3) {
        match self.camera {
            Some([x, y, z, yaw, pitch]) => (
                Vec3::new(x as f32, y as f32, z as f32),
                view_direction(yaw as f32, pitch as f32),
            ),
            None => (
                Vec3::from_array(self.position) + Vec3::Y * 0.55,
                view_direction(self.yaw, self.pitch),
            ),
        }
    }
}

fn pick(scene: &Scene, frame: &Snapshot) -> Option<String> {
    let (origin, ray) = frame.view();
    let mut closest = 3.0_f32;
    let mut target = None;
    for entity in &scene.entities {
        let Some(size) = entity.components.bounds else {
            continue;
        };
        if frame.state["hidden"][&entity.id] == true {
            continue;
        }
        let half = Vec3::from_array(size) * 0.5;
        let center = Vec3::from_array(entity.position) - origin;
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
