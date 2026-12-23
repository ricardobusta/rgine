use anyhow::{Context, Result, ensure};
use rgine_render::{
    DesktopSurface,
    native_checkpoint::NativeCheckpoint,
    native_failure::{Choice, NativeGame, catch, copy_text, system_dialog},
    native_gamepads::Gamepads,
    native_host::{Display, SILENT},
    native_input::{Controllers, NativeBindings},
};
use rgine_runtime::{
    AudioMixer, AudioOutput, BundlePlayer, Input, Pointer, PointerPhase, StreamIndex, Viewport,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, KeyCode, PhysicalKey},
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
        "usage: rgine-player [--probe-ticks N [--data-dir PATH] [--held-keys CODES] [--probe-audio] | --window-frames N [--hud-tap]]"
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
    let game = NativeGame::new(document, &package.name, &data_dir, log_dir, open)?;
    let (gamepads, unavailable) = Gamepads::open();
    if let Some(reason) = unavailable {
        eprintln!("Controllers unavailable: {reason}");
    }
    let mut app = Player {
        package,
        game,
        surface: None,
        audio: None,
        bindings: None,
        hud_tap,
        legacy_actions: false,
        keys: BTreeSet::new(),
        gamepads,
        controllers: Controllers::default(),
        actions: Vec::new(),
        cursor: PhysicalPosition::new(0., 0.),
        look: [0., 0.],
        captured: false,
        frame_limit: count,
        presented: 0,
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

fn probe(
    package: &Package,
    mut game: BundlePlayer,
    count: u32,
    data_dir: &std::path::Path,
    held_keys: &BTreeSet<String>,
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
    let mut checkpoint = NativeCheckpoint::open(data_dir, save_id)?;
    let mut saved = checkpoint.as_mut().and_then(NativeCheckpoint::take_loaded);
    let session = game.session().context("missing packaged session")?;
    let bindings = NativeBindings::new(
        session.project.manifest.input.as_ref(),
        &session.project.manifest.actions,
    )?;
    let mut audio = probe_audio
        .then(|| AudioMixer::new(48_000, 32))
        .transpose()?;
    let mut peaks = [0.0f32; 2];
    for tick in 0..count {
        let actions = if tick == 0 {
            held_keys
                .iter()
                .filter_map(|key| bindings.action(key).map(str::to_owned))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        let state = game.step(&Input {
            saved: saved.take(),
            actions,
            movement: bindings.movement(held_keys, &mut Controllers::default()),
            ..Default::default()
        })?;
        wait(&mut game, state)?;
        if let Some(payload) = game
            .session()
            .and_then(|session| session.frame.checkpoint.as_ref())
            && let Some(checkpoint) = &mut checkpoint
        {
            checkpoint.save(payload)?;
        }
        if let Some(audio) = &mut audio {
            let session = game.session().context("missing packaged session")?;
            rgine_render::native_audio::submit(audio, session)?;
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
    bindings: Option<NativeBindings>,
    hud_tap: bool,
    legacy_actions: bool,
    keys: BTreeSet<String>,
    gamepads: Gamepads,
    controllers: Controllers,
    actions: Vec<String>,
    cursor: PhysicalPosition<f64>,
    look: [f32; 2],
    captured: bool,
    frame_limit: u32,
    presented: u32,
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
            id: 1,
            phase,
            x: self.cursor.x as f32,
            y: self.cursor.y as f32,
        });
    }

    fn action(&mut self, action: &str) {
        if self.game.host.session().is_some_and(|game| {
            game.project
                .manifest
                .actions
                .iter()
                .any(|entry| entry == action)
        }) && !self.actions.iter().any(|queued| queued == action)
        {
            self.actions.push(action.into());
        }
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
                window.set_cursor_visible(!enabled);
            }
        }
    }

    fn clear_input(&mut self) {
        self.keys.clear();
        self.controllers.clear();
        self.actions.clear();
        self.look = [0.; 2];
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
        let surface = self.surface.as_mut().context("missing window surface")?;
        let display = display(surface);
        if self.game.failures.is_open() {
            return self.game.draw_window(surface, display);
        }
        let ready = self.game.host.advance(
            Instant::now(),
            display,
            self.audio.as_mut(),
            |game, input| {
                if self.bindings.is_none() {
                    self.bindings = Some(NativeBindings::new(
                        game.project.manifest.input.as_ref(),
                        &game.project.manifest.actions,
                    )?);
                    self.legacy_actions = game.project.manifest.input.is_none();
                }
                input.actions = std::mem::take(&mut self.actions);
                let connected = self.gamepads.poll();
                // Without focus the buttons belong to another window.
                if let Some(bindings) = &self.bindings
                    && !game.frame.suspended
                {
                    for action in bindings.sample(&mut self.controllers, &connected) {
                        if !input.actions.iter().any(|queued| queued == action) {
                            input.actions.push(action.to_owned());
                        }
                    }
                    input.movement = bindings.movement(&self.keys, &mut self.controllers);
                }
                input.look = std::mem::take(&mut self.look);
                Ok(())
            },
        )?;
        if !ready {
            return Ok(());
        }
        let placed = self.game.host.hud_layout(display)?;
        let notice = self.game.host.notice().or(self.silent.then_some(SILENT));
        let placed = self.game.failures.decorate(placed, display, notice)?;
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
        if surface.draw_with_hud(game, placed.as_ref())? {
            self.presented = self.presented.saturating_add(1);
        }
        if self.hud_tap && self.presented == 1 {
            self.hud_tap = false;
            let button = placed
                .as_ref()
                .and_then(|layout| layout.nodes.iter().find(|node| node.action.is_some()))
                .context("HUD tap probe needs an action node")?;
            let x = button.rect.x + button.rect.width / 2.;
            let y = button.rect.y + button.rect.height / 2.;
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                self.game.host.queue_pointer(Pointer { id: 2, phase, x, y });
            }
            return Ok(());
        }
        if self.frame_limit != 0 && self.presented == self.frame_limit {
            let hud_pixels = placed
                .as_ref()
                .map(|hud| surface.hud_pixel_samples(game, hud))
                .transpose()?
                .unwrap_or_default();
            let mut hud_layout = BTreeMap::new();
            let mut hud_actions = BTreeMap::new();
            if let Some(placed) = placed {
                for node in placed.nodes {
                    if let Some(action) = node.action {
                        hud_actions.insert(node.id.clone(), action);
                    }
                    hud_layout.insert(node.id, node.rect.as_array());
                }
            }
            println!(
                "{}",
                json!({"revision":self.package.revision,"backend":surface.backend,"adapter":surface.adapter,
                "presentedFrames":self.presented,"scene":game.frame.scene,"tick":game.frame.tick,
                "viewport":game.frame.viewport,"state":game.frame.state,"hudScale":surface.hud_scale_factor(),"hudLayout":hud_layout,"hudActions":hud_actions,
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
        self.game.show_system_dialog(&error);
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
                self.bindings = None;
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
            WindowEvent::Touch(touch) => failures.touch(display, touch),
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
            let created = event_loop
                .create_window(attributes)
                .map_err(anyhow::Error::from)
                .and_then(|window| DesktopSurface::new(Arc::new(window)));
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
            WindowEvent::Touch(touch) => self.game.host.queue_touch(touch),
            WindowEvent::CursorMoved { position, .. } if !self.captured => {
                self.cursor = position;
                self.queue_pointer(PointerPhase::Move);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                self.queue_pointer(if state.is_pressed() {
                    PointerPhase::Down
                } else {
                    PointerPhase::Up
                });
                if self.captured && state.is_pressed() {
                    self.action("interact");
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Pressed,
                ..
            } => self.capture(!self.captured),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let physical = format!("{code:?}");
                    if event.state.is_pressed() {
                        self.keys.insert(physical.clone());
                    } else {
                        self.keys.remove(&physical);
                    }
                    if event.state.is_pressed() && !event.repeat {
                        if code == KeyCode::Escape {
                            self.capture(false);
                        }
                        let mapped = self
                            .bindings
                            .as_ref()
                            .and_then(|bindings| bindings.action(&physical))
                            .map(str::to_owned);
                        if let Some(action) = &mapped {
                            self.action(action);
                        }
                        if self.legacy_actions {
                            match code {
                                KeyCode::KeyE => self.action("interact"),
                                KeyCode::KeyR => self.action("retry"),
                                KeyCode::ArrowLeft => self.action("ArrowLeft"),
                                _ if mapped.is_none() => {
                                    if let Key::Character(text) = event.logical_key {
                                        self.action(text.as_str());
                                    }
                                }
                                _ => {}
                            }
                        }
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
            self.look[0] += delta.0 as f32;
            self.look[1] += delta.1 as f32;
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
        if now >= self.game.host.next_tick()
            && let Some(surface) = &self.surface
        {
            surface.window().request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            self.game
                .host
                .next_tick()
                .max(now + Duration::from_millis(1)),
        ));
    }
}
