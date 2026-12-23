//! Two-bone placement against bounded downward ground probes.
use crate::animation::{DEFAULT_CLIP, Rig, sample_weight};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FootIk {
    pub id: String,
    pub hip: String,
    pub knee: String,
    pub foot: String,
    pub pole: [f32; 3],
    pub probe_above: f32,
    pub probe_below: f32,
    #[serde(default)]
    pub sole_offset: f32,
    #[serde(default = "full_weight")]
    pub weight: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weight_keys: Vec<(u32, f32)>,
    /// The same as `weight_keys` for the skeleton's named `clips`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clip_weight_keys: BTreeMap<String, Vec<(u32, f32)>>,
}

impl FootIk {
    /// Contact weight from the keys of one clip. A clip without keys gives 1.
    pub(crate) fn clip_weight(&self, clip: &str, tick: u32) -> f32 {
        let keys = if clip == DEFAULT_CLIP {
            Some(&self.weight_keys)
        } else {
            self.clip_weight_keys.get(clip)
        };
        keys.map_or(1., |keys| sample_weight(keys, tick))
    }
}

fn full_weight() -> f32 {
    1.
}

#[derive(Clone, Debug)]
pub(crate) struct Chain {
    pub joints: [usize; 3],
    pub settings: FootIk,
}

pub(crate) fn compile(
    configs: &[FootIk],
    rig: &Rig,
    skeleton: &crate::Skeleton,
) -> Result<Vec<Chain>> {
    ensure!(
        configs.len() <= 8,
        "foot IK supports up to eight chains per character"
    );
    let mut ids = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut chains = Vec::new();
    for settings in configs {
        ensure!(
            crate::project::valid_id(&settings.id) && ids.insert(&settings.id),
            "invalid or duplicate foot IK chain {}",
            settings.id
        );
        let index = |name: &str| {
            rig.indexes
                .get(name)
                .copied()
                .with_context(|| format!("unknown foot IK joint {name}"))
        };
        let joints = [
            index(&settings.hip)?,
            index(&settings.knee)?,
            index(&settings.foot)?,
        ];
        ensure!(
            rig.parents[joints[1]] == Some(joints[0]) && rig.parents[joints[2]] == Some(joints[1]),
            "foot IK requires a direct hip, knee and foot chain"
        );
        ensure!(
            joints.into_iter().all(|joint| used.insert(joint)),
            "foot IK chains overlap"
        );
        ensure!(
            joints[1..].iter().all(
                |&joint| Vec3::from_array(skeleton.joints[joint].translation).length() > 0.0001
            ),
            "foot IK requires nonzero rest segment lengths"
        );
        ensure!(
            Vec3::from_array(settings.pole).try_normalize().is_some(),
            "invalid foot IK pole"
        );
        ensure!(
            [
                settings.probe_above,
                settings.probe_below,
                settings.sole_offset
            ]
            .iter()
            .all(|value| (0.0..=64.0).contains(value))
                && settings.probe_above + settings.probe_below > 0.0,
            "invalid foot IK probe or sole offset"
        );
        ensure!(
            (0.0..=1.0).contains(&settings.weight),
            "invalid foot IK weight"
        );
        let validate = |keys: &[(u32, f32)], duration| {
            ensure!(keys.len() <= 256, "too many foot IK weight keys");
            crate::animation::validate_keys(keys, duration, |weight| {
                ensure!((0.0..=1.0).contains(weight), "invalid foot IK key weight");
                Ok(())
            })
        };
        validate(&settings.weight_keys, skeleton.clip.duration_ticks)?;
        for (name, keys) in &settings.clip_weight_keys {
            let clip = skeleton
                .clips
                .get(name)
                .with_context(|| format!("unknown foot IK clip {name}"))?;
            validate(keys, clip.duration_ticks)?;
        }
        chains.push(Chain {
            joints,
            settings: settings.clone(),
        });
    }
    for chain in &chains {
        let mut parent = rig.parents[chain.joints[0]];
        while let Some(joint) = parent {
            ensure!(
                !used.contains(&joint),
                "foot IK chains overlap through the hierarchy"
            );
            parent = rig.parents[joint];
        }
    }
    Ok(chains)
}

/// Update the three local rotations. Keeping their translations preserves the
/// sampled segment lengths. The ankle retains the clip's original orientation.
pub(crate) fn solve(
    chain: &Chain,
    rig: &Rig,
    base: &[Mat4],
    locals: &mut [Mat4],
    target: Vec3,
) -> Option<bool> {
    let [hip, knee, foot] = chain.joints;
    let [h, k, f] = chain.joints.map(|index| base[index].w_axis.truncate());
    let upper = k - h;
    let lower = f - k;
    let a = upper.length();
    let b = lower.length();
    let min = (a - b).abs() + 0.00001;
    let max = a + b - 0.00001;
    if !max.is_finite() || min >= max || a <= 0.0001 || b <= 0.0001 {
        return None;
    }
    let offset = target - h;
    let reach = offset.length();
    if !reach.is_finite() {
        return None;
    }
    let direction = offset
        .try_normalize()
        .or_else(|| (f - h).try_normalize())
        .unwrap_or(Vec3::NEG_Y);
    let distance = reach.clamp(min, max);
    let pole = Vec3::from_array(chain.settings.pole);
    let orthogonal = |v: Vec3| (v - direction * v.dot(direction)).try_normalize();
    let bend = orthogonal(pole)
        .or_else(|| orthogonal(upper))
        .unwrap_or_else(|| direction.any_orthonormal_vector());
    let along = ((a * a - b * b + distance * distance) / (2. * distance)).clamp(-a, a);
    let new_upper = direction * along + bend * (a * a - along * along).max(0.).sqrt();
    let new_lower = direction * distance - new_upper;
    let hip_turn = Quat::from_rotation_arc(upper / a, new_upper.normalize());
    let knee_turn =
        Quat::from_rotation_arc((hip_turn * (lower / b)).normalize(), new_lower.normalize());
    let rotation = |index: usize| base[index].to_scale_rotation_translation().1;
    let hip_world = (hip_turn * rotation(hip)).normalize();
    let knee_world = (knee_turn * hip_turn * rotation(knee)).normalize();
    let hip_parent = rig.parents[hip].map_or(Quat::IDENTITY, rotation);
    for (index, local_rotation) in [
        (hip, hip_parent.conjugate() * hip_world),
        (knee, hip_world.conjugate() * knee_world),
        (foot, knee_world.conjugate() * rotation(foot)),
    ] {
        locals[index] = Mat4::from_rotation_translation(
            local_rotation.normalize(),
            locals[index].w_axis.truncate(),
        );
    }
    Some(reach < min || reach > max)
}
