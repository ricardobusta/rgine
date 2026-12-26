//! Fixed-tick joint sampling and bind-pose-relative skinning.
use crate::{Scene, Snapshot, project::valid_id};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) const MAX_SKIN_VERTICES: usize = 8192;
pub(crate) const MAX_JOINTS: usize = 256;
const MAX_KEYS: usize = 16_384;
const MAX_CLIPS: usize = 64;
/// Scripts select a skeleton's own `clip` by this name.
pub(crate) const DEFAULT_CLIP: &str = "default";

fn identity() -> [f32; 4] {
    [0., 0., 0., 1.]
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
    /// The clip that plays until a script selects another one.
    pub clip: Clip,
    /// More clips that scripts can select by name for each skinned entity.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clips: BTreeMap<String, Clip>,
}

impl Skeleton {
    pub(crate) fn find_clip(&self, name: &str) -> Option<&Clip> {
        if name == DEFAULT_CLIP {
            Some(&self.clip)
        } else {
            self.clips.get(name)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub id: String,
    pub parent: Option<String>,
    #[serde(default)]
    pub translation: [f32; 3],
    #[serde(default = "identity")]
    pub rotation: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub duration_ticks: u32,
    #[serde(default, rename = "loop")]
    pub looping: bool,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

impl Clip {
    fn tick(&self, elapsed: u64) -> u32 {
        let duration = u64::from(self.duration_ticks);
        if self.looping {
            (elapsed % duration) as u32
        } else {
            elapsed.min(duration) as u32
        }
    }
}

/// A script's clip selection for one entity.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipPlay {
    /// A name from the skeleton's `clips`, or `default` for its `clip`.
    pub clip: String,
    /// Ticks to blend from the current pose. Zero switches at once.
    #[serde(default)]
    pub blend_ticks: u32,
    /// Clip tick to start at.
    #[serde(default)]
    pub start_tick: u32,
    /// Start again even if this clip is already selected.
    #[serde(default)]
    pub restart: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub joint: String,
    #[serde(default)]
    pub translation: Vec<(u32, [f32; 3])>,
    #[serde(default)]
    pub rotation: Vec<(u32, [f32; 4])>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Skin {
    pub skeleton: String,
    pub weights: Vec<Vec<Influence>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Influence {
    pub joint: String,
    pub weight: f32,
}

/// Validated joint indexes in the same order as the pose palette.
#[derive(Clone, Copy, Debug, Default)]
pub struct VertexWeights {
    indexes: [usize; 4],
    weights: [f32; 4],
}

impl VertexWeights {
    pub fn transform(self, position: [f32; 3], palette: &[Mat4]) -> [f32; 3] {
        let position = Vec3::from_array(position);
        let mut result = Vec3::ZERO;
        for (index, weight) in self.indexes.into_iter().zip(self.weights) {
            if weight > 0. {
                result += palette[index].transform_point3(position) * weight;
            }
        }
        result.to_array()
    }

    /// Blend a direction with the same joint weights as its position.
    pub fn transform_vector(self, vector: [f32; 3], palette: &[Mat4]) -> [f32; 3] {
        let vector = Vec3::from_array(vector);
        let mut result = Vec3::ZERO;
        for (index, weight) in self.indexes.into_iter().zip(self.weights) {
            if weight > 0. {
                result += palette[index].transform_vector3(vector) * weight;
            }
        }
        result.to_array()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Rig {
    order: Vec<usize>,
    pub(crate) parents: Vec<Option<usize>>,
    /// Track indexes in joint order for each clip.
    tracks: BTreeMap<String, Vec<Option<usize>>>,
    inverse_bind: Vec<Mat4>,
    pub(crate) indexes: BTreeMap<String, usize>,
}

fn translation(value: [f32; 3]) -> Result<Vec3> {
    ensure!(
        value.iter().all(|v| v.abs() <= 1.0e6),
        "invalid joint translation"
    );
    Ok(Vec3::from_array(value))
}

fn rotation(value: [f32; 4]) -> Result<Quat> {
    let quat = Quat::from_array(value);
    let length = quat.length_squared();
    ensure!(
        length.is_finite() && length > 1e-12,
        "invalid joint rotation"
    );
    Ok(quat.normalize())
}

pub(crate) fn validate_keys<T>(
    keys: &[(u32, T)],
    duration: u32,
    validate: impl Fn(&T) -> Result<()>,
) -> Result<()> {
    let mut previous = None;
    for (tick, value) in keys {
        ensure!(
            *tick <= duration && previous.is_none_or(|last| last < *tick),
            "joint keys must have strictly increasing ticks within the clip"
        );
        validate(value)?;
        previous = Some(*tick);
    }
    Ok(())
}

impl Rig {
    pub(crate) fn compile(skeleton: &Skeleton) -> Result<Self> {
        let joints = &skeleton.joints;
        ensure!(
            (1..=MAX_JOINTS).contains(&joints.len()),
            "invalid joint count"
        );
        ensure!(skeleton.clips.len() <= MAX_CLIPS, "too many clips");
        let mut indexes = BTreeMap::new();
        for (index, joint) in joints.iter().enumerate() {
            ensure!(
                valid_id(&joint.id) && indexes.insert(joint.id.clone(), index).is_none(),
                "invalid or duplicate joint {}",
                joint.id
            );
        }
        let parents = joints
            .iter()
            .map(|joint| {
                joint
                    .parent
                    .as_ref()
                    .map(|id| {
                        indexes
                            .get(id)
                            .copied()
                            .with_context(|| format!("unknown parent joint {id}"))
                    })
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut order = Vec::with_capacity(joints.len());
        let mut ready = vec![false; joints.len()];
        while order.len() < joints.len() {
            let before = order.len();
            for (i, parent) in parents.iter().enumerate() {
                if !ready[i] && parent.is_none_or(|p| ready[p]) {
                    ready[i] = true;
                    order.push(i);
                }
            }
            ensure!(order.len() > before, "joint hierarchy contains a cycle");
        }
        let mut bind = vec![Mat4::IDENTITY; joints.len()];
        for &i in &order {
            let joint = &joints[i];
            let local = Mat4::from_rotation_translation(
                rotation(joint.rotation)?,
                translation(joint.translation)?,
            );
            bind[i] = parents[i].map_or(local, |p| bind[p] * local);
        }
        let inverse_bind = bind.into_iter().map(|world| world.inverse()).collect();
        let mut tracks = BTreeMap::new();
        let mut key_count = 0;
        let clips = std::iter::once((DEFAULT_CLIP, &skeleton.clip)).chain(
            skeleton
                .clips
                .iter()
                .map(|(name, clip)| (name.as_str(), clip)),
        );
        for (name, clip) in clips {
            ensure!(valid_id(name), "invalid clip name {name:?}");
            key_count += clip
                .tracks
                .iter()
                .map(|t| t.translation.len() + t.rotation.len())
                .sum::<usize>();
            ensure!(key_count <= MAX_KEYS, "animation key limit exceeded");
            let compiled = compile_clip(clip, &indexes).with_context(|| format!("clip {name}"))?;
            ensure!(
                tracks.insert(name.to_owned(), compiled).is_none(),
                "the clip name {DEFAULT_CLIP} is reserved for the skeleton's own clip"
            );
        }
        Ok(Self {
            order,
            parents,
            tracks,
            inverse_bind,
            indexes,
        })
    }

    pub(crate) fn weights(&self, skin: &Skin) -> Result<Vec<VertexWeights>> {
        ensure!(
            !skin.weights.is_empty() && skin.weights.len() <= MAX_SKIN_VERTICES,
            "invalid skin vertex count"
        );
        skin.weights
            .iter()
            .enumerate()
            .map(|(vertex, influences)| {
                ensure!(
                    (1..=4).contains(&influences.len()),
                    "vertex {vertex} requires one to four influences"
                );
                let mut weights = VertexWeights::default();
                let mut sum = 0.;
                for (i, influence) in influences.iter().enumerate() {
                    let joint = self.indexes.get(&influence.joint).with_context(|| {
                        format!("vertex {vertex}: unknown skin joint {}", influence.joint)
                    })?;
                    ensure!(
                        influence.weight > 0.
                            && influence.weight <= 1.
                            && !weights.indexes[..i].contains(joint),
                        "invalid or duplicate weight at vertex {vertex}"
                    );
                    weights.indexes[i] = *joint;
                    weights.weights[i] = influence.weight;
                    sum += influence.weight;
                }
                ensure!(
                    (sum - 1.).abs() <= 0.0001,
                    "weights at vertex {vertex} must sum to one"
                );
                weights.weights.iter_mut().for_each(|weight| *weight /= sum);
                Ok(weights)
            })
            .collect()
    }
}

/// Validate a clip and index its tracks in joint order.
fn compile_clip(clip: &Clip, indexes: &BTreeMap<String, usize>) -> Result<Vec<Option<usize>>> {
    ensure!(
        clip.duration_ticks > 0 && clip.tracks.len() <= indexes.len(),
        "invalid clip duration or track count"
    );
    let mut tracks = vec![None; indexes.len()];
    for (index, track) in clip.tracks.iter().enumerate() {
        let joint = indexes
            .get(&track.joint)
            .with_context(|| format!("unknown animated joint {}", track.joint))?;
        ensure!(
            tracks[*joint].replace(index).is_none(),
            "duplicate track for {}",
            track.joint
        );
        validate_keys(&track.translation, clip.duration_ticks, |v| {
            translation(*v).map(drop)
        })?;
        validate_keys(&track.rotation, clip.duration_ticks, |v| {
            rotation(*v).map(drop)
        })?;
    }
    Ok(tracks)
}

/// Reject selections that the scene cannot play, before any state changes.
pub(crate) fn validate_plays(scene: &Scene, plays: &BTreeMap<String, ClipPlay>) -> Result<()> {
    for (id, play) in plays {
        let skeleton = scene
            .entities
            .iter()
            .find(|entity| &entity.id == id)
            .and_then(|entity| entity.skin.as_ref())
            .map(|skin| &scene.skeletons[&skin.skeleton])
            .with_context(|| format!("unknown skinned entity {id} in animations"))?;
        ensure!(
            !skeleton.clips.is_empty(),
            "the skeleton of {id} declares no clips to select"
        );
        let clip = skeleton
            .find_clip(&play.clip)
            .with_context(|| format!("unknown clip {} for {id}", play.clip))?;
        ensure!(
            play.start_tick <= clip.duration_ticks,
            "start_tick for {id} is past the end of clip {}",
            play.clip
        );
    }
    Ok(())
}

/// A joint's translation and rotation relative to its parent.
type Local = (Vec3, Quat);

fn mix((from, turn): Local, to: Local, weight: f32) -> Local {
    (
        from.lerp(to.0, weight),
        turn.slerp(to.1, weight).normalize(),
    )
}

fn sample_joint(joint: &Joint, track: Option<&Track>, tick: u32) -> Local {
    let translation = track.map_or(joint.translation, |track| {
        sample(&track.translation, tick, joint.translation, |a, b, t| {
            Vec3::from_array(a).lerp(Vec3::from_array(b), t).to_array()
        })
    });
    let rotation = track.map_or(joint.rotation, |track| {
        sample(&track.rotation, tick, joint.rotation, |a, b, t| {
            Quat::from_array(a)
                .normalize()
                .slerp(Quat::from_array(b).normalize(), t)
                .to_array()
        })
    });
    (
        Vec3::from_array(translation),
        Quat::from_array(rotation).normalize(),
    )
}

/// One clip of a rig at a sampled tick.
struct ClipPose<'a> {
    name: &'a str,
    clip: &'a Clip,
    tracks: &'a [Option<usize>],
    tick: u32,
}

impl<'a> ClipPose<'a> {
    fn new(skeleton: &'a Skeleton, rig: &'a Rig, name: &'a str, elapsed: u64) -> Self {
        let clip = skeleton.find_clip(name).expect("validated clip");
        Self {
            name,
            clip,
            tracks: &rig.tracks[name],
            tick: clip.tick(elapsed),
        }
    }

    fn joint(&self, skeleton: &Skeleton, index: usize) -> Local {
        let track = self.tracks[index].map(|track| &self.clip.tracks[track]);
        sample_joint(&skeleton.joints[index], track, self.tick)
    }

    fn foot_weight(&self, chain: &crate::foot_ik::Chain) -> f32 {
        chain.settings.clip_weight(self.name, self.tick)
    }
}

pub(crate) fn sample_weight(keys: &[(u32, f32)], tick: u32) -> f32 {
    sample(keys, tick, 1., |a, b, t| a + (b - a) * t)
}

fn sample<T: Copy>(keys: &[(u32, T)], tick: u32, rest: T, mix: impl Fn(T, T, f32) -> T) -> T {
    let index = keys.partition_point(|(at, _)| *at <= tick);
    let before = index.checked_sub(1).map_or((0, rest), |i| keys[i]);
    match keys.get(index) {
        Some(&(after, value)) => mix(
            before.1,
            value,
            (tick - before.0) as f32 / (after - before.0) as f32,
        ),
        None => before.1,
    }
}

#[derive(Default)]
pub(crate) struct Animation {
    pub(crate) tick: u64,
    /// One pose per skeleton on the scene clock.
    poses: BTreeMap<String, Pose>,
    /// Entities that select their own clips, by entity index.
    actors: BTreeMap<usize, Actor>,
    feet: BTreeMap<usize, FeetPose>,
}

struct Pose {
    tick: Option<u32>,
    world: Vec<Mat4>,
    palette: Vec<Mat4>,
}

/// The clip state and pose of an entity whose skeleton declares `clips`.
struct Actor {
    clip: String,
    elapsed: u64,
    blend: Option<Blend>,
    sampled: Option<(u32, Option<(u32, u32)>)>,
    revision: u64,
    locals: Vec<Local>,
    world: Vec<Mat4>,
    palette: Vec<Mat4>,
    /// Contact weight of each foot chain at the sampled clip ticks.
    feet: Vec<f32>,
}

#[derive(Clone)]
struct Blend {
    from: Source,
    elapsed: u32,
    ticks: u32,
}

/// What a blend starts from. The previous clip keeps playing. A blend that
/// interrupts another one starts from the pose that was on screen.
#[derive(Clone)]
enum Source {
    Clip { name: String, elapsed: u64 },
    Pose { locals: Vec<Local>, feet: Vec<f32> },
}

/// A blend source at its sampled tick.
enum SourcePose<'a> {
    Clip(ClipPose<'a>),
    Pose {
        locals: &'a [Local],
        feet: &'a [f32],
    },
}

impl SourcePose<'_> {
    fn tick(&self) -> u32 {
        match self {
            Self::Clip(clip) => clip.tick,
            Self::Pose { .. } => 0,
        }
    }

    fn joint(&self, skeleton: &Skeleton, index: usize) -> Local {
        match self {
            Self::Clip(clip) => clip.joint(skeleton, index),
            Self::Pose { locals, .. } => locals[index],
        }
    }

    fn foot_weight(&self, index: usize, chain: &crate::foot_ik::Chain) -> f32 {
        match self {
            Self::Clip(clip) => clip.foot_weight(chain),
            Self::Pose { feet, .. } => feet[index],
        }
    }
}

impl Blend {
    fn weight(&self) -> f32 {
        self.elapsed as f32 / self.ticks as f32
    }
}

impl Actor {
    fn new(joints: usize, chains: usize, elapsed: u64) -> Self {
        Self {
            clip: DEFAULT_CLIP.into(),
            elapsed,
            blend: None,
            sampled: None,
            revision: 0,
            locals: vec![(Vec3::ZERO, Quat::IDENTITY); joints],
            world: vec![Mat4::IDENTITY; joints],
            palette: vec![Mat4::IDENTITY; joints],
            feet: vec![1.; chains],
        }
    }

    fn advance(&mut self) {
        self.elapsed += 1;
        if let Some(blend) = &mut self.blend {
            blend.elapsed += 1;
            if let Source::Clip { elapsed, .. } = &mut blend.from {
                *elapsed += 1;
            }
            if blend.elapsed >= blend.ticks {
                self.blend = None;
            }
        }
    }

    fn play(&mut self, play: &ClipPlay) {
        if play.clip == self.clip && !play.restart {
            return;
        }
        let name = std::mem::replace(&mut self.clip, play.clip.clone());
        let elapsed = std::mem::replace(&mut self.elapsed, play.start_tick.into());
        let interrupted = self.blend.take().is_some();
        if play.blend_ticks > 0 {
            let from = if interrupted {
                Source::Pose {
                    locals: self.locals.clone(),
                    feet: self.feet.clone(),
                }
            } else {
                Source::Clip { name, elapsed }
            };
            self.blend = Some(Blend {
                from,
                elapsed: 0,
                ticks: play.blend_ticks,
            });
        }
        self.sampled = None;
    }

    /// Keep the selection across a reload where the new scene still has it.
    fn restore(&mut self, old: &Self, skeleton: &Skeleton, same_rig: bool) {
        if skeleton.find_clip(&old.clip).is_none() {
            return;
        }
        self.clip.clone_from(&old.clip);
        self.elapsed = old.elapsed;
        self.blend = old.blend.clone().filter(|blend| match &blend.from {
            Source::Clip { name, .. } => skeleton.find_clip(name).is_some(),
            Source::Pose { feet, .. } => same_rig && feet.len() == self.feet.len(),
        });
        self.sampled = None;
    }

    fn sample(&mut self, entity: &crate::Entity, skeleton: &Skeleton, rig: &Rig) {
        let target = ClipPose::new(skeleton, rig, &self.clip, self.elapsed);
        let source = self.blend.as_ref().map(|blend| {
            let from = match &blend.from {
                Source::Clip { name, elapsed } => {
                    SourcePose::Clip(ClipPose::new(skeleton, rig, name, *elapsed))
                }
                Source::Pose { locals, feet } => SourcePose::Pose { locals, feet },
            };
            (from, blend.elapsed, blend.weight())
        });
        let key = (
            target.tick,
            source
                .as_ref()
                .map(|(from, elapsed, _)| (*elapsed, from.tick())),
        );
        if self.sampled == Some(key) {
            return;
        }
        self.sampled = Some(key);
        self.revision = self.revision.wrapping_add(1);
        for &i in &rig.order {
            let mut local = target.joint(skeleton, i);
            if let Some((from, _, weight)) = &source {
                local = mix(from.joint(skeleton, i), local, *weight);
            }
            self.locals[i] = local;
            let local = Mat4::from_rotation_translation(local.1, local.0);
            let world = rig.parents[i].map_or(local, |parent| self.world[parent] * local);
            self.world[i] = world;
            self.palette[i] = world * rig.inverse_bind[i];
        }
        for (i, chain) in entity.foot_chains.iter().enumerate() {
            let mut weight = target.foot_weight(chain);
            if let Some((from, _, blend)) = &source {
                let from = from.foot_weight(i, chain);
                weight = from + (weight - from) * blend;
            }
            self.feet[i] = weight;
        }
    }

    fn report(&self, skeleton: &Skeleton) -> Value {
        let clip = skeleton.find_clip(&self.clip).expect("validated clip");
        json!({
            "clip":self.clip, "tick":clip.tick(self.elapsed),
            "finished":!clip.looping && self.elapsed >= u64::from(clip.duration_ticks),
            "weight":self.blend.as_ref().map_or(1., Blend::weight),
        })
    }
}

struct FeetPose {
    sampled: Option<(u64, Mat4)>,
    revision: u64,
    world: Vec<Mat4>,
    locals: Vec<Mat4>,
    palette: Vec<Mat4>,
    contacts: Vec<(bool, bool)>,
}

impl Animation {
    pub(crate) fn new(scene: &Scene, tick: u64) -> Self {
        let poses = scene
            .skeletons
            .iter()
            .map(|(id, rig)| {
                let count = rig.joints.len();
                (
                    id.clone(),
                    Pose {
                        tick: None,
                        world: vec![Mat4::IDENTITY; count],
                        palette: vec![Mat4::IDENTITY; count],
                    },
                )
            })
            .collect();
        let actors = scene
            .entities
            .iter()
            .enumerate()
            .filter_map(|(index, entity)| {
                let skeleton = &scene.skeletons[&entity.skin.as_ref()?.skeleton];
                (!skeleton.clips.is_empty()).then(|| {
                    let chains = entity.foot_chains.len();
                    (index, Actor::new(skeleton.joints.len(), chains, tick))
                })
            })
            .collect();
        let feet = scene
            .entities
            .iter()
            .enumerate()
            .filter(|(_, entity)| {
                entity
                    .foot_chains
                    .iter()
                    .any(|chain| chain.settings.weight > 0.)
            })
            .map(|(index, entity)| {
                let count = scene.skeletons
                    [&entity.skin.as_ref().expect("validated skin").skeleton]
                    .joints
                    .len();
                (
                    index,
                    FeetPose {
                        sampled: None,
                        revision: 0,
                        world: vec![Mat4::IDENTITY; count],
                        locals: vec![Mat4::IDENTITY; count],
                        palette: vec![Mat4::IDENTITY; count],
                        contacts: vec![(false, false); entity.foot_chains.len()],
                    },
                )
            })
            .collect();
        let mut state = Self {
            tick,
            poses,
            actors,
            feet,
        };
        state.sample(scene);
        state
    }

    /// Rebuild for edited scene files. Entities keep a clip that still exists.
    pub(crate) fn reloaded(&self, old: &Scene, scene: &Scene) -> Self {
        let mut state = Self::new(scene, self.tick);
        for (&index, actor) in &mut state.actors {
            let entity = &scene.entities[index];
            let Some((previous, saved)) = self
                .actors
                .iter()
                .map(|(&index, saved)| (&old.entities[index], saved))
                .find(|(previous, _)| previous.id == entity.id)
            else {
                continue;
            };
            let skeleton =
                &scene.skeletons[&entity.skin.as_ref().expect("validated skin").skeleton];
            let before = &old.skeletons[&previous.skin.as_ref().expect("validated skin").skeleton];
            let ids = |skeleton: &Skeleton| -> Vec<String> {
                skeleton.joints.iter().map(|j| j.id.clone()).collect()
            };
            actor.restore(saved, skeleton, ids(before) == ids(skeleton));
        }
        state.sample(scene);
        state
    }

    pub(crate) fn advance(&mut self, scene: &Scene) {
        self.tick += 1;
        self.actors.values_mut().for_each(Actor::advance);
        self.sample(scene);
    }

    /// Apply selections that passed `validate_plays`. A clip shows its start
    /// tick, or the first tick of its blend, in the same frame.
    pub(crate) fn play(&mut self, scene: &Scene, plays: &BTreeMap<String, ClipPlay>) {
        if plays.is_empty() {
            return;
        }
        for (&index, actor) in &mut self.actors {
            if let Some(play) = plays.get(&scene.entities[index].id) {
                actor.play(play);
            }
        }
        self.sample(scene);
    }

    pub(crate) fn sample(&mut self, scene: &Scene) {
        for (id, pose) in &mut self.poses {
            let skeleton = &scene.skeletons[id];
            let rig = &scene.rigs[id];
            let clip = &skeleton.clip;
            let tracks = &rig.tracks[DEFAULT_CLIP];
            let tick = clip.tick(self.tick);
            if pose.tick == Some(tick) {
                continue;
            }
            pose.tick = Some(tick);
            for &i in &rig.order {
                let joint = &skeleton.joints[i];
                let track = tracks[i].map(|index| &clip.tracks[index]);
                let (translation, rotation) = sample_joint(joint, track, tick);
                let local = Mat4::from_rotation_translation(rotation, translation);
                let world = rig.parents[i].map_or(local, |parent| pose.world[parent] * local);
                pose.world[i] = world;
                pose.palette[i] = world * rig.inverse_bind[i];
            }
        }
        for (&index, actor) in &mut self.actors {
            let entity = &scene.entities[index];
            let id = &entity.skin.as_ref().expect("validated skin").skeleton;
            actor.sample(entity, &scene.skeletons[id], &scene.rigs[id]);
        }
    }

    pub(crate) fn palette(&self, id: &str) -> Option<(u32, &[Mat4])> {
        self.poses
            .get(id)
            .map(|pose| (pose.tick.expect("sampled pose"), pose.palette.as_slice()))
    }

    /// The palette of an entity with its own pose, and its change key.
    pub(crate) fn entity_palette(&self, entity: usize) -> Option<(u64, &[Mat4])> {
        if let Some(feet) = self.feet.get(&entity) {
            return Some((feet.revision, &feet.palette));
        }
        self.actors
            .get(&entity)
            .map(|actor| (actor.revision, actor.palette.as_slice()))
    }

    pub(crate) fn place_feet(
        &mut self,
        scene: &Scene,
        frame: &Snapshot,
        ground: impl Fn([f32; 3], f32) -> Option<f32>,
    ) {
        for (&index, pose) in &mut self.feet {
            let entity = &scene.entities[index];
            let id = &entity.skin.as_ref().expect("validated skin").skeleton;
            let rig = &scene.rigs[id];
            let actor = self.actors.get(&index);
            let shared = &self.poses[id];
            let tick = shared.tick.expect("sampled pose");
            let (key, base) = actor.map_or((u64::from(tick), &shared.world), |actor| {
                (actor.revision, &actor.world)
            });
            let transform = actor_transform(frame, entity);
            if pose.sampled == Some((key, transform)) {
                continue;
            }
            pose.sampled = Some((key, transform));
            let inverse = transform.inverse();
            let mut solved = false;
            for &i in &rig.order {
                pose.locals[i] =
                    rig.parents[i].map_or(base[i], |parent| base[parent].inverse() * base[i]);
            }
            for (i, (chain, contact)) in entity
                .foot_chains
                .iter()
                .zip(&mut pose.contacts)
                .enumerate()
            {
                *contact = (false, false);
                let settings = &chain.settings;
                let weight = settings.weight
                    * actor.map_or_else(
                        || settings.clip_weight(DEFAULT_CLIP, tick),
                        |actor| actor.feet[i],
                    );
                if weight == 0. {
                    continue;
                }
                let foot = transform.transform_point3(base[chain.joints[2]].w_axis.truncate());
                let origin = foot + Vec3::Y * settings.probe_above;
                if let Some(y) = ground(
                    origin.to_array(),
                    settings.probe_above + settings.probe_below,
                ) {
                    let target = Vec3::new(foot.x, y + settings.sole_offset, foot.z);
                    let target = inverse.transform_point3(foot.lerp(target, weight));
                    if let Some(clamped) =
                        crate::foot_ik::solve(chain, rig, base, &mut pose.locals, target)
                    {
                        *contact = (true, clamped);
                        solved = true;
                    }
                }
            }
            let mut changed = false;
            for &i in &rig.order {
                let local = pose.locals[i];
                let world = if solved {
                    rig.parents[i].map_or(local, |parent| pose.world[parent] * local)
                } else {
                    base[i]
                };
                pose.world[i] = world;
                let palette = world * rig.inverse_bind[i];
                changed |= pose.palette[i] != palette;
                pose.palette[i] = palette;
            }
            pose.revision = pose.revision.wrapping_add(u64::from(changed));
        }
    }

    pub(crate) fn feet_report(&self, scene: &Scene, frame: &Snapshot) -> Option<Value> {
        (!self.feet.is_empty()).then(|| {
            Value::Object(
                self.feet
                    .iter()
                    .map(|(&index, pose)| {
                        let entity = &scene.entities[index];
                        let transform = actor_transform(frame, entity);
                        let contacts = entity
                            .foot_chains
                            .iter()
                            .zip(&pose.contacts)
                            .filter(|(chain, _)| chain.settings.weight > 0.)
                            .map(|(chain, &(grounded, clamped))| {
                                let [hip, knee, foot] = chain.joints.map(|index| {
                                    transform
                                        .transform_point3(pose.world[index].w_axis.truncate())
                                        .to_array()
                                });
                                (
                                    chain.settings.id.clone(),
                                    json!({"hip":hip, "knee":knee, "foot":foot,
                        "grounded":grounded, "clamped":clamped}),
                                )
                            })
                            .collect();
                        (entity.id.clone(), Value::Object(contacts))
                    })
                    .collect(),
            )
        })
    }

    /// Selected clips by entity ID, as scripts read them.
    pub(crate) fn actors_event(&self, scene: &Scene) -> Value {
        self.actors_report(scene, |_, _| {})
    }

    /// Selected clips with joint positions in rig space, for snapshots.
    pub(crate) fn actors_snapshot(&self, scene: &Scene) -> Option<Value> {
        (!self.actors.is_empty()).then(|| {
            self.actors_report(scene, |report, (skeleton, actor)| {
                report["joints"] = joint_positions(skeleton, &actor.world);
            })
        })
    }

    fn actors_report(
        &self,
        scene: &Scene,
        extend: impl Fn(&mut Value, (&Skeleton, &Actor)),
    ) -> Value {
        self.actors
            .iter()
            .map(|(&index, actor)| {
                let entity = &scene.entities[index];
                let id = &entity.skin.as_ref().expect("validated skin").skeleton;
                let skeleton = &scene.skeletons[id];
                let mut report = actor.report(skeleton);
                extend(&mut report, (skeleton, actor));
                (entity.id.clone(), report)
            })
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    pub(crate) fn report(&self, scene: &Scene) -> Option<Value> {
        (!self.poses.is_empty()).then(|| {
            let rigs = self
                .poses
                .iter()
                .map(|(id, pose)| {
                    let joints = joint_positions(&scene.skeletons[id], &pose.world);
                    (id.clone(), json!({"tick":pose.tick, "joints":joints}))
                })
                .collect::<serde_json::Map<_, _>>();
            Value::Object(rigs)
        })
    }
}

fn joint_positions(skeleton: &Skeleton, world: &[Mat4]) -> Value {
    skeleton
        .joints
        .iter()
        .zip(world)
        .map(|(joint, world)| {
            (
                joint.id.clone(),
                json!({"worldPosition":world.w_axis.truncate().to_array()}),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn actor_transform(frame: &Snapshot, entity: &crate::Entity) -> Mat4 {
    let ([x, y, z], yaw) = frame.actor_pose(entity);
    // Match the renderer's positive yaw from +X towards +Z.
    Mat4::from_rotation_translation(Quat::from_rotation_y(-yaw.to_radians()), Vec3::new(x, y, z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_pose_is_identity_and_parent_rotation_propagates_with_blended_weights() -> Result<()> {
        let mut skeleton: Skeleton = serde_json::from_value(json!({
            "joints":[{"id":"tip", "parent":"root", "translation":[0,1,0]}, {"id":"root"}],
            "clip":{"duration_ticks":20, "tracks":[{"joint":"root",
                "rotation":[[0,[0,0,0,1]], [20,[0,0,1,0]]]
            }]}
        }))?;
        let rig = Rig::compile(&skeleton)?;
        let weights = rig.weights(&serde_json::from_value(json!({
            "skeleton":"arm","weights":[[{"joint":"tip","weight":0.5},{"joint":"root","weight":0.5}]]
        }))?)?;
        let mut scene: Scene =
            serde_json::from_value(json!({"version":1,"id":"test","script":"test.rhai"}))?;
        scene.skeletons.insert("arm".into(), skeleton.clone());
        scene.rigs.insert("arm".into(), rig);
        let mut animation = Animation::new(&scene, 0);
        let point = [0., 2., 0.];
        assert_eq!(
            weights[0].transform(point, animation.palette("arm").unwrap().1),
            point
        );
        animation.tick = 10;
        animation.sample(&scene);
        let bent =
            Vec3::from_array(weights[0].transform(point, animation.palette("arm").unwrap().1));
        assert!(bent.abs_diff_eq(Vec3::new(-2., 0., 0.), 0.00001), "{bent}");
        animation.tick = 200;
        animation.sample(&scene);
        assert_eq!(animation.palette("arm").unwrap().0, 20);
        skeleton.clip.tracks[0].rotation[1].0 = 0;
        assert!(Rig::compile(&skeleton).is_err());
        Ok(())
    }
}
