use anyhow::{Context, Result, ensure};
use rgine_render::DesktopSurface;
use rgine_runtime::{
    AudioOutput, BundlePlayer, Input, Lifecycle, Pointer, PointerPhase, StreamIndex, Viewport,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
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

#[cfg(target_os = "ios")]
use std::collections::BTreeMap;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);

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
    ensure!(
        args.next().is_none() && (mode.is_none() || (1..=3600).contains(&count)),
        "usage: rgine-player [--probe-ticks N | --window-frames N]"
    );
    let resources = std::env::current_exe()?
        .parent()
        .context("missing bundle executable directory")?
        .join(if cfg!(target_os = "macos") {
            "../Resources"
        } else if cfg!(target_os = "ios") {
            "Resources"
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
        return probe(&package, game, count);
    }
    ensure!(
        mode.is_none() || mode.as_deref() == Some("--window-frames"),
        "unknown player argument"
    );
    let event_loop = EventLoop::new()?;
    let mut app = Player {
        package,
        game,
        surface: None,
        audio: None,
        next: Instant::now(),
        pending: false,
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

fn probe(package: &Package, mut game: BundlePlayer, count: u32) -> Result<()> {
    let entry = game.poll()?;
    wait(&mut game, entry)?;
    for _ in 0..count {
        let state = game.step(&Input::default())?;
        wait(&mut game, state)?;
    }
    let session = game.session().context("missing packaged session")?;
    println!(
        "{}",
        json!({"revision":package.revision,"snapshot":session.snapshot()})
    );
    Ok(())
}

struct Player {
    package: Package,
    game: BundlePlayer,
    surface: Option<DesktopSurface>,
    audio: Option<AudioOutput>,
    next: Instant,
    pending: bool,
    keys: BTreeSet<KeyCode>,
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

    fn input(&mut self) -> Input {
        let surface = self.surface.as_ref().unwrap();
        let size = surface.size();
        #[cfg(target_os = "ios")]
        let insets = ios_insets(surface.window());
        #[cfg(not(target_os = "ios"))]
        let insets = [0; 4];
        let axis = |positive, alternate, negative, opposite| {
            f32::from(self.keys.contains(&positive) || self.keys.contains(&alternate))
                - f32::from(self.keys.contains(&negative) || self.keys.contains(&opposite))
        };
        Input {
            actions: std::mem::take(&mut self.actions),
            movement: [
                axis(
                    KeyCode::KeyD,
                    KeyCode::ArrowRight,
                    KeyCode::KeyA,
                    KeyCode::ArrowLeft,
                ),
                axis(
                    KeyCode::KeyW,
                    KeyCode::ArrowUp,
                    KeyCode::KeyS,
                    KeyCode::ArrowDown,
                ),
            ],
            look: std::mem::take(&mut self.look),
            pointer: self.pointers.pop_front(),
            viewport: Some(Viewport {
                width: size.width.max(1),
                height: size.height.max(1),
                insets,
            }),
            calendar: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|elapsed| elapsed.as_secs() as i64),
            lifecycle: self.lifecycle.pop_front(),
            ..Default::default()
        }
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
            let input = self.input();
            self.pending = self.game.step(&input)?.is_pending();
            !self.pending
        };
        let Some(game) = self.game.session() else {
            return Ok(());
        };
        if advanced
            && let Some(audio) = &self.audio
            && let Some(bytes) = game
                .frame
                .sound
                .as_deref()
                .and_then(|id| game.assets.payload(id))
        {
            let result = if let Some(playback) = game.frame.sound_playback {
                audio.play_wav_with_pitch(bytes, playback.gain, 0., playback.pitch)
            } else {
                audio.play_wav(bytes, 1., 0.)
            };
            if let Err(error) = result {
                eprintln!("Audio cue unavailable: {error}");
            }
        }
        let surface = self.surface.as_mut().unwrap();
        if surface.draw(game)? {
            self.presented = self.presented.saturating_add(1);
        }
        if self.frame_limit != 0 && self.presented == self.frame_limit {
            println!(
                "{}",
                json!({"revision":self.package.revision,"backend":surface.backend,"adapter":surface.adapter,
                "presentedFrames":self.presented,"scene":game.frame.scene,"tick":game.frame.tick})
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
                    if event.state.is_pressed() {
                        self.keys.insert(code);
                    } else {
                        self.keys.remove(&code);
                    }
                    if event.state.is_pressed() && !event.repeat {
                        match code {
                            KeyCode::Escape => self.capture(false),
                            KeyCode::Enter => self.action("start"),
                            KeyCode::Space => self.action("jump"),
                            KeyCode::KeyE => {
                                self.action("inspect");
                                self.action("interact");
                            }
                            KeyCode::KeyR => {
                                self.action("restart");
                                self.action("retry");
                            }
                            KeyCode::ArrowLeft => self.action("ArrowLeft"),
                            _ => {
                                if let Key::Character(text) = event.logical_key {
                                    self.action(text.as_str());
                                }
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

#[cfg(target_os = "ios")]
fn ios_insets(window: &Window) -> [u32; 4] {
    let (Ok(inner), Ok(outer)) = (window.inner_position(), window.outer_position()) else {
        return [0; 4];
    };
    let safe = window.inner_size();
    let full = window.outer_size();
    let left = inner.x.saturating_sub(outer.x).max(0) as u32;
    let top = inner.y.saturating_sub(outer.y).max(0) as u32;
    if left >= full.width || top >= full.height || safe.width == 0 || safe.height == 0 {
        return [0; 4];
    }
    [
        top,
        full.width.saturating_sub(left + safe.width),
        full.height.saturating_sub(top + safe.height),
        left,
    ]
}
