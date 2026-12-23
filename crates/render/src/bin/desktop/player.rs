use anyhow::{Context, Result, ensure};
use rgine_render::{
    DesktopSurface, native_checkpoint::NativeCheckpoint, native_input::NativeBindings,
    ui_html::HudDocument, ui_layout::HudPointerRouter,
};
use rgine_runtime::{
    AudioMixer, AudioOutput, BundlePlayer, Input, Lifecycle, Pointer, PointerPhase, StreamIndex,
    Viewport,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::PathBuf,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);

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
    let package: Package = serde_json::from_slice(&fs::read(resources.join("project.json"))?)?;
    let game = BundlePlayer::open(&package.index, 42, move |hash| {
        let file = resources.join(hash.to_hex().as_str());
        ensure!(
            file.symlink_metadata()?.is_file(),
            "expected a regular packed resource"
        );
        Ok(fs::read(file)?.into())
    })?;
    if mode.as_deref() == Some("--probe-ticks") {
        return probe(
            &package,
            game,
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
    let event_loop = EventLoop::new()?;
    let mut app = Player {
        package,
        game,
        data_dir,
        checkpoint: None,
        checkpoint_opened: false,
        saved: None,
        restoring: false,
        surface: None,
        audio: None,
        next: Instant::now(),
        pending: false,
        bindings: None,
        hud_scene: None,
        hud: None,
        hud_router: HudPointerRouter::default(),
        hud_tap,
        legacy_actions: false,
        keys: BTreeSet::new(),
        actions: Vec::new(),
        pointers: VecDeque::new(),
        #[cfg(target_os = "ios")]
        touches: BTreeMap::new(),
        #[cfg(target_os = "ios")]
        next_touch: 2,
        cursor: PhysicalPosition::new(0., 0.),
        look: [0., 0.],
        captured: false,
        lifecycle: VecDeque::new(),
        frame_limit: count,
        presented: 0,
        failure: None,
    };
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.failure {
        return Err(error);
    }
    ensure!(
        count == 0 || app.presented == count,
        "window closed before the smoke test completed"
    );
    Ok(())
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
            movement: bindings.movement(held_keys),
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

struct Player {
    package: Package,
    game: BundlePlayer,
    data_dir: PathBuf,
    checkpoint: Option<NativeCheckpoint>,
    checkpoint_opened: bool,
    saved: Option<serde_json::Value>,
    restoring: bool,
    surface: Option<DesktopSurface>,
    audio: Option<AudioOutput>,
    next: Instant,
    pending: bool,
    bindings: Option<NativeBindings>,
    hud_scene: Option<String>,
    hud: Option<HudDocument>,
    hud_router: HudPointerRouter,
    hud_tap: bool,
    legacy_actions: bool,
    keys: BTreeSet<String>,
    actions: Vec<String>,
    pointers: VecDeque<Pointer>,
    #[cfg(target_os = "ios")]
    touches: BTreeMap<u64, u32>,
    #[cfg(target_os = "ios")]
    next_touch: u32,
    cursor: PhysicalPosition<f64>,
    look: [f32; 2],
    captured: bool,
    lifecycle: VecDeque<Lifecycle>,
    frame_limit: u32,
    presented: u32,
    failure: Option<anyhow::Error>,
}

impl Player {
    fn queue_pointer(&mut self, phase: PointerPhase) {
        self.queue_positioned_pointer(Pointer {
            id: 1,
            phase,
            x: self.cursor.x as f32,
            y: self.cursor.y as f32,
        });
    }

    fn queue_positioned_pointer(&mut self, pointer: Pointer) {
        if matches!(pointer.phase, PointerPhase::Move)
            && let Some(last) = self.pointers.back_mut()
            && last.id == pointer.id
            && matches!(last.phase, PointerPhase::Move)
        {
            *last = pointer;
        } else if self.pointers.len() < 64 {
            self.pointers.push_back(pointer);
        }
    }

    #[cfg(target_os = "ios")]
    fn touch(&mut self, touch: winit::event::Touch) {
        use winit::event::TouchPhase;
        let (id, phase) = match touch.phase {
            TouchPhase::Started => {
                let id = self.next_touch;
                self.next_touch = self.next_touch.checked_add(1).unwrap_or(2);
                self.touches.insert(touch.id, id);
                (Some(id), PointerPhase::Down)
            }
            TouchPhase::Moved => (self.touches.get(&touch.id).copied(), PointerPhase::Move),
            TouchPhase::Ended => (self.touches.remove(&touch.id), PointerPhase::Up),
            TouchPhase::Cancelled => (self.touches.remove(&touch.id), PointerPhase::Cancel),
        };
        if let Some(id) = id {
            self.queue_positioned_pointer(Pointer {
                id,
                phase,
                x: touch.location.x as f32,
                y: touch.location.y as f32,
            });
        }
    }

    fn action(&mut self, action: &str) {
        if self.game.session().is_some_and(|game| {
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

    fn focus(&mut self, on: bool) {
        if !on {
            self.keys.clear();
            self.actions.clear();
            self.pointers.clear();
            self.queue_pointer(PointerPhase::Cancel);
            #[cfg(target_os = "ios")]
            for (_, id) in std::mem::take(&mut self.touches) {
                self.queue_positioned_pointer(Pointer {
                    id,
                    phase: PointerPhase::Cancel,
                    x: 0.,
                    y: 0.,
                });
            }
            self.look = [0.; 2];
            self.hud_router.clear();
            self.capture(false);
        }
        if self.lifecycle.len() < 32 {
            self.lifecycle.push_back(if on {
                Lifecycle::Resume
            } else {
                Lifecycle::Suspend
            });
        }
    }

    fn input(&mut self) -> Result<Input> {
        let surface = self.surface.as_ref().unwrap();
        let size = surface.size();
        let viewport = Viewport {
            width: size.width.max(1),
            height: size.height.max(1),
            insets: surface.safe_insets(),
        };
        let pointer = if let Some(pointer) = self.pointers.pop_front() {
            let layout = self
                .hud
                .as_ref()
                .map(|hud| {
                    if let Some(game) = self.game.session() {
                        hud.layout_localized(
                            viewport,
                            surface.hud_scale_factor(),
                            &game.frame.state,
                            game.project.manifest.localization.as_ref(),
                            None,
                        )
                    } else {
                        hud.layout_scaled(viewport, surface.hud_scale_factor())
                    }
                })
                .transpose()?;
            let routed = self.hud_router.route(layout.as_ref(), pointer);
            if let Some(action) = routed.action {
                self.action(&action);
            }
            routed.pointer
        } else {
            None
        };
        Ok(Input {
            saved: self.saved.take(),
            actions: std::mem::take(&mut self.actions),
            movement: self
                .bindings
                .as_ref()
                .map(|bindings| bindings.movement(&self.keys))
                .unwrap_or([0., 0.]),
            look: std::mem::take(&mut self.look),
            pointer,
            viewport: Some(viewport),
            calendar: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|elapsed| elapsed.as_secs() as i64),
            lifecycle: self.lifecycle.pop_front(),
            ..Default::default()
        })
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let now = Instant::now();
        if now < self.next {
            return Ok(());
        }
        self.next += TICK;
        if now.saturating_duration_since(self.next) > TICK * 4 {
            self.next = now + TICK;
        }
        let advanced = if self.pending || self.game.session().is_none() {
            let result = self.game.poll()?;
            self.pending = result.is_pending();
            result.is_ready()
        } else {
            let input = self.input()?;
            self.pending = self.game.step(&input)?.is_pending();
            !self.pending
        };
        let Some(game) = self.game.session() else {
            return Ok(());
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
        if self.bindings.is_none() {
            self.bindings = Some(NativeBindings::new(
                game.project.manifest.input.as_ref(),
                &game.project.manifest.actions,
            )?);
            self.legacy_actions = game.project.manifest.input.is_none();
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
            return Ok(());
        }
        if advanced
            && self.saved.is_none()
            && let Some(payload) = &game.frame.checkpoint
            && let Some(checkpoint) = &mut self.checkpoint
        {
            checkpoint.save(payload)?;
        }
        if advanced && let Some(audio) = &mut self.audio {
            if let Err(error) = rgine_render::native_audio::submit(audio, game) {
                eprintln!("Audio cue unavailable: {error}");
            }
        }
        let placed = self
            .hud
            .as_ref()
            .map(|hud| {
                let surface = self.surface.as_ref().unwrap();
                let size = surface.size();
                hud.layout_localized(
                    Viewport {
                        width: size.width.max(1),
                        height: size.height.max(1),
                        insets: surface.safe_insets(),
                    },
                    surface.hud_scale_factor(),
                    &game.frame.state,
                    game.project.manifest.localization.as_ref(),
                    None,
                )
            })
            .transpose()?;
        let surface = self.surface.as_mut().unwrap();
        if surface.draw_with_hud(game, placed.as_ref())? {
            self.presented = self.presented.saturating_add(1);
        }
        if self.hud_tap && self.presented == 1 {
            let button = placed
                .as_ref()
                .and_then(|layout| layout.nodes.iter().find(|node| node.action.is_some()))
                .context("HUD tap probe needs an action node")?;
            let x = button.rect.x + button.rect.width / 2.;
            let y = button.rect.y + button.rect.height / 2.;
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                self.pointers.push_back(Pointer { id: 2, phase, x, y });
            }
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

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        if cfg!(target_os = "ios") {
            eprintln!("iOS player failed: {error:#}");
            event_loop.set_control_flow(ControlFlow::Wait);
        }
        self.failure = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler for Player {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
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
                Ok(surface) => self.surface = Some(surface),
                Err(error) => {
                    self.fail(event_loop, error);
                    return;
                }
            }
            if self.frame_limit == 0 {
                self.audio = match AudioOutput::open(32) {
                    Ok(audio) => Some(audio),
                    Err(error) => {
                        eprintln!("Audio output unavailable: {error}");
                        None
                    }
                };
            }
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
            WindowEvent::Focused(on) => self.focus(on),
            #[cfg(target_os = "ios")]
            WindowEvent::Touch(touch) => self.touch(touch),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.frame(event_loop) {
                    self.fail(event_loop, error);
                }
            }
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
        let now = Instant::now();
        if now >= self.next
            && let Some(surface) = &self.surface
        {
            surface.window().request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            self.next.max(now + Duration::from_millis(1)),
        ));
    }
}
