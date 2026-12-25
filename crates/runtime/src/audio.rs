//! Device-independent native PCM mixing. Decode and enqueue away from the
//! output callback, then fill caller-owned interleaved stereo blocks.
use crate::{Defect, SpatialVoice, spatial_audio::stereo_gains};
#[cfg(feature = "audio-device")]
use anyhow::Context;
use anyhow::{Result, ensure};
#[cfg(feature = "audio-device")]
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, SyncSender, TrySendError},
};
use std::{ops::Range, sync::Arc};

/// Stereo samples of a voice.
#[derive(Clone)]
enum Samples {
    Decoded(Vec<[f32; 2]>),
    /// PCM frames in the asset itself. The mixer decodes each one when it plays,
    /// so a long track starts at once and is not copied.
    Asset {
        bytes: Arc<[u8]>,
        data: Range<usize>,
        frame: FrameFormat,
    },
}

impl Samples {
    fn len(&self) -> usize {
        match self {
            Self::Decoded(samples) => samples.len(),
            Self::Asset { data, frame, .. } => data.len() / frame.stride(),
        }
    }

    #[inline]
    fn get(&self, index: usize) -> [f32; 2] {
        match self {
            Self::Decoded(samples) => samples[index],
            Self::Asset { bytes, data, frame } => {
                let start = data.start + index * frame.stride();
                frame.decode(&bytes[start..start + frame.stride()])
            }
        }
    }
}

/// Unsigned 8-bit or signed little-endian 16-bit PCM, mono or stereo.
#[derive(Clone, Copy)]
struct FrameFormat {
    bits: u16,
    channels: u16,
}

impl FrameFormat {
    fn stride(self) -> usize {
        usize::from(self.bits / 8) * usize::from(self.channels)
    }

    #[inline]
    fn decode(self, frame: &[u8]) -> [f32; 2] {
        let sample = |channel: usize| -> f32 {
            if self.bits == 8 {
                (f32::from(frame[channel]) - 128.0) / 128.0
            } else {
                let i = channel * 2;
                f32::from(i16::from_le_bytes([frame[i], frame[i + 1]])) / 32768.0
            }
        };
        let left = sample(0);
        [left, if self.channels == 2 { sample(1) } else { left }]
    }
}

#[derive(Clone)]
struct Voice {
    samples: Samples,
    cursor: f64,
    step: f64,
    left: f32,
    right: f32,
    spatial_id: Option<u64>,
    music: bool,
    paused: bool,
}

/// The looping track a host should be playing now.
#[derive(Clone, Copy)]
pub struct MusicTrack<'a> {
    /// The track restarts when this changes.
    pub id: &'a str,
    pub bytes: &'a Arc<[u8]>,
    pub gain: f32,
    pub paused: bool,
}

/// What the last music update asked for, so an unchanged track costs nothing.
#[derive(Clone, Debug, Default, PartialEq)]
struct MusicState {
    id: Option<String>,
    gain: f32,
    paused: bool,
}

impl MusicState {
    fn of(track: Option<&MusicTrack>) -> Result<Self> {
        let Some(track) = track else {
            return Ok(Self::default());
        };
        ensure!(
            track.gain.is_finite() && (0.0..=4.0).contains(&track.gain),
            "invalid music gain"
        );
        Ok(Self {
            id: Some(track.id.to_owned()),
            gain: track.gain,
            paused: track.paused,
        })
    }
}

fn music_voice(track: &MusicTrack, output_rate: u32) -> Result<Voice> {
    let pcm = crate::pcm::parse_wav(track.bytes, crate::pcm::MAX_WAV_FRAMES)?;
    let rate = pcm.rate;
    let frame = FrameFormat {
        bits: pcm.bits,
        channels: pcm.channels,
    };
    let start = pcm.data.as_ptr() as usize - track.bytes.as_ptr() as usize;
    let samples = Samples::Asset {
        data: start..start + pcm.data.len(),
        bytes: track.bytes.clone(),
        frame,
    };
    let [left, right] = stereo_gains(track.gain, 0.);
    Ok(Voice {
        samples,
        cursor: 0.,
        step: f64::from(rate) / f64::from(output_rate),
        left,
        right,
        spatial_id: None,
        music: true,
        paused: track.paused,
    })
}

/// Limit of decoded samples before the project sets its own.
const DEFAULT_BUDGET: usize = 128 * 1024 * 1024;

const MAX_SPATIAL_MIXES: usize = 32;

/// The host reports a sound that a full mixer or queue dropped.
fn full(message: &str) -> anyhow::Error {
    Defect::new(Defect::POOL, message).into()
}

#[derive(Clone, Copy, Default)]
struct SpatialMix {
    id: u64,
    left: f32,
    right: f32,
}

fn spatial_mixes(voices: &[SpatialVoice]) -> Result<([SpatialMix; MAX_SPATIAL_MIXES], usize)> {
    ensure!(
        voices.len() <= MAX_SPATIAL_MIXES,
        "spatial voice limit reached"
    );
    let mut mixes = [SpatialMix::default(); MAX_SPATIAL_MIXES];
    for (mix, voice) in mixes.iter_mut().zip(voices) {
        ensure!(
            voice.left_gain.is_finite() && voice.right_gain.is_finite(),
            "invalid spatial gain"
        );
        *mix = SpatialMix {
            id: voice.id,
            left: voice.left_gain,
            right: voice.right_gain,
        };
    }
    Ok((mixes, voices.len()))
}

/// A bounded, allocation-free stereo mixer for native output callbacks.
pub struct AudioMixer {
    rate: u32,
    max_voices: usize,
    max_frames_per_voice: usize,
    max_decoded_bytes: usize,
    master_gain: f32,
    voices: Vec<Voice>,
    music: MusicState,
}

impl AudioMixer {
    /// PCM samples are limited to ten minutes at 384 kHz, and to 128 MiB in total
    /// until `set_budget` changes it.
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
            max_frames_per_voice: crate::pcm::MAX_WAV_FRAMES,
            max_decoded_bytes: DEFAULT_BUDGET,
            master_gain: 1.0,
            voices: Vec::with_capacity(max_voices),
            music: MusicState::default(),
        })
    }

    /// Decode PCM WAV and queue it. Full voice capacity rejects the new voice.
    /// Pan ranges from -1 (left) to 1 (right), with equal-power gains.
    pub fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        self.play_wav_with_pitch(bytes, gain, pan, 1.0)
    }

    /// Queue WAV playback with a rate multiplier in [0.25, 4].
    pub fn play_wav_with_pitch(
        &mut self,
        bytes: &[u8],
        gain: f32,
        pan: f32,
        pitch: f32,
    ) -> Result<()> {
        self.play(bytes, gain, pan, pitch, false, None)
    }

    /// Play a spatial cue using the listener mix from the supplied snapshot.
    pub fn play_spatial_wav(&mut self, bytes: &[u8], voice: &SpatialVoice) -> Result<()> {
        self.play(bytes, voice.gain, voice.pan, 1.0, true, Some(voice.id))
    }

    fn play(
        &mut self,
        bytes: &[u8],
        gain: f32,
        pan: f32,
        pitch: f32,
        mono: bool,
        spatial_id: Option<u64>,
    ) -> Result<()> {
        if self.voices.len() >= self.max_voices {
            return Err(full("audio voice limit reached"));
        }
        ensure!(
            gain.is_finite() && (0.0..=4.0).contains(&gain),
            "invalid audio gain"
        );
        ensure!(
            pan.is_finite() && (-1.0..=1.0).contains(&pan),
            "invalid audio pan"
        );
        ensure!(
            crate::audio_cue::PITCH_RANGE.contains(&pitch),
            "invalid audio pitch"
        );
        let (rate, mut samples) = decode_wav(bytes, self.max_frames_per_voice)?;
        if mono {
            downmix(&mut samples);
        }
        self.push_voice(rate, samples, gain, pan, pitch, spatial_id)
    }

    fn push_voice(
        &mut self,
        rate: u32,
        samples: Vec<[f32; 2]>,
        gain: f32,
        pan: f32,
        pitch: f32,
        spatial_id: Option<u64>,
    ) -> Result<()> {
        let resident = self.decoded_bytes();
        if resident.saturating_add(samples.len() * 8) > self.max_decoded_bytes {
            return Err(full("audio memory limit reached"));
        }
        let [left, right] = stereo_gains(gain, pan);
        self.voices.push(Voice {
            samples: Samples::Decoded(samples),
            cursor: 0.0,
            step: f64::from(rate) * f64::from(pitch) / f64::from(self.rate),
            left,
            right,
            spatial_id,
            music: false,
            paused: false,
        });
        Ok(())
    }

    /// Play one looping track beside the other voices. Call this every tick.
    /// An unchanged track keeps playing and `None` stops it.
    pub fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()> {
        let next = MusicState::of(track.as_ref())?;
        if next == self.music {
            return Ok(());
        }
        let restart = next.id != self.music.id;
        // Recorded first, so a track that cannot play reports once.
        self.music = next;
        let Some(track) = track else {
            self.stop_music();
            return Ok(());
        };
        if !restart {
            self.mix_music(track.gain, track.paused);
            return Ok(());
        }
        self.stop_music();
        let voice = music_voice(&track, self.rate)?;
        if !self.queue_music(voice) {
            return Err(full("music exceeds the audio limits"));
        }
        Ok(())
    }

    /// Returns the freed sample bytes.
    fn stop_music(&mut self) -> usize {
        let mut removed = 0;
        self.voices.retain(|voice| {
            if voice.music {
                removed += voice.samples.len() * 8;
            }
            !voice.music
        });
        removed
    }

    fn queue_music(&mut self, voice: Voice) -> bool {
        let resident = self.decoded_bytes();
        let fits = self.voices.len() < self.max_voices
            && resident.saturating_add(voice.samples.len() * 8) <= self.max_decoded_bytes;
        if fits {
            self.voices.push(voice);
        }
        fits
    }

    fn mix_music(&mut self, gain: f32, paused: bool) {
        let [left, right] = stereo_gains(gain, 0.);
        for voice in self.voices.iter_mut().filter(|voice| voice.music) {
            voice.left = left;
            voice.right = right;
            voice.paused = paused;
        }
    }

    /// Apply a simulation snapshot to active spatial cues. Cues absent from the
    /// snapshot stop, while ordinary one-shot sounds continue.
    pub fn sync_spatial_voices(&mut self, voices: &[SpatialVoice]) -> Result<()> {
        let (mixes, len) = spatial_mixes(voices)?;
        self.sync_spatial(&mixes[..len]);
        Ok(())
    }

    fn sync_spatial(&mut self, mixes: &[SpatialMix]) -> usize {
        let mut removed = 0;
        self.voices.retain_mut(|voice| {
            let Some(id) = voice.spatial_id else {
                return true;
            };
            if let Some(mix) = mixes.iter().find(|mix| mix.id == id) {
                voice.left = mix.left;
                voice.right = mix.right;
                true
            } else {
                removed += voice.samples.len() * 8;
                false
            }
        });
        removed
    }

    /// Mix one interleaved stereo block. This method does not allocate.
    pub fn render(&mut self, output: &mut [[f32; 2]]) {
        output.fill([0.0; 2]);
        for voice in self.voices.iter_mut().filter(|voice| !voice.paused) {
            let length = voice.samples.len();
            for frame in output.iter_mut() {
                if voice.music && voice.cursor >= length as f64 {
                    voice.cursor %= length as f64;
                }
                let index = voice.cursor as usize;
                if index >= length {
                    break;
                }
                let next = if voice.music {
                    (index + 1) % length
                } else {
                    (index + 1).min(length - 1)
                };
                let fraction = (voice.cursor - index as f64) as f32;
                let a = voice.samples.get(index);
                let b = voice.samples.get(next);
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
            .retain(|voice| voice.music || voice.cursor < voice.samples.len() as f64);
    }

    /// Bytes of decoded samples in the active voices. A music track counts as if
    /// it were decoded, as browsers do, so a budget means the same everywhere.
    pub fn decoded_bytes(&self) -> usize {
        self.voices.iter().map(|v| v.samples.len() * 8).sum()
    }

    /// Limit the decoded samples. Playing voices are kept.
    pub fn set_budget(&mut self, bytes: u64) {
        self.max_decoded_bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    pub fn clear(&mut self) {
        self.voices.clear();
        self.music = MusicState::default();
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

/// Values shared by the game and the output callback.
#[cfg(feature = "audio-device")]
struct DeviceLevels {
    decoded_bytes: AtomicUsize,
    budget: AtomicUsize,
    dropped: AtomicUsize,
    /// The bits of an `f32`.
    master_gain: std::sync::atomic::AtomicU32,
}

/// Optional CPAL output stream. WAV decoding and channel handoff happen on the
/// caller. Its bounded channel keeps sample preparation out of the device callback.
#[cfg(feature = "audio-device")]
pub struct AudioOutput {
    sender: SyncSender<DeviceCommand>,
    levels: Arc<DeviceLevels>,
    rate: u32,
    failure: Arc<std::sync::Mutex<Option<String>>>,
    music: MusicState,
    _stream: cpal::Stream,
}

#[cfg(feature = "audio-device")]
#[allow(
    clippy::large_enum_variant,
    reason = "a boxed mix would allocate every tick and free inside the audio callback"
)]
enum DeviceCommand {
    Play(Voice),
    SyncSpatial([SpatialMix; MAX_SPATIAL_MIXES], usize),
    /// Replace the looping track.
    Music(Option<Voice>),
    MixMusic {
        gain: f32,
        paused: bool,
    },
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
        let levels = Arc::new(DeviceLevels {
            decoded_bytes: AtomicUsize::new(0),
            budget: AtomicUsize::new(DEFAULT_BUDGET),
            dropped: AtomicUsize::new(0),
            master_gain: std::sync::atomic::AtomicU32::new(1.0f32.to_bits()),
        });
        let failure = Arc::new(std::sync::Mutex::new(None));
        let failed = failure.clone();
        let error = move |error: cpal::Error| {
            if let Ok(mut failed) = failed.lock() {
                *failed = Some(error.to_string());
            }
        };
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config,
                callback::<f32>(receiver, rate, channels, max_voices, levels.clone())?,
                error,
                None,
            )?,
            cpal::SampleFormat::I16 => device.build_output_stream(
                config,
                callback::<i16>(receiver, rate, channels, max_voices, levels.clone())?,
                error,
                None,
            )?,
            cpal::SampleFormat::U16 => device.build_output_stream(
                config,
                callback::<u16>(receiver, rate, channels, max_voices, levels.clone())?,
                error,
                None,
            )?,
            _ => anyhow::bail!("unsupported output format {format}"),
        };
        stream.play()?;
        Ok(Self {
            sender,
            levels,
            rate,
            failure,
            music: MusicState::default(),
            _stream: stream,
        })
    }

    /// Bytes of decoded samples in queued and active voices.
    pub fn decoded_bytes(&self) -> usize {
        self.levels.decoded_bytes.load(Ordering::Acquire)
    }

    /// Limit the decoded samples. Playing voices are kept.
    pub fn set_budget(&self, bytes: u64) {
        let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
        self.levels.budget.store(bytes, Ordering::Release);
    }

    /// Voices that the output callback dropped since the last call.
    pub fn take_dropped(&self) -> usize {
        self.levels.dropped.swap(0, Ordering::AcqRel)
    }

    /// The latest device failure, such as an unplugged output.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().ok()?.take()
    }

    /// Decodes and sends a voice. Returns an error if the handoff queue is full.
    pub fn play_wav(&self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        self.play_wav_with_pitch(bytes, gain, pan, 1.0)
    }

    /// Decode and send a voice with a rate multiplier in [0.25, 4].
    pub fn play_wav_with_pitch(&self, bytes: &[u8], gain: f32, pan: f32, pitch: f32) -> Result<()> {
        self.play(bytes, gain, pan, pitch, false, None)
    }

    /// Queue a spatial cue with its current snapshot gains.
    pub fn play_spatial_wav(&self, bytes: &[u8], voice: &SpatialVoice) -> Result<()> {
        self.play(bytes, voice.gain, voice.pan, 1.0, true, Some(voice.id))
    }

    /// Apply current listener gains and stop cues retired by the simulation.
    pub fn sync_spatial_voices(&self, voices: &[SpatialVoice]) -> Result<()> {
        let (mixes, len) = spatial_mixes(voices)?;
        self.sender
            .try_send(DeviceCommand::SyncSpatial(mixes, len))
            .map_err(|error| match error {
                TrySendError::Full(_) => full("audio command queue is full"),
                TrySendError::Disconnected(_) => anyhow::anyhow!("audio output stopped"),
            })
    }

    fn play(
        &self,
        bytes: &[u8],
        gain: f32,
        pan: f32,
        pitch: f32,
        mono: bool,
        spatial_id: Option<u64>,
    ) -> Result<()> {
        ensure!(
            gain.is_finite() && (0.0..=4.0).contains(&gain),
            "invalid audio gain"
        );
        ensure!(
            pan.is_finite() && (-1.0..=1.0).contains(&pan),
            "invalid audio pan"
        );
        ensure!(
            crate::audio_cue::PITCH_RANGE.contains(&pitch),
            "invalid audio pitch"
        );
        let (rate, mut samples) = decode_wav(bytes, crate::pcm::MAX_WAV_FRAMES)?;
        if mono {
            downmix(&mut samples);
        }
        self.reserve(samples.len() * 8)?;
        let [left, right] = stereo_gains(gain, pan);
        let voice = Voice {
            samples: Samples::Decoded(samples),
            cursor: 0.0,
            step: f64::from(rate) * f64::from(pitch) / f64::from(self.rate),
            left,
            right,
            spatial_id,
            music: false,
            paused: false,
        };
        match self.sender.try_send(DeviceCommand::Play(voice)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(DeviceCommand::Play(voice))) => {
                self.levels
                    .decoded_bytes
                    .fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
                Err(full("audio command queue is full"))
            }
            Err(TrySendError::Disconnected(DeviceCommand::Play(voice))) => {
                self.levels
                    .decoded_bytes
                    .fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
                anyhow::bail!("audio output stopped")
            }
            Err(_) => unreachable!("voice submission sends a play command"),
        }
    }

    /// Play one looping track beside the other voices. Call this every tick.
    /// An unchanged track keeps playing and `None` stops it.
    pub fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()> {
        let next = MusicState::of(track.as_ref())?;
        if next == self.music {
            return Ok(());
        }
        let mut bytes = 0;
        let command = match &track {
            Some(track) if next.id == self.music.id => DeviceCommand::MixMusic {
                gain: track.gain,
                paused: track.paused,
            },
            Some(track) => {
                let voice = music_voice(track, self.rate).and_then(|voice| {
                    self.reserve(voice.samples.len() * 8)?;
                    Ok(voice)
                });
                match voice {
                    Ok(voice) => {
                        bytes = voice.samples.len() * 8;
                        DeviceCommand::Music(Some(voice))
                    }
                    Err(error) => {
                        // Report a track that cannot play once, and stop the old one.
                        if self.sender.try_send(DeviceCommand::Music(None)).is_ok() {
                            self.music = next;
                        }
                        return Err(error);
                    }
                }
            }
            None => DeviceCommand::Music(None),
        };
        if let Err(error) = self.sender.try_send(command) {
            // Keep the old state so the next tick tries again.
            self.levels.decoded_bytes.fetch_sub(bytes, Ordering::AcqRel);
            return Err(match error {
                TrySendError::Full(_) => full("audio command queue is full"),
                TrySendError::Disconnected(_) => anyhow::anyhow!("audio output stopped"),
            });
        }
        self.music = next;
        Ok(())
    }

    fn reserve(&self, bytes: usize) -> Result<()> {
        let mut used = self.levels.decoded_bytes.load(Ordering::Acquire);
        loop {
            let Some(next) = used
                .checked_add(bytes)
                .filter(|next| *next <= self.levels.budget.load(Ordering::Acquire))
            else {
                return Err(full("audio memory limit reached"));
            };
            match self.levels.decoded_bytes.compare_exchange_weak(
                used,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(()),
                Err(actual) => used = actual,
            }
        }
    }

    pub fn set_master_gain(&self, gain: f32) -> Result<()> {
        ensure!(
            gain.is_finite() && (0.0..=1.0).contains(&gain),
            "master gain must be in [0,1]"
        );
        self.levels
            .master_gain
            .store(gain.to_bits(), Ordering::Release);
        Ok(())
    }

    /// Stop active and already queued voices at the next audio callback.
    pub fn clear(&mut self) -> Result<()> {
        self.sender
            .try_send(DeviceCommand::Clear)
            .map_err(|error| {
                anyhow::anyhow!(match error {
                    TrySendError::Full(_) => "audio command queue is full",
                    TrySendError::Disconnected(_) => "audio output stopped",
                })
            })?;
        self.music = MusicState::default();
        Ok(())
    }
}

#[cfg(feature = "audio-device")]
fn apply_device_command(
    mixer: &mut AudioMixer,
    decoded_bytes: &AtomicUsize,
    dropped: &AtomicUsize,
    command: DeviceCommand,
) {
    match command {
        DeviceCommand::Play(voice) => {
            let resident = mixer.decoded_bytes();
            if mixer.voices.len() < mixer.max_voices
                && resident.saturating_add(voice.samples.len() * 8) <= mixer.max_decoded_bytes
            {
                mixer.voices.push(voice);
            } else {
                decoded_bytes.fetch_sub(voice.samples.len() * 8, Ordering::AcqRel);
                dropped.fetch_add(1, Ordering::AcqRel);
            }
        }
        DeviceCommand::SyncSpatial(mixes, len) => {
            let removed = mixer.sync_spatial(&mixes[..len]);
            decoded_bytes.fetch_sub(removed, Ordering::AcqRel);
        }
        DeviceCommand::Music(voice) => {
            let mut removed = mixer.stop_music();
            if let Some(voice) = voice {
                let bytes = voice.samples.len() * 8;
                if !mixer.queue_music(voice) {
                    removed += bytes;
                    dropped.fetch_add(1, Ordering::AcqRel);
                }
            }
            decoded_bytes.fetch_sub(removed, Ordering::AcqRel);
        }
        DeviceCommand::MixMusic { gain, paused } => mixer.mix_music(gain, paused),
        DeviceCommand::Clear => {
            let removed = mixer.decoded_bytes();
            mixer.clear();
            decoded_bytes.fetch_sub(removed, Ordering::AcqRel);
        }
    }
}

#[cfg(feature = "audio-device")]
fn callback<T>(
    receiver: std::sync::mpsc::Receiver<DeviceCommand>,
    rate: u32,
    channels: usize,
    max_voices: usize,
    levels: Arc<DeviceLevels>,
) -> Result<impl FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send + 'static>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut mixer = AudioMixer::new(rate, max_voices)?;
    Ok(move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
        mixer.max_decoded_bytes = levels.budget.load(Ordering::Acquire);
        // Bound callback work even when the producer filled the handoff queue.
        for _ in 0..8 {
            let Ok(command) = receiver.try_recv() else {
                break;
            };
            apply_device_command(&mut mixer, &levels.decoded_bytes, &levels.dropped, command);
        }
        mixer.master_gain = f32::from_bits(levels.master_gain.load(Ordering::Acquire));
        let frames = output.len() / channels;
        let mut block = [[0.0; 2]; 256];
        let before = mixer.decoded_bytes();
        let mut offset = 0;
        while offset < frames {
            let count = (frames - offset).min(block.len());
            mixer.render(&mut block[..count]);
            let start = offset * channels;
            let end = (offset + count) * channels;
            convert_block(&block[..count], &mut output[start..end], channels);
            offset += count;
        }
        let after = mixer.decoded_bytes();
        levels
            .decoded_bytes
            .fetch_sub(before - after, Ordering::AcqRel);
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

fn downmix(samples: &mut [[f32; 2]]) {
    for sample in samples {
        *sample = [(sample[0] + sample[1]) * 0.5; 2];
    }
}

fn decode_wav(bytes: &[u8], max_frames: usize) -> Result<(u32, Vec<[f32; 2]>)> {
    let crate::pcm::Pcm {
        rate,
        channels,
        bits,
        data,
        frames,
    } = crate::pcm::parse_wav(bytes, max_frames)?;
    let format = FrameFormat { bits, channels };
    let mut output = Vec::with_capacity(frames);
    output.extend(
        data.chunks_exact(format.stride())
            .map(|frame| format.decode(frame)),
    );
    Ok((rate, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_loops_pauses_and_survives_other_voices() -> Result<()> {
        let clip = wav(16_000, 16, 1, &[8192, 16384]).into();
        let track = MusicTrack {
            id: "theme",
            bytes: &clip,
            gain: 1.,
            paused: false,
        };
        let mut mixer = AudioMixer::new(16_000, 4)?;
        mixer.sync_music(Some(track))?;
        let mut block = [[0.; 2]; 5];
        mixer.render(&mut block);
        let [low, high] = [block[0][0], block[1][0]];
        assert!(low > 0. && high > low);
        assert_eq!(block.map(|f| f[0]), [low, high, low, high, low]);
        // An unchanged track continues instead of restarting.
        mixer.sync_music(Some(track))?;
        mixer.render(&mut block[..1]);
        assert_eq!(block[0][0], high);
        mixer.sync_music(Some(MusicTrack {
            paused: true,
            ..track
        }))?;
        mixer.render(&mut block[..2]);
        assert_eq!(block[..2], [[0.; 2]; 2]);
        mixer.sync_music(Some(MusicTrack { gain: 0.5, ..track }))?;
        mixer.render(&mut block[..1]);
        assert!((block[0][0] - low * 0.5).abs() < 1e-6);
        // A track that cannot play fails once and leaves silence.
        let broken = MusicTrack {
            id: "broken",
            bytes: &Arc::from(*b"RIFF"),
            ..track
        };
        assert!(mixer.sync_music(Some(broken)).is_err());
        assert!(mixer.sync_music(Some(broken)).is_ok());
        assert_eq!(mixer.active_voices(), 0);
        mixer.sync_music(Some(track))?;
        mixer.sync_music(None)?;
        assert_eq!(mixer.active_voices(), 0);
        // A full mixer reports the lost track.
        mixer.max_voices = 0;
        let error = mixer.sync_music(Some(track)).unwrap_err();
        assert_eq!(crate::error_code(&error), "RG-POOL");
        Ok(())
    }

    #[cfg(feature = "audio-device")]
    #[test]
    fn device_counts_music_that_finds_no_free_voice() -> Result<()> {
        let clip = wav(16_000, 16, 1, &[8192, 16384]).into();
        let track = MusicTrack {
            id: "theme",
            bytes: &clip,
            gain: 1.,
            paused: false,
        };
        let voice = music_voice(&track, 16_000)?;
        let mut mixer = AudioMixer::new(16_000, 1)?;
        mixer.max_voices = 0;
        let decoded = AtomicUsize::new(voice.samples.len() * 8);
        let dropped = AtomicUsize::new(0);
        let command = DeviceCommand::Music(Some(voice));
        apply_device_command(&mut mixer, &decoded, &dropped, command);
        assert_eq!(dropped.load(Ordering::Acquire), 1);
        assert_eq!(decoded.load(Ordering::Acquire), 0);
        Ok(())
    }

    #[test]
    fn spatial_mixer_downmixes_stereo_and_applies_snapshot_gains() -> Result<()> {
        use crate::{SpatialSound, spatial_audio::SpatialAudio};
        let clip = wav(16_000, 16, 2, &[0, 24576, 0, 24576]);
        let mut audio = SpatialAudio::default();
        audio.start(
            SpatialSound {
                asset: "tone".into(),
                position: [2., 0., 0.],
                gain: 1.,
            },
            1,
            Some(&clip),
        )?;
        let mut mixer = AudioMixer::new(16_000, 1)?;
        for (yaw, expected) in [(0., [0., 0.1875]), (180., [0.1875, 0.])] {
            audio.update(1, glam::Vec3::ZERO, yaw);
            mixer.play_spatial_wav(&clip, &audio.voices[0])?;
            let mut output = [[0.; 2]; 3];
            mixer.render(&mut output);
            assert_eq!(output, [expected, expected, [0.; 2]]);
            assert_eq!(mixer.active_voices(), 0);
        }
        Ok(())
    }

    #[test]
    fn spatial_mixer_follows_listener_and_retires_only_spatial_voices() -> Result<()> {
        use crate::{SpatialSound, spatial_audio::SpatialAudio};
        let clip = wav(16_000, 16, 2, &vec![16384; 3200]);
        let mut audio = SpatialAudio::default();
        audio.start(
            SpatialSound {
                asset: "tone".into(),
                position: [2., 0., 0.],
                gain: 1.,
            },
            1,
            Some(&clip),
        )?;
        audio.update(1, glam::Vec3::ZERO, 0.);
        let mut mixer = AudioMixer::new(16_000, 2)?;
        mixer.play_spatial_wav(&clip, &audio.voices[0])?;
        let mut output = [[0.; 2]; 1];
        mixer.render(&mut output);
        assert!(output[0][1] > 0.2 && output[0][0] == 0.);

        audio.update(2, glam::Vec3::ZERO, 180.);
        mixer.sync_spatial_voices(&audio.voices)?;
        mixer.render(&mut output);
        assert!(output[0][0] > 0.2 && output[0][1] == 0.);

        mixer.play_wav(&clip, 1., 0.)?;
        audio.clear();
        mixer.sync_spatial_voices(&audio.voices)?;
        assert_eq!(mixer.active_voices(), 1);
        Ok(())
    }

    #[test]
    fn spatial_voice_budget_retires_oldest_and_rejects_overlong_clips() -> Result<()> {
        use crate::{SpatialSound, spatial_audio::SpatialAudio};
        let cue = || SpatialSound {
            asset: "tone".into(),
            position: [0.; 3],
            gain: 1.,
        };
        let clip = wav(8_000, 8, 1, &vec![0; 40_000]);
        let long = wav(8_000, 8, 1, &vec![0; 40_002]);
        let mut audio = SpatialAudio::default();
        assert!(audio.start(cue(), 0, Some(&long)).is_err());
        for tick in 1..=4 {
            audio.start(cue(), tick, Some(&clip))?;
        }
        assert_eq!(
            audio
                .voices
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
            [2, 3, 4]
        );
        Ok(())
    }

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
    fn music_sounds_like_the_decoded_clip_in_every_format() -> Result<()> {
        for (bits, channels) in [(8, 1), (8, 2), (16, 1), (16, 2)] {
            let clip: Arc<[u8]> = wav(
                8_000,
                bits,
                channels,
                &[3000, -20_000, 9000, 700, 32_000, -512],
            )
            .into();
            let (mut music, mut effect) =
                (AudioMixer::new(12_000, 1)?, AudioMixer::new(12_000, 1)?);
            music.sync_music(Some(MusicTrack {
                id: "theme",
                bytes: &clip,
                gain: 0.5,
                paused: false,
            }))?;
            effect.play_wav(&clip, 0.5, 0.)?;
            assert_eq!(music.decoded_bytes(), effect.decoded_bytes());
            // The last sample blends into the start of the loop.
            let mut blocks = [[[0.; 2]; 3]; 2];
            music.render(&mut blocks[0]);
            effect.render(&mut blocks[1]);
            assert_ne!(blocks[0], [[0.; 2]; 3]);
            assert_eq!(blocks[0], blocks[1], "{bits} bits, {channels} channels");
        }
        Ok(())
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
    fn cue_pitch_changes_playback_duration_and_applies_gain() -> Result<()> {
        let mut mixer = AudioMixer::new(8_000, 1)?;
        let clip = wav(8_000, 16, 1, &[16384; 4]);
        assert!(mixer.play_wav_with_pitch(&clip, 0.5, -1.0, 0.0).is_err());
        assert_eq!(mixer.active_voices(), 0);
        mixer.play_wav_with_pitch(&clip, 0.5, -1.0, 2.0)?;
        let mut output = [[0.; 2]; 4];
        mixer.render(&mut output);
        assert_eq!(output, [[0.25, 0.], [0.25, 0.], [0., 0.], [0., 0.]]);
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

    #[cfg(feature = "audio-device")]
    #[test]
    fn device_spatial_sync_releases_only_retired_voice_bytes() -> Result<()> {
        let mut mixer = AudioMixer::new(16_000, 2)?;
        let decoded = AtomicUsize::new(240);
        let dropped = AtomicUsize::new(0);
        let voice = |spatial_id| Voice {
            samples: Samples::Decoded(vec![[0.5; 2]; 10]),
            cursor: 0.,
            step: 1.,
            left: 0.,
            right: 0.5,
            spatial_id,
            music: false,
            paused: false,
        };
        apply_device_command(
            &mut mixer,
            &decoded,
            &dropped,
            DeviceCommand::Play(voice(Some(1))),
        );
        for _ in 0..2 {
            apply_device_command(
                &mut mixer,
                &decoded,
                &dropped,
                DeviceCommand::Play(voice(None)),
            );
        }
        assert_eq!(mixer.active_voices(), 2);
        assert_eq!(dropped.load(Ordering::Acquire), 1);
        assert_eq!(decoded.load(Ordering::Acquire), 160);
        let mut mixes = [SpatialMix::default(); MAX_SPATIAL_MIXES];
        mixes[0] = SpatialMix {
            id: 1,
            left: 0.5,
            right: 0.,
        };
        apply_device_command(
            &mut mixer,
            &decoded,
            &dropped,
            DeviceCommand::SyncSpatial(mixes, 1),
        );
        assert_eq!([mixer.voices[0].left, mixer.voices[0].right], [0.5, 0.]);
        apply_device_command(
            &mut mixer,
            &decoded,
            &dropped,
            DeviceCommand::SyncSpatial(mixes, 0),
        );
        assert_eq!(mixer.active_voices(), 1);
        assert_eq!(decoded.load(Ordering::Acquire), 80);
        apply_device_command(&mut mixer, &decoded, &dropped, DeviceCommand::Clear);
        assert_eq!(decoded.load(Ordering::Acquire), 0);
        Ok(())
    }
}
