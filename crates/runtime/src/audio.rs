//! Device-independent native PCM mixing. Decode and enqueue away from the
//! output callback, then fill caller-owned interleaved stereo blocks.
use anyhow::{Context, Result, ensure};
use std::f32::consts::FRAC_PI_2;

#[derive(Clone)]
struct Voice {
    samples: Vec<[f32; 2]>,
    cursor: f64,
    step: f64,
    left: f32,
    right: f32,
}

/// A bounded, allocation-free stereo mixer for native output callbacks.
pub struct AudioMixer {
    rate: u32,
    max_voices: usize,
    max_frames_per_voice: usize,
    max_decoded_bytes: usize,
    voices: Vec<Voice>,
}

impl AudioMixer {
    /// PCM samples are limited to ten minutes at 384 kHz and 128 MiB total.
    pub fn new(output_rate: u32, max_voices: usize) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&output_rate),
            "unsupported output rate"
        );
        ensure!(
            (1..=256).contains(&max_voices),
            "voice limit must be in [1,256]"
        );
        Ok(Self {
            rate: output_rate,
            max_voices,
            max_frames_per_voice: 384_000 * 60 * 10,
            max_decoded_bytes: 128 * 1024 * 1024,
            voices: Vec::with_capacity(max_voices),
        })
    }

    /// Decode PCM WAV and queue it. Full voice capacity rejects the new voice.
    /// Pan ranges from -1 (left) to 1 (right), with equal-power gains.
    pub fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        ensure!(
            self.voices.len() < self.max_voices,
            "audio voice limit reached"
        );
        ensure!(
            gain.is_finite() && (0.0..=4.0).contains(&gain),
            "invalid audio gain"
        );
        ensure!(
            pan.is_finite() && (-1.0..=1.0).contains(&pan),
            "invalid audio pan"
        );
        let (rate, samples) = decode_wav(bytes, self.max_frames_per_voice)?;
        let resident = self
            .voices
            .iter()
            .map(|voice| voice.samples.len() * 8)
            .sum::<usize>();
        ensure!(
            resident.saturating_add(samples.len() * 8) <= self.max_decoded_bytes,
            "audio memory limit reached"
        );
        let angle = (pan + 1.0) * FRAC_PI_2 * 0.5;
        self.voices.push(Voice {
            samples,
            cursor: 0.0,
            step: f64::from(rate) / f64::from(self.rate),
            left: gain * angle.cos(),
            right: gain * angle.sin(),
        });
        Ok(())
    }

    /// Mix one interleaved stereo block. This method does not allocate.
    pub fn render(&mut self, output: &mut [[f32; 2]]) {
        output.fill([0.0; 2]);
        for voice in &mut self.voices {
            for frame in output.iter_mut() {
                let index = voice.cursor as usize;
                if index >= voice.samples.len() {
                    break;
                }
                let next = (index + 1).min(voice.samples.len() - 1);
                let fraction = (voice.cursor - index as f64) as f32;
                let a = voice.samples[index];
                let b = voice.samples[next];
                let left = a[0] + (b[0] - a[0]) * fraction;
                let right = a[1] + (b[1] - a[1]) * fraction;
                frame[0] += left * voice.left;
                frame[1] += right * voice.right;
                voice.cursor += voice.step;
            }
        }
        output.iter_mut().for_each(|frame| {
            frame[0] = frame[0].clamp(-1.0, 1.0);
            frame[1] = frame[1].clamp(-1.0, 1.0);
        });
        self.voices
            .retain(|voice| voice.cursor < voice.samples.len() as f64);
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    pub fn clear(&mut self) {
        self.voices.clear();
    }
}

fn word(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes.get(at..at + 2).context("truncated WAV")?.try_into()?,
    ))
}

fn dword(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes.get(at..at + 4).context("truncated WAV")?.try_into()?,
    ))
}

fn decode_wav(bytes: &[u8], max_frames: usize) -> Result<(u32, Vec<[f32; 2]>)> {
    ensure!(
        bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "expected RIFF/WAVE audio"
    );
    ensure!(
        dword(bytes, 4)? as usize == bytes.len() - 8,
        "invalid RIFF size"
    );
    let mut format = None;
    let mut data = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = dword(bytes, at + 4)? as usize;
        let start = at + 8;
        let end = start.checked_add(size).context("WAV chunk overflow")?;
        ensure!(end <= bytes.len(), "truncated WAV chunk");
        match &bytes[at..at + 4] {
            b"fmt " => {
                ensure!(size >= 16, "incomplete WAV format");
                format = Some((
                    word(bytes, start)?,
                    word(bytes, start + 2)?,
                    dword(bytes, start + 4)?,
                    word(bytes, start + 14)?,
                ));
            }
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        at = end + (size & 1);
    }
    ensure!(at == bytes.len(), "invalid WAV chunk padding");
    let (encoding, channels, rate, bits) = format.context("missing WAV format")?;
    ensure!(encoding == 1, "expected uncompressed PCM WAV");
    ensure!((1..=2).contains(&channels), "expected mono or stereo WAV");
    ensure!(
        (8_000..=384_000).contains(&rate),
        "unsupported WAV sample rate"
    );
    ensure!(bits == 8 || bits == 16, "expected 8-bit or 16-bit PCM");
    let data = data.context("missing WAV data")?;
    let bytes_per_sample = usize::from(bits / 8);
    let stride = bytes_per_sample * usize::from(channels);
    ensure!(data.len().is_multiple_of(stride), "incomplete PCM frame");
    let frames = data.len() / stride;
    ensure!(
        frames > 0 && frames <= max_frames,
        "WAV frame count out of bounds"
    );
    let mut output = Vec::with_capacity(frames);
    for frame in data.chunks_exact(stride) {
        let sample = |channel: usize| -> f32 {
            let i = channel * bytes_per_sample;
            if bits == 8 {
                (f32::from(frame[i]) - 128.0) / 128.0
            } else {
                f32::from(i16::from_le_bytes([frame[i], frame[i + 1]])) / 32768.0
            }
        };
        let left = sample(0);
        let right = if channels == 2 { sample(1) } else { left };
        output.push([left, right]);
    }
    Ok((rate, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, bits: u16, channels: u16, samples: &[i16]) -> Vec<u8> {
        let width = bits / 8;
        let data: Vec<u8> = if bits == 8 {
            samples
                .iter()
                .map(|v| ((i32::from(*v) / 256 + 128).clamp(0, 255)) as u8)
                .collect()
        } else {
            samples.iter().flat_map(|v| v.to_le_bytes()).collect()
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(channels) * u32::from(width)).to_le_bytes());
        bytes.extend_from_slice(&(channels * width).to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        bytes
    }

    #[test]
    fn mixes_resamples_pans_limits_and_releases_voices() -> Result<()> {
        let mut mixer = AudioMixer::new(16_000, 2)?;
        mixer.play_wav(&wav(8_000, 16, 1, &[16384, 0, -16384, 0]), 1.0, 0.0)?;
        mixer.play_wav(&wav(16_000, 8, 2, &[8192, 8192, 8192, 8192]), 1.0, 0.0)?;
        assert!(mixer.play_wav(&wav(8_000, 16, 1, &[0]), 1.0, 0.0).is_err());
        let mut out = [[0.; 2]; 8];
        mixer.render(&mut out);
        assert!(out[0][0] > 0.5 && out[0][1] > 0.5);
        assert!((out[2][0] - out[2][1]).abs() < f32::EPSILON);
        assert_eq!(mixer.active_voices(), 0);
        mixer.play_wav(&wav(8_000, 16, 1, &[16384]), 1.0, -1.0)?;
        mixer.render(&mut out[..2]);
        assert!(out[0][0] > 0.49);
        assert_eq!(out[0][1], 0.0);
        mixer.clear();
        assert_eq!(mixer.active_voices(), 0);
        Ok(())
    }

    #[test]
    fn rejects_truncated_and_unsupported_audio_before_queuing() -> Result<()> {
        let mut mixer = AudioMixer::new(48_000, 4)?;
        let mut invalid = wav(48_000, 16, 2, &[0, 0]);
        invalid[20..22].copy_from_slice(&3u16.to_le_bytes());
        assert!(mixer.play_wav(&invalid, 1.0, 0.0).is_err());
        assert!(mixer.play_wav(&[0; 12], 1.0, 0.0).is_err());
        assert!(mixer.play_wav(&wav(48_000, 16, 2, &[0]), 1.0, 0.0).is_err());
        assert_eq!(mixer.active_voices(), 0);
        Ok(())
    }

    #[test]
    fn accepts_the_cookers_highest_pcm_rate() -> Result<()> {
        let mut mixer = AudioMixer::new(48_000, 1)?;
        mixer.play_wav(&wav(384_000, 16, 1, &[8192]), 1.0, 0.0)?;
        let mut output = [[0.; 2]; 1];
        mixer.render(&mut output);
        assert!(output[0][0] > 0.1);
        Ok(())
    }
}
