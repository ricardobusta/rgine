//! Feed one committed simulation frame to the native audio device.
use anyhow::{Context, Result};
#[cfg(feature = "audio-device")]
use rgine_runtime::AudioOutput;
use rgine_runtime::{AudioMixer, MusicTrack, Session, SpatialVoice};

/// Plays the sounds of committed ticks. [`AudioMixer`] turns them into samples
/// for a platform that only offers an output stream.
pub trait AudioSink {
    /// Stop every sound, for example when the game restarts.
    fn clear(&mut self) -> Result<()>;

    fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()>;
    fn play_wav_with_pitch(&mut self, bytes: &[u8], gain: f32, pan: f32, pitch: f32) -> Result<()>;
    fn play_spatial_wav(&mut self, bytes: &[u8], voice: &SpatialVoice) -> Result<()>;
    fn sync_spatial_voices(&mut self, voices: &[SpatialVoice]) -> Result<()>;

    /// Bytes of decoded samples in use.
    fn decoded_bytes(&self) -> u64 {
        0
    }

    /// Limit the decoded samples to the project's audio budget.
    fn set_budget(&mut self, _bytes: u64) {}

    /// Voices dropped after their submission succeeded.
    fn take_dropped(&mut self) -> usize {
        0
    }

    fn take_failure(&mut self) -> Option<String> {
        None
    }

    fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()>;
}

impl AudioSink for AudioMixer {
    fn clear(&mut self) -> Result<()> {
        AudioMixer::clear(self);
        Ok(())
    }

    fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        AudioMixer::play_wav(self, bytes, gain, pan)
    }

    fn play_wav_with_pitch(&mut self, bytes: &[u8], gain: f32, pan: f32, pitch: f32) -> Result<()> {
        AudioMixer::play_wav_with_pitch(self, bytes, gain, pan, pitch)
    }

    fn play_spatial_wav(&mut self, bytes: &[u8], voice: &SpatialVoice) -> Result<()> {
        AudioMixer::play_spatial_wav(self, bytes, voice)
    }

    fn sync_spatial_voices(&mut self, voices: &[SpatialVoice]) -> Result<()> {
        AudioMixer::sync_spatial_voices(self, voices)
    }

    fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()> {
        AudioMixer::sync_music(self, track)
    }

    fn decoded_bytes(&self) -> u64 {
        AudioMixer::decoded_bytes(self) as u64
    }

    fn set_budget(&mut self, bytes: u64) {
        AudioMixer::set_budget(self, bytes);
    }
}

#[cfg(feature = "audio-device")]
impl AudioSink for AudioOutput {
    fn clear(&mut self) -> Result<()> {
        AudioOutput::clear(self)
    }

    fn play_wav(&mut self, bytes: &[u8], gain: f32, pan: f32) -> Result<()> {
        AudioOutput::play_wav(self, bytes, gain, pan)
    }

    fn play_wav_with_pitch(&mut self, bytes: &[u8], gain: f32, pan: f32, pitch: f32) -> Result<()> {
        AudioOutput::play_wav_with_pitch(self, bytes, gain, pan, pitch)
    }

    fn play_spatial_wav(&mut self, bytes: &[u8], voice: &SpatialVoice) -> Result<()> {
        AudioOutput::play_spatial_wav(self, bytes, voice)
    }

    fn sync_spatial_voices(&mut self, voices: &[SpatialVoice]) -> Result<()> {
        AudioOutput::sync_spatial_voices(self, voices)
    }

    fn take_dropped(&mut self) -> usize {
        AudioOutput::take_dropped(self)
    }

    fn take_failure(&mut self) -> Option<String> {
        AudioOutput::take_failure(self)
    }

    fn sync_music(&mut self, track: Option<MusicTrack>) -> Result<()> {
        AudioOutput::sync_music(self, track)
    }

    fn decoded_bytes(&self) -> u64 {
        AudioOutput::decoded_bytes(self) as u64
    }

    fn set_budget(&mut self, bytes: u64) {
        AudioOutput::set_budget(self, bytes);
    }
}

fn new_spatial_cue(session: &Session) -> Result<Option<(&[u8], &SpatialVoice)>> {
    let Some(voice) = session
        .frame
        .spatial_voices()
        .iter()
        .find(|voice| voice.id == session.frame.tick)
    else {
        return Ok(None);
    };
    let bytes = session
        .assets
        .payload(&voice.asset)
        .with_context(|| format!("missing native spatial cue {}", voice.asset))?;
    Ok(Some((bytes, voice)))
}

fn music(session: &Session) -> Option<MusicTrack<'_>> {
    let music = session.project.scenes[&session.frame.scene]
        .music
        .as_ref()?;
    Some(MusicTrack {
        id: &music.asset,
        bytes: session.assets.shared_payload(&music.asset)?,
        gain: music.gain,
        paused: session.frame.suspended,
    })
}

pub fn submit(audio: &mut impl AudioSink, session: &Session) -> Result<()> {
    audio.set_budget(session.memory_limits().audio);
    let playback = (|| {
        if let Some(bytes) = session
            .frame
            .sound
            .as_deref()
            .and_then(|id| session.assets.payload(id))
        {
            if let Some(playback) = session.frame.sound_playback {
                audio.play_wav_with_pitch(bytes, playback.gain, 0., playback.pitch)?;
            } else {
                audio.play_wav(bytes, 1., 0.)?;
            }
        }
        if let Some((bytes, voice)) = new_spatial_cue(session)? {
            audio.play_spatial_wav(bytes, voice)?;
        }
        Ok::<_, anyhow::Error>(())
    })();
    let sync = audio.sync_spatial_voices(session.frame.spatial_voices());
    let music = audio.sync_music(music(session));
    playback?;
    sync?;
    music
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::{Input, Project};
    use std::{fs, path::PathBuf};

    #[test]
    fn native_bridge_selects_new_cue_before_streamed_payload_retires() -> Result<()> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/contracts");
        let project = Project::read(|path| Ok(fs::read(root.join(path))?))?;
        let mut session = Session::start(project, 52)?;
        session.step(&Input {
            actions: vec!["p".into()],
            ..Default::default()
        })?;
        let (bytes, voice) = new_spatial_cue(&session)?.context("new cue was not selected")?;
        assert!(bytes.starts_with(b"RIFF"));
        assert_eq!(voice.id, session.frame.tick);
        assert!(voice.right_gain > voice.left_gain);
        session.step(&Input::default())?;
        assert!(new_spatial_cue(&session)?.is_none());
        assert!(session.assets.payload("spatial-tone").is_none());
        Ok(())
    }
}
