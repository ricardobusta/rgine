use crate::{TICK_RATE, pcm};
use anyhow::{Context, Result, ensure};
use glam::{DVec3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MAX_VOICES: usize = 32;
const MAX_CLIP_SECONDS: u64 = 5;
const MAX_BUFFER_TICKS: u64 = 16 * TICK_RATE as u64;

fn default_gain() -> f32 {
    1.
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpatialSound {
    pub asset: String,
    pub position: [f32; 3],
    #[serde(default = "default_gain")]
    pub gain: f32,
}

impl SpatialSound {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.position.iter().all(|v| v.is_finite()),
            "invalid spatial sound position"
        );
        ensure!(
            (0. ..=4.).contains(&self.gain),
            "invalid spatial sound gain"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpatialVoice {
    pub id: u64,
    pub asset: String,
    pub position: [f32; 3],
    pub expires_tick: u64,
    pub pan: f32,
    pub gain: f32,
    pub left_gain: f32,
    pub right_gain: f32,
    #[serde(skip)]
    source_gain: f32,
}

#[derive(Clone, Default, Serialize)]
pub(crate) struct SpatialAudio {
    pub(crate) voices: Vec<SpatialVoice>,
}

pub(crate) fn stereo_gains(gain: f32, pan: f32) -> [f32; 2] {
    [
        gain * ((1. - pan) * 0.5).sqrt(),
        gain * ((1. + pan) * 0.5).sqrt(),
    ]
}

impl SpatialAudio {
    pub(crate) fn start(&mut self, cue: SpatialSound, tick: u64, wav: Option<&[u8]>) -> Result<()> {
        let wav = wav.context("missing spatial sound payload")?;
        let clip = pcm::parse_wav(wav, pcm::MAX_WAV_FRAMES)
            .with_context(|| format!("spatial sound {}", cue.asset))?;
        ensure!(
            clip.frames as u64 <= u64::from(clip.rate) * MAX_CLIP_SECONDS,
            "spatial sound {} exceeds the five-second clip limit",
            cue.asset
        );
        let ticks = (clip.frames as u64 * u64::from(TICK_RATE)).div_ceil(u64::from(clip.rate));
        self.voices.retain(|voice| voice.expires_tick > tick);
        let mut buffered = self
            .voices
            .iter()
            .map(|voice| voice.expires_tick - voice.id)
            .sum::<u64>();
        while self.voices.len() >= MAX_VOICES || buffered + ticks > MAX_BUFFER_TICKS {
            buffered -= self.voices[0].expires_tick - self.voices[0].id;
            self.voices.remove(0);
        }
        self.voices.push(SpatialVoice {
            id: tick,
            asset: cue.asset,
            position: cue.position,
            expires_tick: tick.saturating_add(ticks),
            pan: 0.,
            gain: 0.,
            left_gain: 0.,
            right_gain: 0.,
            source_gain: cue.gain,
        });
        Ok(())
    }

    pub(crate) fn update(&mut self, tick: u64, listener: Vec3, yaw: f32) {
        self.voices.retain(|voice| voice.expires_tick > tick);
        let (sin, cos) = libm::sincos(f64::from(yaw).to_radians());
        let right = DVec3::new(cos, 0., sin);
        for voice in &mut self.voices {
            let delta = Vec3::from_array(voice.position).as_dvec3() - listener.as_dvec3();
            let distance = delta.length();
            voice.pan = if distance > 0. {
                (right.dot(delta) / distance).clamp(-1., 1.) as f32
            } else {
                0.
            };
            voice.gain = (f64::from(voice.source_gain) / distance.max(1.)) as f32;
            [voice.left_gain, voice.right_gain] = stereo_gains(voice.gain, voice.pan);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.voices.clear();
    }
}
