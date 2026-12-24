//! Simulation loop shared by the native players. A player owns its window,
//! surface and device events. The host owns ticks, HUD routing, checkpoints
//! and lifecycle delivery, so every native platform follows the same rules.
pub use crate::platform::Display;
use crate::{
    native_audio::{self, AudioSink},
    native_checkpoint::NativeCheckpoint,
    native_controls::NativeControls,
    platform::{SharedStorage, Touch},
    ui_html::{HudDocument, HudStateCheck, OPEN_CONTROLS},
    ui_layout::{HudLayout, HudPointerRouter},
};
use anyhow::Result;
use rgine_runtime::{
    BuildMode, BundlePlayer, Defect, GpuWork, Input, Level, Lifecycle, Pointer, PointerPhase, Pool,
    Session, Viewport,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);
/// Ticks one displayed frame may run to catch up. Time beyond this is dropped,
/// so a long stall cannot make each following frame slower than the last.
const MAX_TICKS_PER_FRAME: u32 = 4;
const MAX_QUEUED_POINTERS: usize = 64;

pub const SILENT: &str = "Sound is unavailable";
const UNSAVED: &str = "New progress will not be saved";

/// The pointer ID of the mouse. Touches use the ones after it.
pub const MOUSE: u32 = 1;

pub struct NativeHost {
    /// Players report their keys, buttons and controllers here.
    pub controls: NativeControls,
    game: BundlePlayer,
    storage: SharedStorage,
    checkpoint: Option<NativeCheckpoint>,
    checkpoint_opened: bool,
    saved: Option<serde_json::Value>,
    restoring: bool,
    next: Instant,
    // The next frame starts the clock, because no time counts before it.
    clock_stopped: bool,
    pending: bool,
    hud_scene: Option<String>,
    hud: Option<HudDocument>,
    hud_router: HudPointerRouter,
    pointers: VecDeque<Pointer>,
    held: BTreeSet<u32>,
    touches: BTreeMap<u64, u32>,
    next_touch: u32,
    touch: bool,
    dropped_pointers: bool,
    capture: Option<bool>,
    /// Whether the HUD showed an element that needs the cursor.
    frees_mouse: bool,
    active: bool,
    // The change the game has not seen yet. Opposite changes cancel out.
    lifecycle: Option<Lifecycle>,
    mode: BuildMode,
    hud_check: HudStateCheck,
    notice: Option<&'static str>,
}

impl NativeHost {
    pub fn new(mut game: BundlePlayer, storage: SharedStorage, mode: BuildMode) -> Self {
        game.set_mode(mode);
        Self {
            controls: NativeControls::default(),
            game,
            mode,
            hud_check: HudStateCheck::default(),
            notice: None,
            storage,
            checkpoint: None,
            checkpoint_opened: false,
            saved: None,
            restoring: false,
            next: Instant::now(),
            clock_stopped: true,
            pending: false,
            hud_scene: None,
            hud: None,
            hud_router: HudPointerRouter::default(),
            pointers: VecDeque::new(),
            held: BTreeSet::new(),
            touches: BTreeMap::new(),
            next_touch: 2,
            touch: false,
            dropped_pointers: false,
            capture: None,
            frees_mouse: false,
            active: true,
            lifecycle: None,
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.game.session()
    }

    /// A condition outside the game that the player should know about, such as
    /// storage that cannot be written. Play continues.
    pub fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    fn environment(&mut self, notice: &'static str, source: &str, error: &anyhow::Error) {
        self.notice.get_or_insert(notice);
        self.game
            .write_log(Level::Warning, source, &format!("{error:#}"));
    }

    /// Take the renderer's report after a frame.
    pub fn track_gpu(&mut self, work: GpuWork) {
        self.game.track_gpu(work);
    }

    /// When the next tick is due.
    pub fn next_tick(&self) -> Instant {
        self.next
    }

    /// Run every tick due at `now`. Returns whether there is a committed frame
    /// to present.
    pub fn advance<A: AudioSink>(
        &mut self,
        now: Instant,
        display: Display,
        mut audio: Option<&mut A>,
    ) -> Result<bool> {
        if std::mem::take(&mut self.clock_stopped) {
            self.next = now;
        }
        if now < self.next {
            return Ok(false);
        }
        let mut ready = false;
        for _ in 0..MAX_TICKS_PER_FRAME {
            if now < self.next {
                break;
            }
            self.next += TICK;
            ready = self.tick(display, audio.as_deref_mut())?;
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

    fn tick<A: AudioSink>(&mut self, display: Display, audio: Option<&mut A>) -> Result<bool> {
        let restoring = self.saved.is_some() || self.restoring;
        if let Err(error) = self.simulate(display) {
            // The failed load or step is discarded. The next tick starts over.
            self.pending = false;
            if !restoring || self.game.session().is_none() {
                return Err(error);
            }
            // Keep the save that the game rejected. Writing a new one would
            // destroy progress that a later version may still read.
            self.saved = None;
            self.restoring = false;
            self.checkpoint = None;
            self.environment(UNSAVED, "saves", &error);
            return match self.mode {
                BuildMode::Development => {
                    Err(error.context("The game could not restore its saved progress"))
                }
                BuildMode::Release => Ok(false),
            };
        }
        self.commit(audio)
    }

    fn simulate(&mut self, display: Display) -> Result<()> {
        if self.pending || self.game.session().is_none() {
            self.pending = self.game.poll()?.is_pending();
        } else if self.idle() && self.lifecycle.is_some() {
            self.step_lifecycle(Some(display.viewport))?;
        } else {
            let input = self.input(display)?;
            self.pending = self.game.step(&input)?.is_pending();
        }
        Ok(())
    }

    /// Whether a new input can be stepped without disturbing a load or restore.
    fn idle(&self) -> bool {
        self.game.session().is_some()
            && !self.pending
            && self.checkpoint_opened
            && self.saved.is_none()
            && !self.restoring
    }

    fn input(&mut self, display: Display) -> Result<Input> {
        let Some(game) = self.game.session() else {
            return Ok(Input::default());
        };
        let mut pointers = Vec::new();
        // A suspended game sees no input. Keep releases until it resumes.
        if !game.frame.suspended && !self.pointers.is_empty() {
            let layout = self.hud_layout(display)?;
            while let Some(pointer) = self.pointers.pop_front() {
                if self.controls.is_open() {
                    self.controls.pointer(display, &pointer);
                    // The game had this contact before the menu opened.
                    if matches!(pointer.phase, PointerPhase::Cancel) {
                        pointers.push(pointer);
                    }
                    continue;
                }
                let routed = self.hud_router.route(layout.as_ref(), pointer);
                if pointer.id == MOUSE
                    && (routed.capture || routed.pointer.is_some() && self.looks_on(pointer))
                {
                    self.capture = Some(true);
                }
                match routed.action.as_deref() {
                    Some(OPEN_CONTROLS) => self.show_controls(true),
                    Some(action) => self.controls.action(action),
                    None => {}
                }
                pointers.extend(routed.pointer);
            }
        }
        Ok(Input {
            saved: self.saved.take(),
            pointers,
            viewport: Some(display.viewport),
            touch: self.touch,
            calendar: calendar(),
            ..self.controls.take()
        })
    }

    /// Whether a mouse press on the scene starts looking around, as in the
    /// browser. A menu with a capture button waits for that button.
    fn looks_on(&self, pointer: Pointer) -> bool {
        matches!(pointer.phase, PointerPhase::Down)
            && self.session().is_some_and(|game| {
                let values = game.hud_values();
                let hud = self.hud.as_ref();
                let actions = &game.project.manifest.actions;
                !hud.is_some_and(|hud| hud.captures(values))
                    && actions.iter().any(|action| action == "interact")
            })
    }

    /// The mouse capture the game asked for since the last call.
    pub fn take_capture(&mut self) -> Option<bool> {
        self.capture.take()
    }

    /// Open or close the controls menu. The game loses its contacts first.
    pub fn show_controls(&mut self, open: bool) {
        if open && !self.controls.is_open() {
            self.cancel_pointers();
        }
        self.controls.show(open);
    }

    /// A key of a hardware keyboard. F1 opens and closes the controls menu.
    pub fn key(&mut self, code: &str, text: &str, down: bool, repeat: bool) {
        if code == "F1" && self.controls.configurable() {
            if down && !repeat {
                self.show_controls(!self.controls.is_open());
            }
        } else {
            self.controls.key(code, text, down, repeat);
        }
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
            self.frees_mouse = false;
        }
        // A menu needs the cursor back when it appears.
        let hud = self.hud.as_ref();
        let frees = hud.is_some_and(|hud| hud.frees_mouse(game.hud_values()));
        if frees && !self.frees_mouse {
            self.capture = Some(false);
        }
        self.frees_mouse = frees;
        if !self.controls.is_ready()
            && let Err(error) = self.controls.open(&game.project, &*self.storage)?
        {
            let error = error.context("saved controls could not be loaded");
            self.game
                .write_log(Level::Warning, "input", &format!("{error:#}"));
        }
        let Some(game) = self.game.session() else {
            return Ok(false);
        };
        if !self.checkpoint_opened {
            let save_id = game.project.manifest.save_id.as_deref();
            match NativeCheckpoint::open(&*self.storage, save_id) {
                Ok(checkpoint) => self.checkpoint = checkpoint,
                Err(error) => self.environment(UNSAVED, "saves", &error),
            }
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
        if advanced {
            self.finish_tick(audio)?;
        }
        Ok(true)
    }

    fn finish_tick<A: AudioSink>(&mut self, audio: Option<&mut A>) -> Result<()> {
        let Some(game) = self.game.session() else {
            return Ok(());
        };
        let saved = match (&game.frame.checkpoint, &mut self.checkpoint) {
            (Some(payload), Some(checkpoint)) => checkpoint.save(payload),
            _ => Ok(()),
        };
        let mut played = Ok(());
        let mut dropped = false;
        let mut stopped = None;
        let mut decoded = None;
        if let Some(audio) = audio {
            played = native_audio::submit(audio, game);
            dropped = audio.take_dropped() > 0;
            stopped = audio.take_failure();
            decoded = Some(audio.decoded_bytes());
        }
        let hud = self.hud_check.check(game);
        if let Some(bytes) = decoded {
            self.game.track_audio(bytes);
        }
        if let Err(error) = saved {
            self.environment(UNSAVED, "saves", &error);
        }
        if let Err(error) = played {
            let defect = error.downcast_ref::<Defect>();
            if defect.is_some_and(|defect| defect.code == Defect::POOL) {
                dropped = true;
            } else {
                self.environment(SILENT, "audio", &error);
            }
        }
        if let Some(error) = stopped {
            self.environment(SILENT, "audio", &anyhow::anyhow!(error));
        }
        if dropped {
            self.game.pool_overflow(Pool::Audio);
        }
        if std::mem::take(&mut self.dropped_pointers) {
            self.game.pool_overflow(Pool::Input);
        }
        hud.and_then(|()| self.game.check_pools())
    }

    fn step_lifecycle(&mut self, viewport: Option<Viewport>) -> Result<()> {
        // Releasing the held contacts belongs to the same change.
        let cancelled = self
            .pointers
            .iter()
            .take_while(|pointer| matches!(pointer.phase, PointerPhase::Cancel))
            .count();
        let pointers = self.pointers.drain(..cancelled).collect();
        let input = Input {
            lifecycle: self.lifecycle.take(),
            viewport,
            calendar: calendar(),
            pointers,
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
        self.controls.clear();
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
            self.clock_stopped = true;
        }
    }

    pub fn hud_layout(&self, display: Display) -> Result<Option<HudLayout>> {
        let (Some(hud), Some(game)) = (&self.hud, self.game.session()) else {
            return Ok(None);
        };
        hud.layout_localized(
            display.viewport,
            display.hud_scale,
            game.hud_values(),
            game.project.manifest.localization.as_ref(),
            Some(&game.frame.locale),
            self.controls.mapper(),
        )
        .map(Some)
    }

    /// The HUD to draw, with the controls menu when it is open.
    pub fn shown_hud(&mut self, display: Display) -> Result<Option<HudLayout>> {
        let hud = self.hud_layout(display)?;
        let has_button = self.hud.as_ref().is_some_and(HudDocument::opens_controls);
        self.controls.decorate(hud, display, has_button)
    }

    pub fn queue_pointer(&mut self, pointer: Pointer) {
        if self.active {
            match pointer.phase {
                PointerPhase::Down => {
                    self.held.insert(pointer.id);
                    self.touch = self.touches.values().any(|id| *id == pointer.id);
                }
                PointerPhase::Up | PointerPhase::Cancel => {
                    self.held.remove(&pointer.id);
                }
                PointerPhase::Move => {}
            }
            self.dropped_pointers |= !queue(&mut self.pointers, pointer);
        }
    }

    pub fn queue_touch(&mut self, touch: Touch) {
        let (id, phase) = match touch.phase {
            PointerPhase::Down => {
                let id = self.next_touch;
                self.next_touch = self.next_touch.wrapping_add(1).max(2);
                self.touches.insert(touch.id, id);
                (Some(id), PointerPhase::Down)
            }
            PointerPhase::Move => (self.touches.get(&touch.id).copied(), PointerPhase::Move),
            PointerPhase::Up => (self.touches.remove(&touch.id), PointerPhase::Up),
            PointerPhase::Cancel => (self.touches.remove(&touch.id), PointerPhase::Cancel),
        };
        if let Some(id) = id {
            self.queue_pointer(Pointer {
                id,
                phase,
                x: touch.x,
                y: touch.y,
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

/// Keep only the latest position of each moving contact. A release is always queued, or the game would keep the contact held.
/// Returns whether the event was kept.
fn queue(pointers: &mut VecDeque<Pointer>, pointer: Pointer) -> bool {
    if matches!(pointer.phase, PointerPhase::Move)
        && let Some(last) = pointers.iter_mut().rev().find(|last| last.id == pointer.id)
        && matches!(last.phase, PointerPhase::Move)
    {
        *last = pointer;
    } else if pointers.len() < MAX_QUEUED_POINTERS
        || matches!(pointer.phase, PointerPhase::Up | PointerPhase::Cancel)
    {
        pointers.push_back(pointer);
    } else {
        return false;
    }
    true
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;
    use crate::native_checkpoint::SqliteStorage;
    use rgine_runtime::{AudioMixer, Project};
    use std::{rc::Rc, sync::Arc};

    const SCRIPT: &str = r#"
fn update(state, event) {
    if event.phase == "enter" { state = #{ticks:0, moves:0, suspends:0, resumes:0, cancels:0}; }
    if event.input.saved != () { state.restored = event.input.saved.ticks; }
    for pointer in event.input.pointers {
        if pointer.phase == "move" { state.moves += 1; }
        if pointer.phase == "cancel" { state.cancels += 1; }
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
        host_with(data, SCRIPT, BuildMode::Development)
    }

    fn host_with(data: &std::path::Path, script: &str, mode: BuildMode) -> Result<NativeHost> {
        host_from(data, mode, room(script))
    }

    fn room(script: &str) -> BTreeMap<&str, &str> {
        BTreeMap::from([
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
            ("room.rhai", script),
        ])
    }

    fn host_from(
        data: &std::path::Path,
        mode: BuildMode,
        files: BTreeMap<&str, &str>,
    ) -> Result<NativeHost> {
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
        Ok(NativeHost::new(
            game,
            Rc::new(SqliteStorage(data.to_owned())),
            mode,
        ))
    }

    #[test]
    fn a_capture_button_and_then_a_scene_click_ask_for_the_mouse() -> Result<()> {
        let mut files = room(
            r#"fn update(state, event) {
    if "start" in event.input.actions { return #{state:#{paused:false}, scene:"play"}; }
    if "menu" in event.input.actions { return #{state:#{paused:false}, scene:"room"}; }
    if "pause" in event.input.actions { state.paused = state.paused != true; }
    #{state:state}
}"#,
        );
        files.insert(
            "game.toml",
            r#"version = 1
name = "Capture"
description = "Mouse capture"
entry = "room"
actions = ["start", "menu", "pause", "interact"]
[scenes]
room = "room.json"
play = "play.json"
[assets.ui-room]
path = "room.html"
[assets.ui-play]
path = "play.html"
"#,
        );
        files.insert(
            "room.json",
            r#"{"version":1,"id":"room","script":"room.rhai"}"#,
        );
        files.insert(
            "room.html",
            "<button data-action='start' data-capture style='position:absolute;left:0;top:0;width:50px;height:50px'></button>",
        );
        files.insert(
            "play.json",
            r#"{"version":1,"id":"play","script":"room.rhai"}"#,
        );
        files.insert(
            "play.html",
            "<section data-visible='paused' style='position:absolute;left:0;top:0;width:90px;height:90px'><button data-action='pause' data-capture style='position:absolute;left:0;top:0;width:50px;height:50px'></button></section>",
        );
        let data = tempfile::tempdir()?;
        let mut host = host_from(data.path(), BuildMode::Development, files)?;
        let mut asked = |id, x, action: Option<&str>| -> Result<Option<bool>> {
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                host.queue_pointer(Pointer {
                    id,
                    phase,
                    x,
                    y: 10.,
                });
            }
            if let Some(action) = action {
                host.controls.action(action);
            }
            let mut last = None;
            // Loading a scene takes a few ticks and some real time.
            for _ in 0..40 {
                let now = host.next_tick();
                advance(&mut host, now)?;
                std::thread::sleep(std::time::Duration::from_millis(1));
                last = host.take_capture().or(last);
            }
            Ok(last)
        };
        // Entering the menu frees the cursor, and only its button takes it.
        assert_eq!(asked(MOUSE + 1, 200., None)?, Some(false));
        assert_eq!(asked(MOUSE, 200., None)?, None);
        assert_eq!(asked(MOUSE, 10., None)?, Some(true));
        assert_eq!(asked(MOUSE, 200., None)?, Some(true));
        assert_eq!(asked(MOUSE + 1, 200., None)?, None);
        // A pause panel does the same while it is visible.
        assert_eq!(asked(MOUSE + 1, 200., Some("pause"))?, Some(false));
        assert_eq!(asked(MOUSE, 200., None)?, None);
        assert_eq!(asked(MOUSE, 10., None)?, Some(true));
        assert_eq!(asked(MOUSE, 200., None)?, Some(true));
        assert_eq!(asked(MOUSE + 1, 200., Some("menu"))?, Some(false));
        assert_eq!(asked(MOUSE + 1, 10., None)?, None);
        Ok(())
    }

    fn advance(host: &mut NativeHost, now: Instant) -> Result<bool> {
        host.advance(now, DISPLAY, None::<&mut AudioMixer>)
    }

    fn state(host: &NativeHost, key: &str) -> serde_json::Value {
        host.session().unwrap().frame.state[key].clone()
    }

    #[test]
    fn scripts_learn_whether_the_latest_press_was_a_touch() -> Result<()> {
        let script = "fn update(state, event) { #{state:#{touch:event.input.touch}} }";
        let data = tempfile::tempdir()?;
        let mut host = host_with(data.path(), script, BuildMode::Development)?;
        let mut touched = |press: &dyn Fn(&mut NativeHost)| -> Result<serde_json::Value> {
            press(&mut host);
            let now = host.next_tick();
            host.advance(now, DISPLAY, None::<&mut AudioMixer>)?;
            let game = host.game.session().expect("a loaded game");
            Ok(game.frame.state["touch"].clone())
        };
        let finger = |phase| Touch {
            id: 7,
            phase,
            x: 10.,
            y: 10.,
        };
        let mouse = Pointer {
            id: 1,
            phase: PointerPhase::Down,
            x: 10.,
            y: 10.,
        };
        assert_eq!(touched(&|_| ())?, false);
        assert_eq!(
            touched(&|host| host.queue_touch(finger(PointerPhase::Down)))?,
            true
        );
        assert_eq!(
            touched(&|host| host.queue_touch(finger(PointerPhase::Up)))?,
            true
        );
        assert_eq!(touched(&|host| host.queue_pointer(mouse))?, false);
        Ok(())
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
        for id in 1..=2 {
            first.queue_pointer(Pointer {
                id,
                phase: PointerPhase::Down,
                x: 1.,
                y: 1.,
            });
        }
        first.suspend(None::<&mut AudioMixer>)?;
        first.suspend(None::<&mut AudioMixer>)?;
        assert_eq!(state(&first, "suspends"), 1);
        assert_eq!(state(&first, "cancels"), 2);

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

    /// Accepts every sound and drops it later, like a full device mixer.
    struct FullMixer;

    impl AudioSink for FullMixer {
        fn clear(&mut self) -> Result<()> {
            Ok(())
        }
        fn play_wav(&mut self, _: &[u8], _: f32, _: f32) -> Result<()> {
            Ok(())
        }
        fn play_wav_with_pitch(&mut self, _: &[u8], _: f32, _: f32, _: f32) -> Result<()> {
            Ok(())
        }
        fn play_spatial_wav(&mut self, _: &[u8], _: &rgine_runtime::SpatialVoice) -> Result<()> {
            Ok(())
        }
        fn sync_spatial_voices(&mut self, _: &[rgine_runtime::SpatialVoice]) -> Result<()> {
            Ok(())
        }
        fn sync_music(&mut self, _: Option<rgine_runtime::MusicTrack>) -> Result<()> {
            Ok(())
        }
        fn take_dropped(&mut self) -> usize {
            1
        }
    }

    #[test]
    fn dropped_sounds_stop_development_and_are_counted_in_release() -> Result<()> {
        for mode in [BuildMode::Development, BuildMode::Release] {
            let data = tempfile::tempdir()?;
            let mut host = host_with(data.path(), SCRIPT, mode)?;
            let now = host.next_tick();
            let result = host.advance(now, DISPLAY, Some(&mut FullMixer));
            match mode {
                BuildMode::Development => {
                    let error = result.unwrap_err();
                    assert_eq!(rgine_runtime::error_code(&error), Defect::POOL);
                    assert!(error.to_string().contains("audio pool is full"));
                }
                BuildMode::Release => assert!(result?),
            }
            let log = host.session().unwrap().log();
            assert!(log.records().any(|record| record.source == "audio"));
        }
        Ok(())
    }

    #[test]
    fn a_rejected_save_is_kept_and_play_continues() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut first = host(data.path())?;
        let start = first.next_tick();
        for tick in 0..=5 {
            advance(&mut first, start + TICK * tick)?;
        }
        first.suspend(None::<&mut AudioMixer>)?;
        drop(first);

        let picky = SCRIPT.replace(
            "state.restored = event.input.saved.ticks;",
            "throw \"unknown save version\";",
        );
        for mode in [BuildMode::Development, BuildMode::Release] {
            let mut host = host_with(data.path(), &picky, mode)?;
            let start = host.next_tick();
            assert!(!advance(&mut host, start)?);
            let restored = advance(&mut host, start + TICK);
            assert_eq!(restored.is_err(), mode == BuildMode::Development);
            assert_eq!(host.notice(), Some(UNSAVED));
            assert!(advance(&mut host, start + TICK * 2)?);
            assert_eq!(state(&host, "ticks"), 1);
            host.suspend(None::<&mut AudioMixer>)?;
        }

        let mut last = host(data.path())?;
        let start = last.next_tick();
        advance(&mut last, start)?;
        advance(&mut last, start + TICK)?;
        assert_eq!(state(&last, "restored"), 5);
        Ok(())
    }
}
