use crate::Asset;
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) const PITCH_RANGE: std::ops::RangeInclusive<f32> = 0.25..=4.0;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioCue {
    pub clips: Vec<String>,
    #[serde(default = "unity_range")]
    pub volume: [f32; 2],
    #[serde(default = "unity_range")]
    pub pitch: [f32; 2],
}

fn unity_range() -> [f32; 2] {
    [1.0; 2]
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SoundPlayback {
    pub gain: f32,
    pub pitch: f32,
}

impl AudioCue {
    pub(crate) fn validate(&self, id: &str, assets: &BTreeMap<String, Asset>) -> Result<()> {
        ensure!(
            !assets.contains_key(id),
            "audio cue {id} conflicts with an asset ID"
        );
        ensure!(
            (1..=32).contains(&self.clips.len()),
            "audio cue {id} requires 1 to 32 clips"
        );
        let mut seen = BTreeSet::new();
        for clip in &self.clips {
            ensure!(seen.insert(clip), "audio cue {id} repeats clip {clip}");
            ensure!(
                assets.get(clip).is_some_and(|asset| Path::new(&asset.path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))),
                "audio cue {id} requires a WAV asset for clip {clip}"
            );
        }
        let [min, max] = self.volume;
        ensure!(
            (0.0..=4.0).contains(&min) && (min..=4.0).contains(&max),
            "audio cue {id} has an invalid volume range"
        );
        let [min, max] = self.pitch;
        ensure!(
            PITCH_RANGE.contains(&min) && PITCH_RANGE.contains(&max) && min <= max,
            "audio cue {id} has an invalid pitch range"
        );
        Ok(())
    }

    pub(crate) fn sample(
        &self,
        scene: &str,
        id: &str,
        phase: &str,
        seed: u32,
        tick: u64,
    ) -> (String, SoundPlayback) {
        let mut hash = blake3::Hasher::new();
        hash.update(&seed.to_le_bytes());
        hash.update(&tick.to_le_bytes());
        for key in [scene, id, phase] {
            hash.update(key.as_bytes());
            hash.update(&[0]);
        }
        let hash = hash.finalize();
        let sample = |offset| {
            let bytes = &hash.as_bytes()[offset..offset + 4];
            u32::from_le_bytes(bytes.try_into().unwrap())
        };
        // Use the upper bits of the product to map the draw to a clip index.
        let index = ((u64::from(sample(0)) * self.clips.len() as u64) >> 32) as usize;
        let range = |[min, max]: [f32; 2], draw| {
            let t = f64::from(draw) / f64::from(u32::MAX);
            (f64::from(min) + (f64::from(max) - f64::from(min)) * t) as f32
        };
        (
            self.clips[index].clone(),
            SoundPlayback {
                gain: range(self.volume, sample(4)),
                pitch: range(self.pitch, sample(8)),
            },
        )
    }
}
