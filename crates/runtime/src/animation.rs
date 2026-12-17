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

fn identity() -> [f32; 4] {
    [0., 0., 0., 1.]
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
    pub clip: Clip,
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
}

#[derive(Clone, Debug)]
pub(crate) struct Rig {
    order: Vec<usize>,
    pub(crate) parents: Vec<Option<usize>>,
    tracks: Vec<Option<usize>>,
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
        let clip = &skeleton.clip;
        ensure!(
            (1..=MAX_JOINTS).contains(&joints.len()),
            "invalid joint count"
        );
        ensure!(
            clip.duration_ticks > 0 && clip.tracks.len() <= joints.len(),
            "invalid clip duration or track count"
        );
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
        let mut tracks = vec![None; joints.len()];
        let key_count: usize = clip
            .tracks
            .iter()
            .map(|t| t.translation.len() + t.rotation.len())
            .sum();
        ensure!(key_count <= MAX_KEYS, "animation key limit exceeded");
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
    poses: BTreeMap<String, Pose>,
    feet: BTreeMap<usize, FeetPose>,
}

struct Pose {
    tick: Option<u32>,
    world: Vec<Mat4>,
    palette: Vec<Mat4>,
}

struct FeetPose {
    sampled: Option<(u32, Mat4)>,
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
        let mut state = Self { tick, poses, feet };
        state.sample(scene);
        state
    }

    pub(crate) fn sample(&mut self, scene: &Scene) {
        for (id, pose) in &mut self.poses {
            let skeleton = &scene.skeletons[id];
            let rig = &scene.rigs[id];
            let clip = &skeleton.clip;
            let duration = u64::from(clip.duration_ticks);
            let tick = if clip.looping {
                self.tick % duration
            } else {
                self.tick.min(duration)
            } as u32;
            if pose.tick == Some(tick) {
                continue;
            }
            pose.tick = Some(tick);
            for &i in &rig.order {
                let joint = &skeleton.joints[i];
                let track = rig.tracks[i].map(|index| &clip.tracks[index]);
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
                let local = Mat4::from_rotation_translation(
                    Quat::from_array(rotation).normalize(),
                    Vec3::from_array(translation),
                );
                let world = rig.parents[i].map_or(local, |parent| pose.world[parent] * local);
                pose.world[i] = world;
                pose.palette[i] = world * rig.inverse_bind[i];
            }
        }
    }

    pub(crate) fn palette(&self, id: &str) -> Option<(u32, &[Mat4])> {
        self.poses
            .get(id)
            .map(|pose| (pose.tick.expect("sampled pose"), pose.palette.as_slice()))
    }

    pub(crate) fn feet_palette(&self, entity: usize) -> Option<(u64, &[Mat4])> {
        self.feet
            .get(&entity)
            .map(|feet| (feet.revision, feet.palette.as_slice()))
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
            let sampled = &self.poses[id];
            let tick = sampled.tick.expect("sampled pose");
            let base = &sampled.world;
            let transform = actor_transform(frame, entity);
            if pose.sampled == Some((tick, transform)) {
                continue;
            }
            pose.sampled = Some((tick, transform));
            let inverse = transform.inverse();
            let mut solved = false;
            for &i in &rig.order {
                pose.locals[i] =
                    rig.parents[i].map_or(base[i], |parent| base[parent].inverse() * base[i]);
            }
            for (chain, contact) in entity.foot_chains.iter().zip(&mut pose.contacts) {
                *contact = (false, false);
                let settings = &chain.settings;
                let weight = settings.weight
                    * sample(&settings.weight_keys, tick, 1., |a, b, t| a + (b - a) * t);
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

    pub(crate) fn report(&self, scene: &Scene) -> Option<Value> {
        (!self.poses.is_empty()).then(|| {
            let rigs = self
                .poses
                .iter()
                .map(|(id, pose)| {
                    let joints = scene.skeletons[id]
                        .joints
                        .iter()
                        .zip(&pose.world)
                        .map(|(joint, world)| {
                            (
                                joint.id.clone(),
                                json!({"worldPosition":world.w_axis.truncate().to_array()}),
                            )
                        })
                        .collect::<serde_json::Map<_, _>>();
                    (id.clone(), json!({"tick":pose.tick, "joints":joints}))
                })
                .collect::<serde_json::Map<_, _>>();
            Value::Object(rigs)
        })
    }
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
