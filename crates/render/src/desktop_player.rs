use crate::{
    DesktopSurface,
    native_gamepads::Gamepads,
    native_system::{copy_text, system_dialog},
    touch,
};
use anyhow::{Context, Result, ensure};
use rgine_host::{
    native_audio,
    native_checkpoint::{NativeCheckpoint, SqliteStorage},
    native_failure::{Choice, NativeGame, catch},
    native_host::{MOUSE, SILENT},
    platform::{Display, Graphics},
    ui_layout::HudLayout,
};
use rgine_runtime::{
    AudioMixer, AudioOutput, BundlePlayer, Gamepad, Input, InputMapper, Pointer, PointerPhase,
    StreamIndex, Viewport,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

fn default_data_dir() -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        return Ok(PathBuf::from(
            std::env::var_os("LOCALAPPDATA").context("missing local app data path")?,
        )
        .join("Rgine"));
    }
    let user_dir = PathBuf::from(std::env::var_os("HOME").context("missing home directory")?);
    if cfg!(target_os = "macos") {
        Ok(user_dir.join("Library/Application Support/Rgine"))
    } else if cfg!(target_os = "ios") {
        Ok(user_dir.join("Documents/Rgine"))
    } else {
        Ok(std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_dir.join(".local/share"))
            .join("rgine"))
    }
}

#[derive(Deserialize)]
struct Package {
    name: String,
    revision: String,
    #[serde(flatten)]
    index: StreamIndex,
}

pub fn run() -> Result<()> {
    rgine_runtime::install_panic_hook();
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let count: u32 = if mode.is_some() {
        args.next().context("expected frame count")?.parse()?
    } else {
        0
    };
    let mut data_dir = None;
    let mut held_keys = None;
    let mut pads = None;
    let mut probe_audio = false;
    let mut hud_tap = false;
    while let Some(option) = args.next() {
        match option.as_str() {
            "--data-dir" if mode.as_deref() == Some("--probe-ticks") && data_dir.is_none() => {
                data_dir = Some(PathBuf::from(
                    args.next().context("expected data directory")?,
                ))
            }
            "--held-keys" if mode.as_deref() == Some("--probe-ticks") && held_keys.is_none() => {
                let codes = args.next().context("expected held key codes")?;
                ensure!(!codes.is_empty(), "expected held key codes");
                held_keys = Some(codes.split(',').map(str::to_owned).collect::<BTreeSet<_>>());
            }
            "--pads" if mode.as_deref() == Some("--probe-ticks") && pads.is_none() => {
                let path = args.next().context("expected a controller script")?;
                pads = Some(serde_json::from_slice::<PadScript>(&fs::read(path)?)?);
            }
            "--probe-audio" if mode.as_deref() == Some("--probe-ticks") && !probe_audio => {
                probe_audio = true
            }
            "--hud-tap" if mode.as_deref() == Some("--window-frames") && !hud_tap => hud_tap = true,
            _ => anyhow::bail!("unknown or repeated player option {option}"),
        }
    }
    let data_dir = match data_dir {
        Some(path) => path,
        None => default_data_dir()?,
    };
    ensure!(
        mode.is_none() || (1..=3600).contains(&count),
        "usage: rgine-player [--probe-ticks N [--data-dir PATH] [--held-keys CODES] [--pads FILE] [--probe-audio] | --window-frames N [--hud-tap]]"
    );
    ensure!(
        !hud_tap || count >= 4,
        "HUD tap probe needs at least four frames"
    );
    let resources = std::env::current_exe()?
        .parent()
        .context("missing bundle executable directory")?
        .join(if cfg!(target_os = "macos") {
            "../Resources"
        } else if cfg!(target_os = "ios") {
            ""
        } else {
            "../share/rgine"
        });
    let document = fs::read(resources.join("project.json"))?;
    let package: Package = serde_json::from_slice(&document)?;
    let index = package.index.clone();
    let open = move || {
        let resources = resources.clone();
        BundlePlayer::open(&index, 42, move |hash| {
            let file = resources.join(hash.to_hex().as_str());
            ensure!(
                file.symlink_metadata()?.is_file(),
                "expected a regular packed resource"
            );
            Ok(fs::read(file)?.into())
        })
    };
    if mode.as_deref() == Some("--probe-ticks") {
        return probe(
            &package,
            open()?,
            count,
            &data_dir,
            &held_keys.unwrap_or_default(),
            pads.as_ref(),
            probe_audio,
        );
    }
    ensure!(
        mode.is_none() || mode.as_deref() == Some("--window-frames"),
        "unknown player argument"
    );
    let name = package.name.clone();
    let result = catch(|| play(package, &document, data_dir, open, count, hud_tap));
    // The error window handles failures while a game runs. Without one, a
    // closed window would be the only sign that the start failed.
    if let Err(error) = &result
        && count == 0
        && !error.is::<ReportedErrors>()
    {
        system_dialog(&name, &format!("{error:#}"));
    }
    result
}

fn play(
    package: Package,
    document: &[u8],
    data_dir: PathBuf,
    open: impl Fn() -> Result<BundlePlayer> + 'static,
    count: u32,
    hud_tap: bool,
) -> Result<()> {
    let event_loop = EventLoop::new()?;
    // Smoke runs write no log and keep no crash marker.
    let log_dir = (count == 0).then_some(data_dir.as_path());
    let game = NativeGame::new(
        document,
        &package.name,
        Rc::new(SqliteStorage(data_dir.clone())),
        log_dir,
        open,
    )?;
    let (gamepads, unavailable) = Gamepads::open();
    if let Some(reason) = unavailable {
        eprintln!("Controllers unavailable: {reason}");
    }
    let mut app = Player {
        package,
        game,
        surface: None,
        audio: None,
        hud_tap,
        gamepads,
        cursor: PhysicalPosition::new(0., 0.),
        captured: false,
        frame_limit: count,
        presented: 0,
        refresh: None,
        between: None,
        placed: None,
        failure: None,
        silent: false,
        panic_tick: std::env::var("RGINE_PANIC_TICK")
            .ok()
            .and_then(|tick| tick.parse().ok()),
    };
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.failure {
        return Err(error);
    }
    ensure!(
        count == 0 || app.presented == count,
        "window closed before the smoke test completed"
    );
    app.game.finish()
}

fn wait(game: &mut BundlePlayer, mut state: Poll<()>) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(15);
    while state.is_pending() {
        ensure!(
            Instant::now() < until,
            "timed out starting or loading packed content"
        );
        std::thread::sleep(Duration::from_millis(1));
        state = game.poll()?;
    }
    Ok(())
}

/// Controllers of a probe run, for tests without devices. Each entry replaces
/// the connected controllers from its tick on.
#[derive(Deserialize)]
struct PadScript(Vec<PadStep>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PadStep {
    tick: u32,
    pads: Vec<ProbePad>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbePad {
    id: u32,
    #[serde(default)]
    down: BTreeSet<u16>,
    #[serde(default)]
    axes: [f32; 4],
}

impl PadScript {
    fn at(&self, tick: u32) -> Vec<Gamepad> {
        let step = self.0.iter().rev().find(|step| step.tick <= tick);
        step.map_or(&[][..], |step| &step.pads)
            .iter()
            .map(|pad| Gamepad {
                id: pad.id,
                name: format!("Probe {}", pad.id),
                standard: true,
                buttons: pad.down.iter().map(|button| (*button, 1.)).collect(),
                axes: (0..).zip(pad.axes).collect(),
            })
            .collect()
    }
}

fn probe(
    package: &Package,
    mut game: BundlePlayer,
    count: u32,
    data_dir: &std::path::Path,
    held_keys: &BTreeSet<String>,
    pads: Option<&PadScript>,
    probe_audio: bool,
) -> Result<()> {
    let entry = game.poll()?;
    wait(&mut game, entry)?;
    let save_id = game
        .session()
        .context("missing packaged session")?
        .project
        .manifest
        .save_id
        .as_deref();
    let mut checkpoint = NativeCheckpoint::open(&SqliteStorage(data_dir.to_owned()), save_id)?;
    let mut saved = checkpoint.as_mut().and_then(NativeCheckpoint::take_loaded);
    let session = game.session().context("missing packaged session")?;
    let mut mapper = InputMapper::new(&session.project.manifest, None)?;
    for key in held_keys {
        mapper.key(key, key, true, false);
    }
    let mut audio = probe_audio
        .then(|| AudioMixer::new(48_000, 32))
        .transpose()?;
    let mut peaks = [0.0f32; 2];
    for tick in 0..count {
        if let Some(script) = pads {
            mapper.gamepads(script.at(tick));
        }
        let state = game.step(&Input {
            saved: saved.take(),
            ..mapper.take()
        })?;
        wait(&mut game, state)?;
        if let Some(payload) = game
            .session()
            .and_then(|session| session.frame.checkpoint.as_ref())
            && let Some(checkpoint) = &mut checkpoint
        {
            checkpoint.save(payload)?;
            checkpoint.finish()?;
        }
        if let Some(audio) = &mut audio {
            let session = game.session().context("missing packaged session")?;
            native_audio::submit(audio, session)?;
            let mut block = [[0.0; 2]; 48_000 / rgine_runtime::TICK_RATE as usize];
            audio.render(&mut block);
            for frame in block {
                peaks[0] = peaks[0].max(frame[0].abs());
                peaks[1] = peaks[1].max(frame[1].abs());
            }
        }
    }
    let session = game.session().context("missing packaged session")?;
    let mut report = json!({"revision":package.revision,"snapshot":session.snapshot()});
    if audio.is_some() {
        report["audioProbe"] = json!({"peakLeft":peaks[0],"peakRight":peaks[1]});
    }
    println!("{}", report);
    Ok(())
}

/// The log and the error window already have the errors behind this one.
#[derive(Debug)]
struct ReportedErrors;

impl std::fmt::Display for ReportedErrors {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("the game stopped after a reported error")
    }
}

struct Player {
    package: Package,
    game: NativeGame,
    surface: Option<DesktopSurface>,
    audio: Option<AudioOutput>,
    hud_tap: bool,
    gamepads: Gamepads,
    cursor: PhysicalPosition<f64>,
    captured: bool,
    frame_limit: u32,
    presented: u32,
    /// The refresh interval of a display that is faster than the simulation.
    refresh: Option<Duration>,
    /// When to draw again before the next tick, while something moves.
    between: Option<Instant>,
    /// The HUD of the last tick, for the images until the next one.
    placed: Option<HudLayout>,
    failure: Option<anyhow::Error>,
    silent: bool,
    /// Panic once at this tick. Tests use it to check the error window.
    panic_tick: Option<u64>,
}

fn display(surface: &DesktopSurface) -> Display {
    let size = surface.size();
    Display {
        viewport: Viewport {
            width: size.width.max(1),
            height: size.height.max(1),
            insets: surface.safe_insets(),
        },
        hud_scale: surface.hud_scale_factor(),
    }
}

impl Player {
    fn queue_pointer(&mut self, phase: PointerPhase) {
        self.game.host.queue_pointer(Pointer {
            id: MOUSE,
            phase,
            x: self.cursor.x as f32,
            y: self.cursor.y as f32,
        });
    }

    /// Whether the project uses the mouse to look around. Its first click
    /// belongs to the window.
    fn captures_mouse(&self) -> bool {
        self.game.host.session().is_some_and(|game| {
            let actions = &game.project.manifest.actions;
            actions.iter().any(|action| action == "interact")
        })
    }

    fn capture(&mut self, enabled: bool) {
        if let Some(window) = self.surface.as_ref().map(DesktopSurface::window) {
            let grab = if enabled {
                window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
            } else {
                window.set_cursor_grab(CursorGrabMode::None)
            };
            if grab.is_ok() {
                self.captured = enabled;
                self.game.host.set_captured(enabled);
                window.set_cursor_visible(!enabled);
            }
        }
    }

    fn clear_input(&mut self) {
        self.game.host.controls.clear();
        self.capture(false);
    }

    fn focus(&mut self, on: bool) -> Result<()> {
        if on {
            self.game.host.resume();
            return Ok(());
        }
        self.clear_input();
        self.game.host.suspend(self.audio.as_mut())
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if let Some(on) = self.game.host.take_capture()
            && on != self.captured
        {
            self.capture(on);
        }
        let surface = self.surface.as_mut().context("missing window surface")?;
        let display = display(surface);
        if self.game.failures.is_open() {
            return self.game.draw_window(surface, display);
        }
        let host = &mut self.game.host;
        // Without focus the buttons belong to another window.
        if host.session().is_some_and(|game| !game.frame.suspended) {
            host.controls.gamepads(self.gamepads.poll());
        }
        let now = Instant::now();
        let ready = host.advance(now, display, self.audio.as_mut())?;
        if ready {
            // The window can move to another display. Probes count ticks.
            self.refresh = surface.fast_refresh().filter(|_| self.frame_limit == 0);
        }
        self.between = None;
        if let Some(refresh) = self.refresh
            && host.show_between(now)
        {
            // Presentation waits for the display. This only keeps a covered
            // window, which does not wait, from drawing without a pause.
            self.between = Some(now + refresh / 2);
        }
        if !ready && self.between.is_none() {
            return self.game.present_loading(surface, display);
        }
        if ready {
            let placed = self.game.host.shown_hud(display)?;
            let notice = self.game.host.notice().or(self.silent.then_some(SILENT));
            self.placed = self.game.failures.decorate(placed, display, notice)?;
        }
        let placed = &self.placed;
        let game = self
            .game
            .host
            .session()
            .context("missing packaged session")?;
        self.game.failures.follow(game);
        if self.panic_tick.is_some_and(|tick| game.frame.tick >= tick) {
            self.panic_tick = None;
            panic!("panic requested by RGINE_PANIC_TICK");
        }
        if surface.draw(game, placed.as_ref())? {
            self.presented = self.presented.saturating_add(1);
        }
        self.game.host.track_gpu(surface.gpu_work());
        let game = self
            .game
            .host
            .session()
            .context("missing packaged session")?;
        if self.hud_tap && self.presented == 1 {
            self.hud_tap = false;
            let button = placed
                .as_ref()
                .and_then(|layout| layout.nodes.iter().find(|node| node.action.is_some()))
                .context("HUD tap probe needs an action node")?;
            let x = button.rect.x + button.rect.width / 2.;
            let y = button.rect.y + button.rect.height / 2.;
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                self.game.host.queue_pointer(Pointer {
                    id: MOUSE,
                    phase,
                    x,
                    y,
                });
            }
            return Ok(());
        }
        if self.frame_limit != 0 && self.presented == self.frame_limit {
            let hud_pixels = placed
                .as_ref()
                .map(|hud| surface.hud_pixel_samples(game, hud))
                .transpose()?
                .unwrap_or_default();
            let hud_scale = game
                .project
                .manifest
                .hud_scale(display.viewport, display.hud_scale);
            let mut hud_layout = BTreeMap::new();
            let mut hud_actions = BTreeMap::new();
            if let Some(placed) = placed {
                for node in &placed.nodes {
                    if let Some(action) = &node.action {
                        hud_actions.insert(node.id.clone(), action.clone());
                    }
                    hud_layout.insert(node.id.clone(), node.rect.as_array());
                }
            }
            println!(
                "{}",
                json!({"revision":self.package.revision,"backend":surface.backend,"adapter":surface.adapter,"renderingTier":surface.tier(),
                "presentedFrames":self.presented,"mouseCaptured":self.captured,"scene":game.frame.scene,"tick":game.frame.tick,
                "viewport":game.frame.viewport,"state":game.frame.state,"hudScale":hud_scale,"hudLayout":hud_layout,"hudActions":hud_actions,
                "hudPixels":hud_pixels})
            );
            if cfg!(target_os = "ios") {
                // UIKit does not return from its main loop. Exit only for the explicit smoke probe.
                std::process::exit(0);
            }
            event_loop.exit();
        }
        Ok(())
    }

    /// Show a failure in the error window. Play stops until it is dismissed.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        if self.frame_limit != 0 {
            return self.stop(event_loop, error);
        }
        self.clear_input();
        if let Err(error) = self.game.fail(error, &mut self.surface) {
            return self.stop_with_dialog(event_loop, error);
        }
        match &self.surface {
            Some(surface) => surface.window().request_redraw(),
            None => {
                let error = anyhow::anyhow!("the game has no window");
                self.stop_with_dialog(event_loop, error);
            }
        }
    }

    fn stop_with_dialog(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.game.show_system_dialog(&error, system_dialog);
        self.stop(event_loop, error.context(ReportedErrors));
    }

    fn choose(&mut self, event_loop: &ActiveEventLoop, choice: Option<Choice>) {
        match choice {
            None => {}
            Some(Choice::Resume) => self.game.failures.close(),
            Some(Choice::Copy) => self.game.failures.copy(copy_text),
            Some(Choice::Quit) => {
                self.game.failures.close();
                self.quit(event_loop);
            }
            Some(Choice::Restart) => {
                if let Some(audio) = &mut self.audio {
                    let _ = audio.clear();
                }
                if let Err(error) = catch(|| self.game.restart()) {
                    self.fail(event_loop, error);
                }
            }
        }
        if let Some(surface) = &self.surface {
            surface.window().request_redraw();
        }
    }

    fn quit(&mut self, event_loop: &ActiveEventLoop) {
        if cfg!(target_os = "ios") {
            // UIKit does not return from its main loop.
            let failed = self.game.finish().is_err();
            std::process::exit(failed.into());
        }
        event_loop.exit();
    }

    fn stop(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        if cfg!(target_os = "ios") {
            eprintln!("iOS player failed: {error:#}");
            event_loop.set_control_flow(ControlFlow::Wait);
        }
        self.failure = Some(error);
        event_loop.exit();
    }
}

impl Player {
    /// The error window owns the input while it is open.
    fn window_input(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let Some(display) = self.surface.as_ref().map(display) else {
            return;
        };
        let failures = &mut self.game.failures;
        let choice = match event {
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                match event.physical_key {
                    PhysicalKey::Code(code) if !event.repeat || code != KeyCode::Enter => {
                        failures.key(&format!("{code:?}"))
                    }
                    _ => None,
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                failures.scroll(match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y * 3.) as isize,
                    MouseScrollDelta::PixelDelta(at) => -(at.y / 18.) as isize,
                });
                None
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                failures.pointer(display, None, position.x as f32, position.y as f32)
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let [x, y] = [self.cursor.x as f32, self.cursor.y as f32];
                failures.pointer(display, Some(state.is_pressed()), x, y)
            }
            WindowEvent::Touch(event) => failures.touch(display, touch(event)),
            WindowEvent::Focused(true) => {
                self.game.host.resume();
                None
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => None,
            _ => return,
        };
        self.choose(event_loop, choice);
    }
}

impl ApplicationHandler for Player {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.game.failures.set_running(true);
        self.game.host.resume();
        if self.surface.is_none() {
            let attributes = Window::default_attributes().with_title(&self.package.name);
            let attributes = if cfg!(target_os = "ios") {
                attributes
            } else {
                attributes.with_inner_size(LogicalSize::new(1280, 720))
            };
            let range = self.game.host.tiers();
            let created = event_loop
                .create_window(attributes)
                .map_err(anyhow::Error::from)
                .and_then(|window| DesktopSurface::new(Arc::new(window), range));
            match created {
                Ok(surface) => {
                    self.game.started(&surface);
                    self.surface = Some(surface);
                }
                Err(error) => {
                    self.stop_with_dialog(event_loop, error);
                    return;
                }
            }
            if self.frame_limit == 0 {
                self.audio = match AudioOutput::open(32) {
                    Ok(audio) => Some(audio),
                    Err(error) => {
                        eprintln!("Audio output unavailable: {error}");
                        self.silent = true;
                        None
                    }
                };
            }
        }
    }

    // iOS stops scheduling frames once the app leaves the foreground.
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = catch(|| self.focus(false)) {
            self.fail(event_loop, error);
        }
        self.game.failures.set_running(false);
    }

    // The game's last chance to save, whether the window or the system closes it.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if self.frame_limit == 0
            && self.failure.is_none()
            && let Err(error) = catch(|| self.focus(false))
        {
            // The log keeps the reason why the last save is missing.
            let error = error.context("The game could not save on exit");
            self.game.failures.report(&error, None, false);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.window().id() != id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = catch(|| self.frame(event_loop)) {
                    if self.game.failures.is_open() {
                        // The window itself could not be drawn.
                        self.stop_with_dialog(event_loop, error);
                    } else {
                        self.fail(event_loop, error);
                    }
                }
            }
            event if self.game.failures.is_open() => self.window_input(event_loop, event),
            WindowEvent::Focused(on) => {
                if let Err(error) = self.focus(on) {
                    self.fail(event_loop, error);
                }
            }
            #[cfg(target_os = "ios")]
            WindowEvent::Touch(event) => self.game.host.queue_touch(touch(event)),
            WindowEvent::CursorMoved { position, .. } if !self.captured => {
                self.cursor = position;
                self.queue_pointer(PointerPhase::Move);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let down = state.is_pressed();
                self.queue_pointer(if down {
                    PointerPhase::Down
                } else {
                    PointerPhase::Up
                });
                if !down || self.captured || !self.captures_mouse() {
                    self.game.host.mouse(0, down);
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                // The browser's numbers.
                let number = match button {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                    MouseButton::Back => 3,
                    MouseButton::Forward => 4,
                    MouseButton::Other(_) => return,
                };
                let down = state.is_pressed();
                let game = !down || self.captured || !self.captures_mouse();
                let host = &mut self.game.host;
                let open = host.controls.is_open();
                let used = (game || open) && host.mouse(number, down);
                // The right button captures the mouse unless a control has it.
                if number == 2 && down && !used && !open {
                    self.capture(!self.captured);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.game.host.controls.is_open() => {
                self.game.host.controls.scroll(match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y as isize,
                    MouseScrollDelta::PixelDelta(at) => -(at.y / 40.) as isize,
                });
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.state.is_pressed() && code == KeyCode::Escape {
                        self.capture(false);
                    }
                    let text = match &event.logical_key {
                        Key::Character(text) => text.to_string(),
                        Key::Named(NamedKey::Space) => " ".into(),
                        Key::Named(name) => format!("{name:?}"),
                        _ => String::new(),
                    };
                    let host = &mut self.game.host;
                    host.key(
                        &format!("{code:?}"),
                        &text,
                        event.state.is_pressed(),
                        event.repeat,
                    );
                    if host.controls.is_open() && self.captured {
                        self.capture(false);
                    }
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: DeviceEvent) {
        if self.captured
            && let DeviceEvent::MouseMotion { delta } = event
        {
            let [x, y] = [delta.0 as f32, delta.1 as f32];
            // Degrees, as in the web player. Up is positive.
            self.game.host.controls.look(x * 0.14, -y * 0.14);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.failure.is_some() {
            return;
        }
        if self.game.failures.is_open() {
            // The window redraws after input only.
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        let next = self.game.host.next_tick();
        let next = self.between.map_or(next, |between| between.min(next));
        if now >= next
            && let Some(surface) = &self.surface
        {
            surface.window().request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            next.max(now + Duration::from_millis(1)),
        ));
    }
}
