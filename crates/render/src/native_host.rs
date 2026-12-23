//! Simulation loop shared by the native players. A player owns its window,
//! surface and device events. The host owns ticks, HUD routing, checkpoints
//! and lifecycle delivery, so every native platform follows the same rules.
use crate::{
    native_audio::{self, AudioSink},
    native_checkpoint::NativeCheckpoint,
    ui_html::HudDocument,
    ui_layout::{HudLayout, HudPointerRouter},
};
use anyhow::Result;
use rgine_runtime::{BundlePlayer, Input, Lifecycle, Pointer, PointerPhase, Session, Viewport};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);
/// Ticks one displayed frame may run to catch up. Time beyond this is dropped,
/// so a long stall cannot make each following frame slower than the last.
const MAX_TICKS_PER_FRAME: u32 = 4;
const MAX_QUEUED_POINTERS: usize = 64;

/// The physical surface a frame is prepared for.
#[derive(Clone, Copy)]
pub struct Display {
    pub viewport: Viewport,
    pub hud_scale: f32,
}

pub struct NativeHost {
    game: BundlePlayer,
    data_dir: PathBuf,
    checkpoint: Option<NativeCheckpoint>,
    checkpoint_opened: bool,
    saved: Option<serde_json::Value>,
    restoring: bool,
    next: Instant,
    pending: bool,
    hud_scene: Option<String>,
    hud: Option<HudDocument>,
    hud_router: HudPointerRouter,
    pointers: VecDeque<Pointer>,
    held: BTreeSet<u32>,
    touches: BTreeMap<u64, u32>,
    next_touch: u32,
    active: bool,
    // The change the game has not seen yet. Opposite changes cancel out.
    lifecycle: Option<Lifecycle>,
}

impl NativeHost {
    pub fn new(game: BundlePlayer, data_dir: PathBuf) -> Self {
        Self {
            game,
            data_dir,
            checkpoint: None,
            checkpoint_opened: false,
            saved: None,
            restoring: false,
            next: Instant::now(),
            pending: false,
            hud_scene: None,
            hud: None,
            hud_router: HudPointerRouter::default(),
            pointers: VecDeque::new(),
            held: BTreeSet::new(),
            touches: BTreeMap::new(),
            next_touch: 2,
            active: true,
            lifecycle: None,
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.game.session()
    }

    /// When the next tick is due.
    pub fn next_tick(&self) -> Instant {
        self.next
    }

    /// Run every tick due at `now`. `controls` fills the device input of each
    /// one. Returns whether there is a committed frame to present.
    pub fn advance<A: AudioSink>(
        &mut self,
        now: Instant,
        display: Display,
        mut audio: Option<&mut A>,
        mut controls: impl FnMut(&Session, &mut Input) -> Result<()>,
    ) -> Result<bool> {
        if now < self.next {
            return Ok(false);
        }
        let mut ready = false;
        for _ in 0..MAX_TICKS_PER_FRAME {
            if now < self.next {
                break;
            }
            self.next += TICK;
            ready = self.tick(display, audio.as_deref_mut(), &mut controls)?;
            if self.pending {
                // Waiting for content does not accumulate simulation time.
                self.next = now + TICK;
            }
        }
        if now >= self.next {
            self.next = now + TICK;
        }
        Ok(ready)
    }

    fn tick<A: AudioSink>(
        &mut self,
        display: Display,
        audio: Option<&mut A>,
        controls: &mut impl FnMut(&Session, &mut Input) -> Result<()>,
    ) -> Result<bool> {
        if self.pending || self.game.session().is_none() {
            self.pending = self.game.poll()?.is_pending();
        } else if self.idle() && self.lifecycle.is_some() {
            self.step_lifecycle(Some(display.viewport))?;
        } else {
            let input = self.input(display, controls)?;
            self.pending = self.game.step(&input)?.is_pending();
        }
        self.commit(audio)
    }

    /// Whether a new input can be stepped without disturbing a load or restore.
    fn idle(&self) -> bool {
        self.game.session().is_some()
            && !self.pending
            && self.checkpoint_opened
            && self.saved.is_none()
            && !self.restoring
    }

    fn input(
        &mut self,
        display: Display,
        controls: &mut impl FnMut(&Session, &mut Input) -> Result<()>,
    ) -> Result<Input> {
        let mut input = Input {
            saved: self.saved.take(),
            viewport: Some(display.viewport),
            calendar: calendar(),
            ..Default::default()
        };
        let Some(game) = self.game.session() else {
            return Ok(input);
        };
        controls(game, &mut input)?;
        // A suspended game sees no input. Keep releases until it resumes.
        if !game.frame.suspended
            && let Some(pointer) = self.pointers.pop_front()
        {
            let layout = self.hud_layout(display)?;
            let routed = self.hud_router.route(layout.as_ref(), pointer);
            if let Some(action) = routed.action
                && !input.actions.contains(&action)
            {
                input.actions.push(action);
            }
            input.pointer = routed.pointer;
        }
        Ok(input)
    }

    /// Apply the results of a finished step. Returns whether to present it.
    fn commit<A: AudioSink>(&mut self, audio: Option<&mut A>) -> Result<bool> {
        let advanced = !self.pending;
        let Some(game) = self.game.session() else {
            return Ok(false);
        };
        if self.hud_scene.as_deref() != Some(game.frame.scene.as_str()) {
            self.hud_router.clear();
            let id = format!("ui-{}", game.frame.scene);
            self.hud = game
                .assets
                .payload(&id)
                .map(|bytes| HudDocument::parse(bytes, &game.project.manifest.actions))
                .transpose()?;
            self.hud_scene = Some(game.frame.scene.clone());
        }
        if !self.checkpoint_opened {
            self.checkpoint =
                NativeCheckpoint::open(&self.data_dir, game.project.manifest.save_id.as_deref())?;
            self.saved = self
                .checkpoint
                .as_mut()
                .and_then(NativeCheckpoint::take_loaded);
            self.restoring = self.saved.is_some();
            self.checkpoint_opened = true;
        }
        if advanced && self.restoring && self.saved.is_none() {
            self.restoring = false;
        }
        if self.restoring {
            return Ok(false);
        }
        if advanced
            && let Some(payload) = &game.frame.checkpoint
            && let Some(checkpoint) = &mut self.checkpoint
        {
            checkpoint.save(payload)?;
        }
        if advanced
            && let Some(audio) = audio
            && let Err(error) = native_audio::submit(audio, game)
        {
            eprintln!("Audio cue unavailable: {error}");
        }
        Ok(true)
    }

    fn step_lifecycle(&mut self, viewport: Option<Viewport>) -> Result<()> {
        // Releasing a held contact belongs to the same change.
        let cancelled = self
            .pointers
            .front()
            .is_some_and(|pointer| matches!(pointer.phase, PointerPhase::Cancel));
        let pointer = cancelled.then(|| self.pointers.pop_front()).flatten();
        let input = Input {
            lifecycle: self.lifecycle.take(),
            viewport,
            calendar: calendar(),
            pointer,
            ..Default::default()
        };
        self.pending = self.game.step(&input)?.is_pending();
        Ok(())
    }

    /// Tell the game that play stopped and store the checkpoint it returns.
    /// The step runs now because the system may never schedule another frame.
    /// During a load or restore it waits for the next tick instead.
    pub fn suspend<A: AudioSink>(&mut self, audio: Option<&mut A>) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        self.cancel_pointers();
        self.active = false;
        if self.lifecycle.take().is_none() {
            self.lifecycle = Some(Lifecycle::Suspend);
            if self.idle() {
                self.step_lifecycle(None)?;
                self.commit(audio)?;
            }
        }
        Ok(())
    }

    /// Resume with the next tick.
    pub fn resume(&mut self) {
        if !self.active {
            self.active = true;
            if self.lifecycle.take().is_none() {
                self.lifecycle = Some(Lifecycle::Resume);
            }
            self.next = Instant::now();
        }
    }

    pub fn hud_layout(&self, display: Display) -> Result<Option<HudLayout>> {
        let (Some(hud), Some(game)) = (&self.hud, self.game.session()) else {
            return Ok(None);
        };
        hud.layout_localized(
            display.viewport,
            display.hud_scale,
            &game.frame.state,
            game.project.manifest.localization.as_ref(),
            None,
        )
        .map(Some)
    }

    pub fn queue_pointer(&mut self, pointer: Pointer) {
        if self.active {
            match pointer.phase {
                PointerPhase::Down => {
                    self.held.insert(pointer.id);
                }
                PointerPhase::Up | PointerPhase::Cancel => {
                    self.held.remove(&pointer.id);
                }
                PointerPhase::Move => {}
            }
            queue(&mut self.pointers, pointer);
        }
    }

    pub fn queue_touch(&mut self, touch: winit::event::Touch) {
        use winit::event::TouchPhase;
        let (id, phase) = match touch.phase {
            TouchPhase::Started => {
                let id = self.next_touch;
                self.next_touch = self.next_touch.wrapping_add(1).max(2);
                self.touches.insert(touch.id, id);
                (Some(id), PointerPhase::Down)
            }
            TouchPhase::Moved => (self.touches.get(&touch.id).copied(), PointerPhase::Move),
            TouchPhase::Ended => (self.touches.remove(&touch.id), PointerPhase::Up),
            TouchPhase::Cancelled => (self.touches.remove(&touch.id), PointerPhase::Cancel),
        };
        if let Some(id) = id {
            self.queue_pointer(Pointer {
                id,
                phase,
                x: touch.location.x as f32,
                y: touch.location.y as f32,
            });
        }
    }

    /// Drop queued contacts and release the ones the game may still hold.
    fn cancel_pointers(&mut self) {
        self.pointers.clear();
        self.hud_router.clear();
        self.touches.clear();
        for id in std::mem::take(&mut self.held) {
            self.pointers.push_back(Pointer {
                id,
                phase: PointerPhase::Cancel,
                x: 0.,
                y: 0.,
            });
        }
    }
}

fn calendar() -> Option<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs() as i64)
}

/// A tick consumes one event, so keep only the latest position of each moving
/// contact. A release is always queued, or the game would keep the contact held.
fn queue(pointers: &mut VecDeque<Pointer>, pointer: Pointer) {
    if matches!(pointer.phase, PointerPhase::Move)
        && let Some(last) = pointers.iter_mut().rev().find(|last| last.id == pointer.id)
        && matches!(last.phase, PointerPhase::Move)
    {
        *last = pointer;
    } else if pointers.len() < MAX_QUEUED_POINTERS
        || matches!(pointer.phase, PointerPhase::Up | PointerPhase::Cancel)
    {
        pointers.push_back(pointer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::{AudioMixer, Project};
    use std::sync::Arc;

    const SCRIPT: &str = r#"
fn update(state, event) {
    if event.phase == "enter" { state = #{ticks:0, moves:0, suspends:0, resumes:0, cancels:0}; }
    if event.input.saved != () { state.restored = event.input.saved.ticks; }
    if event.input.pointer != () {
        if event.input.pointer.phase == "move" { state.moves += 1; }
        if event.input.pointer.phase == "cancel" { state.cancels += 1; }
    }
    if event.input.lifecycle == "suspend" {
        state.suspends += 1;
        return #{state:state, checkpoint:#{ticks:state.ticks}};
    }
    if event.input.lifecycle == "resume" { state.resumes += 1; }
    if event.phase == "step" { state.ticks += 1; }
    #{state:state}
}
"#;

    const DISPLAY: Display = Display {
        viewport: Viewport {
            width: 320,
            height: 180,
            insets: [0; 4],
        },
        hud_scale: 1.,
    };

    fn host(data: &std::path::Path) -> Result<NativeHost> {
        let files = BTreeMap::from([
            (
                "game.toml",
                r#"version = 1
name = "Host"
description = "Native host loop"
entry = "room"
save_id = "rgine.native-host"
actions = []
[scenes]
room = "room.json"
"#,
            ),
            (
                "room.json",
                r#"{"version":1,"id":"room","script":"room.rhai"}"#,
            ),
            ("room.rhai", SCRIPT),
        ]);
        let project = Project::read(|path| Ok(files[path].as_bytes().to_vec()))?;
        let hashes: BTreeMap<_, _> = files
            .keys()
            .map(|path| (*path, project.source_hash(path).to_hex().to_string()))
            .collect();
        let index = serde_json::from_value(serde_json::json!({"files":hashes, "grids":{}}))?;
        let blobs: BTreeMap<_, Arc<[u8]>> = project
            .sources
            .iter()
            .map(|(path, bytes)| (*project.source_hash(path).as_bytes(), bytes.clone()))
            .collect();
        let game = BundlePlayer::open(&index, 1, move |hash| Ok(blobs[hash.as_bytes()].clone()))?;
        Ok(NativeHost::new(game, data.to_owned()))
    }

    fn advance(host: &mut NativeHost, now: Instant) -> Result<bool> {
        host.advance(now, DISPLAY, None::<&mut AudioMixer>, |_, _| Ok(()))
    }

    fn state(host: &NativeHost, key: &str) -> serde_json::Value {
        host.session().unwrap().frame.state[key].clone()
    }

    #[test]
    fn slow_frames_keep_simulation_speed_and_long_stalls_drop_time() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut host = host(data.path())?;
        let mut now = host.next_tick();
        assert!(advance(&mut host, now)?);
        assert_eq!(state(&host, "ticks"), 0);
        // Thirty displayed frames per second still simulate sixty ticks.
        for _ in 0..30 {
            now += TICK * 2;
            assert!(advance(&mut host, now)?);
        }
        assert_eq!(state(&host, "ticks"), 60);
        assert!(!advance(&mut host, now)?);
        now += Duration::from_secs(10);
        advance(&mut host, now)?;
        assert_eq!(state(&host, "ticks"), 60 + MAX_TICKS_PER_FRAME);
        assert_eq!(host.next_tick(), now + TICK);
        Ok(())
    }

    #[test]
    fn suspension_saves_without_another_frame() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut first = host(data.path())?;
        // Leaving before the first frame has nothing to save.
        first.suspend(None::<&mut AudioMixer>)?;
        first.resume();
        let start = first.next_tick();
        for tick in 0..=5 {
            advance(&mut first, start + TICK * tick)?;
        }
        assert_eq!(state(&first, "ticks"), 5);
        first.queue_pointer(Pointer {
            id: 1,
            phase: PointerPhase::Down,
            x: 1.,
            y: 1.,
        });
        first.suspend(None::<&mut AudioMixer>)?;
        first.suspend(None::<&mut AudioMixer>)?;
        assert_eq!(state(&first, "suspends"), 1);
        assert_eq!(state(&first, "cancels"), 1);

        let mut second = host(data.path())?;
        let start = second.next_tick();
        assert!(!advance(&mut second, start)?);
        assert!(advance(&mut second, start + TICK)?);
        assert_eq!(state(&second, "restored"), 5);

        first.resume();
        let now = first.next_tick();
        advance(&mut first, now)?;
        advance(&mut first, now + TICK)?;
        assert_eq!(state(&first, "resumes"), 1);
        assert_eq!(state(&first, "ticks"), 7);
        Ok(())
    }

    #[test]
    fn simultaneous_moves_do_not_delay_or_lose_a_release() {
        let mut pointers = VecDeque::new();
        let event = |id, phase, x| Pointer {
            id,
            phase,
            x,
            y: 0.,
        };
        for id in [2, 3] {
            queue(&mut pointers, event(id, PointerPhase::Down, 0.));
        }
        for x in 0..200 {
            for id in [2, 3] {
                queue(&mut pointers, event(id, PointerPhase::Move, x as f32));
            }
        }
        assert_eq!(pointers.len(), 4);
        assert!(pointers.iter().skip(2).all(|pointer| pointer.x == 199.));
        for id in 10..200 {
            queue(&mut pointers, event(id, PointerPhase::Down, 0.));
        }
        assert_eq!(pointers.len(), MAX_QUEUED_POINTERS);
        queue(&mut pointers, event(2, PointerPhase::Up, 5.));
        let last = pointers.back().unwrap();
        assert!(last.id == 2 && matches!(last.phase, PointerPhase::Up));
    }
}
