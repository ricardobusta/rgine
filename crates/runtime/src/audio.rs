//! Device-independent native PCM mixing. Decode and enqueue away from the
//! output callback, then fill caller-owned interleaved stereo blocks.
use anyhow::{Context, Result, ensure};
use std::f32::consts::FRAC_PI_2;
#[cfg(feature = "audio-device")]
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, SyncSender, TrySendError},
};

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
    master_gain: f32,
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
            master_gain: 1.0,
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
        self.push_voice(rate, samples, gain, pan)
    }

    fn push_voice(&mut self, rate: u32, samples: Vec<[f32; 2]>, gain: f32, pan: f32) -> Result<()> {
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
                frame[0] += left * voice.left * self.master_gain;
                frame[1] += right * voice.right * self.master_gain;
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

    pub fn set_master_gain(&mut self, gain: f32) -> Result<()> {
        ensure!(
            gain.is_finite() && (0.0..=1.0).contains(&gain),
            "master gain must be in [0,1]"
        );
        self.master_gain = gain;
        Ok(())
    }
}

/// Optional CPAL output stream. WAV decoding and channel handoff happen on the
/// caller. Its bounded channel keeps sample preparation out of the device callback.
#[cfg(feature = "audio-device")]
pub struct AudioOutput {
    sender: SyncSender<DeviceCommand>,
    decoded_bytes: Arc<AtomicUsize>,
    master_gain: Arc<std::sync::atomic::AtomicU32>,
    rate: u32,
    _stream: cpal::Stream,
}

#[cfg(feature = "audio-device")]
enum DeviceCommand {
    Play(Voice),
    Clear,
}

#[cfg(feature = "audio-device")]
impl AudioOutput {
    /// Opens the system default output stream. Unsupported sample formats fail
    /// with a diagnostic instead of panicking.
    pub fn open(max_voices: usize) -> Result<Self> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .context("no default audio output device")?;
        let supported = device.default_output_config()?;
        let channels = usize::from(supported.channels());
        ensure!(channels > 0, "audio device has no channels");
        let rate = supported.sample_rate();
        let config: cpal::StreamConfig = supported.into();
        let format = supported.sample_format();
        let (sender, receiver) = mpsc::sync_channel::<DeviceCommand>(128);
        let decoded_bytes = Arc::new(AtomicUsize::new(0));
        let master_gain = Arc::new(std::sync::atomic::AtomicU32::new(1.0f32.to_bits()));
        let error = |error| eprintln!("Rgine audio output failed: {error}");
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config,
                callback::<f32>(
                    receiver,
                    rate,
                    channels,
                    max_voices,
                    decoded_bytes.clone(),
                    master_gain.clone(),
                )?,
                error,
                None,
            )?,
            cpal::SampleFormat::I16 => device.build_output_stream(
                config,
                callback::<i16>(
                    receiver,
                    rate,
                    channels,
                    max_voices,
                    decoded_bytes.clone(),
                    master_gain.clone(),
                )?,
                error,
                None,
            )?,
            cpal::SampleFormat::U16 => device.build_output_stream(
                config,
                callback::<u16>(
                    receiver,
                    rate,
                    channels,
                    max_voices,
                    decoded_bytes.clone(),
                    master_gain.clone(),
                )?,
                error,
                None,
            )?,
            _ => anyhow::bail!("unsupported output format {format}"),
        };
        stream.play()?;
        Ok(Self {
            sender,
            decoded_bytes,
            master_gain,
            rate,
            _stream: stream,
        })
    }

    /// Decodes and sends a voice. Returns an error if the handoff queue is full.
    pub fn play_wav(&self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        ensure!(
            gain.is_finite() && (0.0..=4.0).contains(&gain),
            "invalid audio gain"
        );
        ensure!(
            pan.is_finite() && (-1.0..=1.0).contains(&pan),
            "invalid audio pan"
        );
        let (rate, samples) = decode_wav(bytes, 384_000 * 60 * 10)?;
        let bytes = samples.len() * 8;
        let mut used = self.decoded_bytes.load(Ordering::Acquire);
        loop {
            let Some(next) = used
                .checked_add(bytes)
                .filter(|next| *next <= 128 * 1024 * 1024)
            else {
                anyhow::bail!("audio memory limit reached");
            };
            match self.decoded_bytes.compare_exchange_weak(
                used,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => used = actual,
            }
        }
        let angle = (pan + 1.0) * FRAC_PI_2 * 0.5;
        let voice = Voice {
            samples,
            cursor: 0.0,
            step: f64::from(rate) / f64::from(self.rate),
            left: gain * angle.cos(),
            right: gain * angle.sin(),
        };
        match self.sender.try_send(DeviceCommand::Play(voice)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(DeviceCommand::Play(voice))) => {
                self.decoded_bytes
                    .fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
                anyhow::bail!("audio command queue is full")
            }
            Err(TrySendError::Disconnected(DeviceCommand::Play(voice))) => {
                self.decoded_bytes
                    .fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
                anyhow::bail!("audio output stopped")
            }
            Err(_) => unreachable!("voice submission sends a play command"),
        }
    }

    pub fn set_master_gain(&self, gain: f32) -> Result<()> {
        ensure!(
            gain.is_finite() && (0.0..=1.0).contains(&gain),
            "master gain must be in [0,1]"
        );
        self.master_gain.store(gain.to_bits(), Ordering::Release);
        Ok(())
    }

    /// Stop active and already queued voices at the next audio callback.
    pub fn clear(&self) -> Result<()> {
        self.sender.try_send(DeviceCommand::Clear).map_err(|error| {
            anyhow::anyhow!(match error {
                TrySendError::Full(_) => "audio command queue is full",
                TrySendError::Disconnected(_) => "audio output stopped",
            })
        })
    }
}

#[cfg(feature = "audio-device")]
fn callback<T>(
    receiver: std::sync::mpsc::Receiver<DeviceCommand>,
    rate: u32,
    channels: usize,
    max_voices: usize,
    decoded_bytes: Arc<AtomicUsize>,
    master_gain: Arc<std::sync::atomic::AtomicU32>,
) -> Result<impl FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send + 'static>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut mixer = AudioMixer::new(rate, max_voices)?;
    Ok(move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
        // Bound callback work even when the producer filled the handoff queue.
        for _ in 0..8 {
            let Ok(command) = receiver.try_recv() else {
                break;
            };
            let voice = match command {
                DeviceCommand::Play(voice) => voice,
                DeviceCommand::Clear => {
                    let removed = mixer
                        .voices
                        .iter()
                        .map(|voice| voice.samples.len() * 8)
                        .sum::<usize>();
                    mixer.clear();
                    decoded_bytes.fetch_sub(removed, Ordering::AcqRel);
                    continue;
                }
            };
            let resident = mixer
                .voices
                .iter()
                .map(|voice| voice.samples.len() * 8)
                .sum::<usize>();
            if mixer.voices.len() < mixer.max_voices
                && resident.saturating_add(voice.samples.len() * 8) <= mixer.max_decoded_bytes
            {
                mixer.voices.push(voice);
            } else {
                decoded_bytes.fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
            }
        }
        mixer.master_gain = f32::from_bits(master_gain.load(Ordering::Acquire));
        let frames = output.len() / channels;
        let mut block = [[0.0; 2]; 256];
        let before = mixer
            .voices
            .iter()
            .map(|voice| voice.samples.len() * 8)
            .sum::<usize>();
        let mut offset = 0;
        while offset < frames {
            let count = (frames - offset).min(block.len());
            mixer.render(&mut block[..count]);
            let start = offset * channels;
            let end = (offset + count) * channels;
            convert_block(&block[..count], &mut output[start..end], channels);
            offset += count;
        }
        let after = mixer
            .voices
            .iter()
            .map(|voice| voice.samples.len() * 8)
            .sum::<usize>();
        decoded_bytes.fetch_sub(before - after, Ordering::AcqRel);
        output[frames * channels..].fill(T::from_sample(0.0));
    })
}

#[cfg(feature = "audio-device")]
fn convert_block<T: cpal::Sample + cpal::FromSample<f32>>(
    stereo: &[[f32; 2]],
    output: &mut [T],
    channels: usize,
) {
    for (frame, out) in stereo.iter().zip(output.chunks_exact_mut(channels)) {
        for (channel, sample) in out.iter_mut().enumerate() {
            let value = if channels == 1 {
                (frame[0] + frame[1]) * 0.5
            } else if channel == 0 {
                frame[0]
            } else if channel == 1 {
                frame[1]
            } else {
                0.0
            };
            *sample = T::from_sample(value);
        }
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
        mixer.set_master_gain(0.0)?;
        mixer.play_wav(&wav(8_000, 16, 1, &[16384]), 1.0, 0.0)?;
        mixer.render(&mut out[..1]);
        assert_eq!(out[0], [0.0, 0.0]);
        assert!(mixer.set_master_gain(2.0).is_err());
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

    #[cfg(feature = "audio-device")]
    #[test]
    fn device_conversion_handles_mono_stereo_and_surround() {
        let block = [[0.5, -0.25], [-1.0, 1.0]];
        let mut mono = [0.0; 2];
        convert_block(&block, &mut mono, 1);
        assert_eq!(mono, [0.125, 0.0]);
        let mut surround = [0i16; 12];
        convert_block(&block, &mut surround, 6);
        assert_eq!(&surround[..6], &[16384, -8192, 0, 0, 0, 0]);
        assert_eq!(&surround[6..], &[-32768, 32767, 0, 0, 0, 0]);
    }
}
