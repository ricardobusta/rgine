//! Simulation loop shared by the native players. A player owns its window,
//! surface and device events. The host owns ticks, HUD routing, checkpoints
//! and lifecycle delivery, so every native platform follows the same rules.
pub use crate::platform::Display;
use crate::{
    native_audio::{self, AudioSink},
    native_checkpoint::{NativeCheckpoint, open_saves},
    native_controls::NativeControls,
    platform::{SaveSlots, SharedStorage, Touch},
    ui_html::{HudDocument, HudSource, HudStateCheck, OPEN_CONTROLS},
    ui_layout::{HudControl, HudHeld, HudLayout, HudPointerRouter},
    ui_shape::FontSet,
};
use anyhow::{Result, ensure};
use rgine_runtime::{
    BuildMode, BundlePlayer, Defect, GpuWork, Input, Level, Lifecycle, Pointer, PointerPhase, Pool,
    Session, Viewport,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);
/// Ticks one displayed frame may run to catch up. Time beyond this is dropped,
/// so a long stall cannot make each following frame slower than the last.
const MAX_TICKS_PER_FRAME: u32 = 4;
const MAX_QUEUED_POINTERS: usize = 64;

pub const SILENT: &str = "Sound is unavailable";
const UNSAVED: &str = "New progress will not be saved";

/// The record of the selected language, as in the web player.
const LOCALE_SLOT: &str = "locale";
const LOCALE_VERSION: u32 = 2;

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
    /// When the load that the player now waits for began, and the latest tick.
    loading: Option<[Instant; 2]>,
    /// A scene was ready to show, so later loads happen over it.
    started: bool,
    hud_scene: Option<String>,
    hud: Option<HudDocument>,
    hud_router: HudPointerRouter,
    fonts: Option<Arc<FontSet>>,
    /// Fingers that look around on the scene, with their last place.
    drags: BTreeMap<u32, [f32; 2]>,
    /// The HUD shows a `data-look` element.
    aiming: bool,
    /// A language the game has not seen yet.
    locale: Option<String>,
    /// That language comes from the saves, so nothing shows in another first.
    restoring_locale: bool,
    locale_saves: Option<Box<dyn SaveSlots>>,
    pointers: VecDeque<Pointer>,
    held: BTreeSet<u32>,
    touches: BTreeMap<u64, u32>,
    next_touch: u32,
    touch: bool,
    dropped_pointers: bool,
    capture: Option<bool>,
    /// Whether the HUD showed an element that needs the cursor.
    frees_mouse: bool,
    captured: bool,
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
            loading: None,
            started: false,
            hud_scene: None,
            hud: None,
            hud_router: HudPointerRouter::default(),
            fonts: None,
            drags: BTreeMap::new(),
            aiming: false,
            locale: None,
            restoring_locale: false,
            locale_saves: None,
            pointers: VecDeque::new(),
            held: BTreeSet::new(),
            touches: BTreeMap::new(),
            next_touch: 2,
            touch: false,
            dropped_pointers: false,
            capture: None,
            frees_mouse: false,
            captured: false,
            active: true,
            lifecycle: None,
        }
    }

    pub fn tiers(&self) -> rgine_runtime::TierRange {
        self.game.tiers()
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

    /// The indicator of a load that takes noticeable time. It is `alone` when
    /// no scene shows behind it.
    pub fn loading_layout(&self, display: Display, alone: bool) -> Result<Option<HudLayout>> {
        let Some([began, now]) = self.loading.filter(|_| !alone || !self.started) else {
            return Ok(None);
        };
        let elapsed = now.saturating_duration_since(began);
        if elapsed < crate::loading::DELAY {
            return Ok(None);
        }
        let progress = self.game.progress().unwrap_or_default();
        crate::loading::layout(&self.game.loading(), elapsed, progress, alone, display).map(Some)
    }

    /// Take the renderer's report after a frame.
    pub fn track_gpu(&mut self, work: GpuWork) {
        self.game.track_gpu(work);
    }

    /// When the next tick is due.
    pub fn next_tick(&self) -> Instant {
        self.next
    }

    /// Show the moment between the last two ticks that `now` falls on. Returns
    /// whether anything moves there, so that another image is worth drawing.
    /// Only a display that refreshes faster than the simulation needs this.
    pub fn show_between(&mut self, now: Instant) -> bool {
        let left = self.next.saturating_duration_since(now);
        let moment = 1. - left.as_secs_f32() / TICK.as_secs_f32();
        self.game.show_between(moment)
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
                self.loading.get_or_insert([now; 2])[1] = now;
            } else {
                self.loading = None;
            }
        }
        if now >= self.next {
            self.next = now + TICK;
        }
        self.started |= ready;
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
            && !self.restoring_locale
    }

    fn input(&mut self, display: Display) -> Result<Input> {
        let Some(game) = self.game.session() else {
            return Ok(Input::default());
        };
        let mut pointers = Vec::new();
        let mut held = HudHeld::default();
        let mut boost = false;
        // A suspended game sees no input. Keep releases until it resumes.
        if !game.frame.suspended {
            let mapped = self.hud.as_ref().is_some_and(HudDocument::steers);
            let mut layout = if mapped || !self.pointers.is_empty() || self.hud_router.holds() {
                self.hud_layout(display)?
            } else {
                None
            };
            let control = |layout: &Option<HudLayout>, wanted: &dyn Fn(&HudControl) -> bool| {
                let nodes = layout.iter().flat_map(|layout| &layout.nodes);
                let mut controls = nodes.filter_map(|node| Some((node, node.control.as_ref()?)));
                controls
                    .find(|(_, control)| wanted(control))
                    .map(|(node, control)| (node.action.clone(), control.clone()))
            };
            let aim = control(&layout, &|control| matches!(control, HudControl::Aim(_)));
            let aim = match aim {
                Some((_, HudControl::Aim(action))) => Some(action),
                _ => None,
            };
            self.aiming = aim.is_some();
            self.hud_router.set_scale(
                game.project
                    .manifest
                    .hud_scale(display.viewport, display.hud_scale),
            );
            // These HUDs move with one hand and look around with the other.
            let pads = self
                .hud
                .as_ref()
                .is_some_and(|hud| hud.uses("data-move") || hud.uses("data-floating"));
            while let Some(pointer) = self.pointers.pop_front() {
                if self.controls.is_open() {
                    self.controls.pointer(display, &pointer);
                    // The game had this contact before the menu opened.
                    if matches!(pointer.phase, PointerPhase::Cancel) {
                        pointers.push(pointer);
                    }
                    continue;
                }
                let mouse = pointer.id == MOUSE;
                // A captured mouse has no place on the screen.
                let shown = layout.as_ref().filter(|_| !(mouse && self.captured));
                let routed = self.hud_router.route(shown, pointer);
                if let Some(tag) = routed.locale {
                    self.select_locale(tag);
                }
                if mouse && (routed.capture || routed.pointer.is_some() && self.looks_on(pointer)) {
                    self.capture = Some(true);
                }
                match routed.action.as_deref() {
                    Some(OPEN_CONTROLS) => {
                        self.show_controls(true);
                        layout = None;
                    }
                    Some(action) => self.controls.action(action),
                    None => {}
                }
                let Some(pointer) = routed.pointer else {
                    continue;
                };
                if !mouse && (pads || aim.is_some()) {
                    held.look = add(held.look, self.drag(pointer, display.hud_scale));
                    continue;
                }
                if matches!(pointer.phase, PointerPhase::Down) {
                    match &aim {
                        Some(action) if self.captured => self.controls.action(action),
                        // The first click only takes the mouse.
                        Some(_) => continue,
                        None if !mouse => self.controls.action("interact"),
                        None => {}
                    }
                }
                pointers.push(pointer);
            }
            let sampled = self.hud_router.sample(layout.as_ref());
            for action in &sampled.actions {
                self.controls.action(action);
            }
            held.movement = sampled.movement;
            held.look = add(held.look, sampled.look);
            boost = control(&layout, &|control| matches!(control, HudControl::Hold))
                .is_some_and(|(action, _)| action.as_deref() == Some("jump"));
        }
        let mut controls = self.controls.take(held.movement, held.look);
        // The web player's rules for a held jump key and for aiming with keys.
        if boost
            && controls.held.iter().any(|action| action == "jump")
            && !controls.actions.iter().any(|action| action == "jump")
        {
            controls.actions.push("jump".into());
        }
        if self.aiming {
            let turn = controls.movement.map(|axis| axis * AIM_SPEED);
            controls.look = add(controls.look, turn);
        }
        Ok(Input {
            saved: self.saved.take(),
            pointers,
            viewport: Some(display.viewport),
            touch: self.touch,
            calendar: calendar(),
            locale: self.locale.take(),
            ..controls
        })
    }

    /// Degrees that a finger on the scene turned the view, as on the web.
    fn drag(&mut self, pointer: Pointer, scale: f32) -> [f32; 2] {
        let place = [pointer.x, pointer.y];
        match pointer.phase {
            PointerPhase::Down => {
                self.drags.insert(pointer.id, place);
            }
            PointerPhase::Move => {
                if let Some(last) = self.drags.get_mut(&pointer.id) {
                    let [x, y] = std::mem::replace(last, place);
                    return [place[0] - x, y - place[1]].map(|way| way / scale * DRAG_LOOK);
                }
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                self.drags.remove(&pointer.id);
            }
        }
        [0.; 2]
    }

    /// Show the game in another language from the next tick on.
    fn select_locale(&mut self, tag: String) {
        let Some(game) = self.game.session() else {
            return;
        };
        let localization = game.project.manifest.localization.as_ref();
        if !localization.is_some_and(|localization| localization.locales.contains_key(&tag)) {
            return;
        }
        if let Some(saves) = &mut self.locale_saves {
            let record = serde_json::json!({"tag": tag});
            if let Err(error) = saves.replace(LOCALE_SLOT, LOCALE_VERSION, &record) {
                let error = error.context("the language could not be saved");
                self.game
                    .write_log(Level::Warning, "saves", &format!("{error:#}"));
            }
        }
        self.locale = Some(tag);
    }

    /// The language that the player chose in an earlier run.
    fn restore_locale(&mut self) -> Result<()> {
        let Some(game) = self.game.session() else {
            return Ok(());
        };
        let manifest = &game.project.manifest;
        let Some(localization) = &manifest.localization else {
            return Ok(());
        };
        self.locale_saves = open_saves(&*self.storage, manifest.save_id.as_deref())?;
        let saves = self.locale_saves.as_ref();
        let Some((version, record)) = saves.map(|s| s.load(LOCALE_SLOT)).transpose()?.flatten()
        else {
            return Ok(());
        };
        ensure!(
            version == LOCALE_VERSION,
            "unsupported language record version {version}"
        );
        // An update of the game can remove a language.
        let tag = record["tag"].as_str().unwrap_or_default();
        if tag != game.frame.locale && localization.locales.contains_key(tag) {
            self.locale = Some(tag.to_owned());
            self.restoring_locale = true;
        }
        Ok(())
    }

    /// Whether a mouse press on the scene starts looking around, as in the
    /// browser. A menu with a capture button waits for that button.
    fn looks_on(&self, pointer: Pointer) -> bool {
        matches!(pointer.phase, PointerPhase::Down)
            && !self.captured
            && self.session().is_some_and(|game| {
                let values = game.hud_values();
                let hud = self.hud.as_ref();
                let actions = &game.project.manifest.actions;
                !game.project.scenes[&game.frame.scene].free_mouse
                    && !hud.is_some_and(|hud| hud.captures(values))
                    && (self.aiming || actions.iter().any(|action| action == "interact"))
            })
    }

    /// Tell the host whether the window holds the mouse.
    pub fn set_captured(&mut self, captured: bool) {
        self.captured = captured;
    }

    /// A mouse button, with the browser's number. Returns whether a control or
    /// the menu uses it.
    pub fn mouse(&mut self, button: u8, down: bool) -> bool {
        // An aim has its own action for the first button.
        let aimed = button == 0 && down && self.aiming && !self.controls.is_open();
        !aimed && self.controls.mouse(button, down)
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
            self.drags.clear();
            if self.fonts.is_none() {
                self.fonts = Some(FontSet::of_project(&game.project)?);
            }
            let fonts = self.fonts.clone();
            let id = format!("ui-{}", game.frame.scene);
            self.hud = game
                .assets
                .payload(&id)
                .map(|bytes| HudDocument::parse(bytes, &game.project.manifest.actions))
                .transpose()?
                .map(|hud| match fonts {
                    Some(fonts) => hud.with_fonts(fonts),
                    None => hud,
                });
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
            if let Err(error) = self.restore_locale() {
                let error = error.context("the saved language could not be loaded");
                self.game
                    .write_log(Level::Warning, "saves", &format!("{error:#}"));
            }
        }
        if advanced && self.restoring && self.saved.is_none() {
            self.restoring = false;
        }
        if advanced && self.locale.is_none() {
            self.restoring_locale = false;
        }
        if self.restoring || self.restoring_locale {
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
            // The write of an earlier tick may have failed since.
            (None, Some(checkpoint)) => checkpoint.take_failure().map_or(Ok(()), Err),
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
        // The system may end the process as soon as this returns.
        let stored = self.checkpoint.as_mut().map(NativeCheckpoint::finish);
        if let Some(Err(error)) = stored {
            self.environment(UNSAVED, "saves", &error);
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
        let manifest = &game.project.manifest;
        let scale = manifest.hud_scale(display.viewport, display.hud_scale);
        let contacts = self.hud_router.contacts(scale);
        let source = HudSource {
            state: game.hud_values(),
            localization: game.project.manifest.localization.as_ref(),
            selected: Some(game.frame.locale.as_str()).filter(|tag| !tag.is_empty()),
            inputs: self.controls.mapper(),
            contacts: Some(&contacts),
        };
        hud.layout_native(display.viewport, scale, source).map(Some)
    }

    /// The HUD to draw, with the controls menu when it is open.
    pub fn shown_hud(&mut self, display: Display) -> Result<Option<HudLayout>> {
        let hud = self.hud_layout(display)?;
        let has_button = self.hud.as_ref().is_some_and(HudDocument::opens_controls);
        let hud = self.controls.decorate(hud, display, has_button)?;
        let Some(loading) = self.loading_layout(display, false)? else {
            return Ok(hud);
        };
        let mut hud = hud.unwrap_or_default();
        hud.nodes.extend(loading.nodes);
        Ok(Some(hud))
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
        self.drags.clear();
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

/// Degrees for each authored pixel that a finger drags over the scene.
const DRAG_LOOK: f32 = 0.25;
/// Degrees that a movement key turns an aim in one tick.
const AIM_SPEED: f32 = 1.5;

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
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
        host_reading(data, mode, files, |_| {})
    }

    /// Calls `before` with the path of each file that is read.
    fn host_reading(
        data: &std::path::Path,
        mode: BuildMode,
        files: BTreeMap<&str, &str>,
        before: impl Fn(&str) + Send + Sync + 'static,
    ) -> Result<NativeHost> {
        let project = Project::read(|path| Ok(files[path].as_bytes().to_vec()))?;
        let hashes: BTreeMap<_, _> = files
            .keys()
            .map(|path| (*path, project.source_hash(path).to_hex().to_string()))
            .collect();
        let index = serde_json::from_value(serde_json::json!({"files":hashes, "grids":{}}))?;
        let blobs: BTreeMap<_, (String, Arc<[u8]>)> = project
            .sources
            .iter()
            .map(|(path, bytes)| {
                let hash = *project.source_hash(path).as_bytes();
                (hash, (path.clone(), bytes.clone()))
            })
            .collect();
        let game = BundlePlayer::open(&index, 1, move |hash| {
            let (path, bytes) = &blobs[hash.as_bytes()];
            before(path);
            Ok(bytes.clone())
        })?;
        Ok(NativeHost::new(
            game,
            Rc::new(SqliteStorage(data.to_owned())),
            mode,
        ))
    }

    #[test]
    fn a_slow_load_shows_its_progress_until_the_scene_is_ready() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut files = room(SCRIPT);
        let settings = "[loading]\nindicator = \"bar\"\n[assets.ui-room]\npath = \"room.html\"\n";
        let manifest = format!("{}\n{settings}", files["game.toml"]);
        files.insert("game.toml", &manifest);
        files.insert(
            "room.json",
            r#"{"version":1,"id":"room","script":"room.rhai","required":["ui-room"]}"#,
        );
        files.insert("room.html", "<p>Ready</p>");
        let gate = Arc::new(std::sync::Mutex::new(()));
        let closed = gate.lock().unwrap();
        let mut host = host_reading(data.path(), BuildMode::Development, files, {
            let gate = gate.clone();
            move |path| drop((path == "room.html").then(|| gate.lock()))
        })?;
        let now = host.next_tick();
        assert!(!advance(&mut host, now)?);
        // A short load shows nothing.
        assert!(host.loading_layout(DISPLAY, true)?.is_none());
        assert!(!advance(
            &mut host,
            now + std::time::Duration::from_millis(200)
        )?);
        let shown = host.loading_layout(DISPLAY, true)?.expect("an indicator");
        assert!(shown.nodes.len() > 1);
        drop(closed);
        for _ in 0..2000 {
            let now = host.next_tick();
            if advance(&mut host, now)? {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(host.session().is_some());
        assert!(host.loading_layout(DISPLAY, true)?.is_none());
        Ok(())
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

    const PADS: &str = "<style>
button,div{position:absolute;width:100px;height:100px;top:0}
</style><button data-locale='pt' style='left:0'>PT</button>\
<button data-button='hold' data-action='jump' style='left:100px'>Jump</button>\
<div data-stick='move' style='left:200px'></div>\
<button data-move='KeyD' data-visible='pads' style='left:0;top:100px;height:40px'>R</button>";

    /// A game that shows what it received, with the HUD.
    fn pads(data: &std::path::Path, hud: &str) -> Result<NativeHost> {
        pads_in(
            data,
            hud,
            r#"{"version":1,"id":"room","script":"room.rhai"}"#,
        )
    }

    fn pads_in(data: &std::path::Path, hud: &str, scene: &str) -> Result<NativeHost> {
        let mut files = room(
            r#"fn update(state, event) {
    if event.phase == "enter" { state = #{jumps:0, interacts:0}; }
    if "jump" in event.input.actions { state.jumps += 1; }
    if "interact" in event.input.actions { state.interacts += 1; }
    state.movement = event.input.movement;
    state.look = event.input.look;
    state.pointers = event.input.pointers.len();
    state.pads = state.jumps < 100;
    #{state:state}
}"#,
        );
        files.insert(
            "game.toml",
            r#"version = 1
name = "Pads"
description = "Touch controls"
entry = "room"
save_id = "rgine.pads"
actions = ["jump", "interact"]
[localization]
default = "en"
fallback = "en"
[localization.locales.en]
direction = "ltr"
messages = {}
[localization.locales.pt]
direction = "ltr"
messages = {}
[scenes]
room = "room.json"
[assets.ui-room]
path = "room.html"
"#,
        );
        files.insert("room.html", hud);
        files.insert("room.json", scene);
        host_from(data, BuildMode::Development, files)
    }

    /// Load the game up to its first frame.
    fn start(host: &mut NativeHost) -> Result<()> {
        for _ in 0..1000 {
            let now = host.next_tick();
            if advance(host, now)? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        anyhow::bail!("the game did not start")
    }

    fn locale(host: &NativeHost) -> &str {
        host.session().map_or("", |game| &game.frame.locale)
    }

    fn touch(host: &mut NativeHost, id: u64, phase: PointerPhase, x: f32, y: f32) -> Result<()> {
        host.queue_touch(Touch { id, phase, x, y });
        let now = host.next_tick();
        advance(host, now)?;
        Ok(())
    }

    #[test]
    fn a_language_button_changes_the_game_and_the_next_run() -> Result<()> {
        use PointerPhase::{Down, Up};
        let data = tempfile::tempdir()?;
        let mut first = pads(data.path(), PADS)?;
        start(&mut first)?;
        assert_eq!(locale(&first), "en");
        touch(&mut first, 1, Down, 50., 50.)?;
        assert_eq!(locale(&first), "en");
        touch(&mut first, 1, Up, 50., 50.)?;
        assert_eq!(locale(&first), "pt");
        drop(first);

        let mut next = pads(data.path(), PADS)?;
        start(&mut next)?;
        // Nothing shows in the other language first.
        assert_eq!(locale(&next), "pt");
        Ok(())
    }

    #[test]
    fn sticks_and_held_buttons_act_in_every_tick() -> Result<()> {
        use PointerPhase::{Down, Move, Up};
        let data = tempfile::tempdir()?;
        let mut host = pads(data.path(), PADS)?;
        start(&mut host)?;
        let number = |host: &NativeHost, key: &str, axis: usize| {
            state(host, key)[axis].as_f64().unwrap() as f32
        };
        // One finger holds the button while another moves the stick.
        touch(&mut host, 1, Down, 150., 50.)?;
        touch(&mut host, 2, Down, 250., 50.)?;
        touch(&mut host, 2, Move, 250., 0.)?;
        assert_eq!(state(&host, "jumps"), 3);
        assert_eq!(number(&host, "movement", 0), 0.);
        assert_eq!(number(&host, "movement", 1), 1.);
        // Both leave their controls and still hold them.
        touch(&mut host, 1, Move, 10., 170.)?;
        touch(&mut host, 2, Move, 319., 50.)?;
        assert_eq!(state(&host, "jumps"), 5);
        assert_eq!(number(&host, "movement", 0), 1.);
        assert_eq!(state(&host, "pointers"), 0);
        touch(&mut host, 1, Up, 10., 170.)?;
        touch(&mut host, 2, Up, 319., 50.)?;
        assert_eq!(state(&host, "jumps"), 5);
        assert_eq!(number(&host, "movement", 0), 0.);
        // A direction pad moves, and a finger on the scene looks around.
        touch(&mut host, 1, Down, 50., 120.)?;
        assert_eq!(number(&host, "movement", 0), 1.);
        touch(&mut host, 2, Down, 200., 150.)?;
        touch(&mut host, 2, Move, 220., 140.)?;
        assert_eq!(number(&host, "look", 0), 5.);
        assert_eq!(number(&host, "look", 1), 2.5);
        assert_eq!(state(&host, "interacts"), 0);
        // Losing the window releases everything.
        host.suspend(None::<&mut AudioMixer>)?;
        host.resume();
        let now = host.next_tick();
        advance(&mut host, now)?;
        assert_eq!(number(&host, "movement", 0), 0.);
        Ok(())
    }

    #[test]
    fn a_floating_stick_starts_where_the_finger_lands() -> Result<()> {
        use PointerPhase::{Down, Move, Up};
        let data = tempfile::tempdir()?;
        let hud = "<style>button{position:absolute;left:0;top:0;width:40px;height:40px}</style>\
<div data-stick='move' data-floating data-deadzone='0'></div>\
<button data-button='press' data-action='jump'>Jump</button>";
        let mut host = pads(data.path(), hud)?;
        start(&mut host)?;
        let pair = |host: &NativeHost, key: &str| {
            let value = state(host, key);
            [0, 1].map(|axis| value[axis].as_f64().unwrap() as f32)
        };
        // The landing place is the middle, wherever it is in the left half.
        touch(&mut host, 1, Down, 60., 150.)?;
        assert_eq!(pair(&host, "movement"), [0., 0.]);
        touch(&mut host, 1, Move, 82., 150.)?;
        assert_eq!(pair(&host, "movement"), [0.5, 0.]);
        // The other half looks around at the same time.
        touch(&mut host, 2, Down, 250., 100.)?;
        touch(&mut host, 2, Move, 270., 90.)?;
        assert_eq!(pair(&host, "look"), [5., 2.5]);
        assert_eq!(pair(&host, "movement"), [0.5, 0.]);
        // The anchor stays where it is when the finger goes far.
        touch(&mut host, 1, Move, 60., 0.)?;
        assert_eq!(pair(&host, "movement"), [0., 1.]);
        touch(&mut host, 1, Move, 60., 172.)?;
        assert_eq!(pair(&host, "movement"), [0., -0.5]);
        touch(&mut host, 1, Up, 60., 172.)?;
        assert_eq!(pair(&host, "movement"), [0., 0.]);
        assert_eq!(state(&host, "interacts"), 0);
        // A button over the area keeps its own presses.
        touch(&mut host, 3, Down, 20., 20.)?;
        assert_eq!(state(&host, "jumps"), 1);
        assert_eq!(pair(&host, "movement"), [0., 0.]);
        Ok(())
    }

    // The web test in tools/test-ui-scale.mjs expects the same places.
    #[test]
    fn a_ui_scale_enlarges_the_hud_and_its_controls() -> Result<()> {
        use PointerPhase::{Down, Move};
        let mut files = room(
            r#"fn update(state, event) {
    state.movement = event.input.movement;
    #{state:state}
}"#,
        );
        files.insert(
            "game.toml",
            r#"version = 1
name = "Scale"
description = "UI scale"
entry = "room"
actions = []
[ui_scale]
width = 400
height = 800
lock = "short"
[scenes]
room = "room.json"
[assets.ui-room]
path = "room.html"
"#,
        );
        files.insert(
            "room.json",
            r#"{"version":1,"id":"room","script":"room.rhai","required":["ui-room"]}"#,
        );
        files.insert(
            "room.html",
            "<style>.card,.wide,.phone{position:absolute}
.card{left:20px;top:10px;width:100px;height:50px;display:flex}
.wide{left:0;top:100px;width:50vw;height:10vh}
.phone{display:none;left:0;top:200px;width:10px;height:10px}
@media(max-width:450px){.phone{display:block}}</style>
<div data-stick='move' data-floating data-deadzone='0'></div>
<div class='card' aria-label='card'></div><div class='wide' aria-label='wide'></div>
<div class='phone' aria-label='phone'></div>",
        );
        let data = tempfile::tempdir()?;
        let mut host = host_from(data.path(), BuildMode::Development, files)?;
        // A tablet of 800 by 1200 logical pixels, with two physical pixels in each.
        let tablet = Display {
            viewport: Viewport {
                width: 1600,
                height: 2400,
                insets: [0; 4],
            },
            hud_scale: 2.,
        };
        let step = |host: &mut NativeHost| -> Result<()> {
            let now = host.next_tick();
            host.advance(now, tablet, None::<&mut AudioMixer>)?;
            Ok(())
        };
        start(&mut host)?;
        let places = |host: &NativeHost, display| -> Result<Vec<[f32; 4]>> {
            let layout = host.hud_layout(display)?.unwrap();
            Ok(layout
                .nodes
                .iter()
                .map(|node| node.rect.as_array())
                .collect())
        };
        let shown = places(&host, tablet)?;
        for place in [
            [80., 40., 400., 200.],
            [0., 400., 800., 240.],
            [0., 800., 40., 40.],
        ] {
            assert!(shown.contains(&place), "{place:?} is not in {shown:?}");
        }
        // On the phone it was designed for, the HUD has its authored size.
        let phone = Display {
            viewport: Viewport {
                width: 400,
                height: 800,
                insets: [0; 4],
            },
            hud_scale: 1.,
        };
        assert!(places(&host, phone)?.contains(&[20., 10., 100., 50.]));
        // The stick needs the same authored distance to its full strength.
        for (phase, x) in [(Down, 400.), (Move, 488.)] {
            host.queue_touch(Touch {
                id: 1,
                phase,
                x,
                y: 1600.,
            });
        }
        step(&mut host)?;
        assert_eq!(state(&host, "movement")[0], 0.5);
        Ok(())
    }

    #[test]
    fn an_aim_acts_only_while_the_mouse_is_captured() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut host = pads(data.path(), "<div data-look='jump'></div>")?;
        start(&mut host)?;
        let click = |host: &mut NativeHost, captured| -> Result<Option<bool>> {
            host.set_captured(captured);
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                host.mouse(0, matches!(phase, PointerPhase::Down));
                host.queue_pointer(Pointer {
                    id: MOUSE,
                    phase,
                    x: 200.,
                    y: 100.,
                });
            }
            let now = host.next_tick();
            advance(host, now)?;
            Ok(host.take_capture())
        };
        assert_eq!(click(&mut host, false)?, Some(true));
        assert_eq!(state(&host, "jumps"), 0);
        assert_eq!(click(&mut host, true)?, None);
        assert_eq!(state(&host, "jumps"), 1);
        Ok(())
    }

    #[test]
    fn a_scene_with_a_free_mouse_gets_the_click() -> Result<()> {
        let data = tempfile::tempdir()?;
        let scene = r#"{"version":1,"id":"room","script":"room.rhai","free_mouse":true}"#;
        let mut host = pads_in(data.path(), "<div>Shop</div>", scene)?;
        start(&mut host)?;
        host.queue_pointer(Pointer {
            id: MOUSE,
            phase: PointerPhase::Down,
            x: 200.,
            y: 100.,
        });
        let now = host.next_tick();
        advance(&mut host, now)?;
        assert_eq!(host.take_capture(), None);
        assert_eq!(state(&host, "pointers"), 1);
        Ok(())
    }

    fn advance(host: &mut NativeHost, now: Instant) -> Result<bool> {
        host.advance(now, DISPLAY, None::<&mut AudioMixer>)
    }

    #[test]
    fn a_fast_display_shows_the_moment_between_two_ticks() -> Result<()> {
        let data = tempfile::tempdir()?;
        let mut host = host_with(
            data.path(),
            r#"fn update(state, event) {
    if event.phase == "enter" || event.input.lifecycle != () { return #{state:#{}}; }
    #{state:state, camera:[event.tick.to_float(), 0.0, 0.0, 0.0, 0.0]}
}"#,
            BuildMode::Development,
        )?;
        let start = Instant::now();
        // Loading and the save slot take the first ticks.
        let mut now = start;
        for _ in 0..600 {
            advance(&mut host, now)?;
            if host.session().is_some_and(|game| game.frame.tick >= 3) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
            now += TICK;
        }
        let eye = |host: &NativeHost| {
            let game = host.session().unwrap();
            let scene = &game.project.scenes[&game.frame.scene];
            game.shown_camera(scene.main_view()).0.x
        };
        let tick = host.session().unwrap().frame.tick as f32;
        assert!(tick >= 3.);
        assert_eq!(eye(&host), tick);
        // The last tick ran at `now`, and the next one is not due yet.
        assert!(host.show_between(now));
        assert_eq!(eye(&host), tick - 1.);
        let later = now + TICK / 2;
        assert!(!advance(&mut host, later)?);
        assert!(host.show_between(later));
        assert!((eye(&host) - (tick - 0.5)).abs() < 1e-3);
        Ok(())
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
