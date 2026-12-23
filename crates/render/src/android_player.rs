use crate::{
    DesktopSurface, native_checkpoint::NativeCheckpoint, ui_html::HudDocument,
    ui_layout::HudPointerRouter,
};
use anyhow::{Context, Result};
use rgine_runtime::{
    AudioOutput, BundlePlayer, Input, Lifecycle, Pointer, PointerPhase, StreamIndex, Viewport,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::CString,
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use winit::{
    application::ApplicationHandler,
    event::{TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp},
    window::{Window, WindowId},
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / rgine_runtime::TICK_RATE as u64);

#[derive(Deserialize)]
struct Package {
    name: String,
    #[serde(flatten)]
    index: StreamIndex,
}

fn asset(app: &AndroidApp, name: &str) -> Result<Vec<u8>> {
    let path = CString::new(format!("rgine/{name}"))?;
    let mut file = app
        .asset_manager()
        .open(&path)
        .with_context(|| format!("missing packaged asset {name}"))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn viewport(surface: &DesktopSurface, activity: &AndroidApp) -> Viewport {
    let size = surface.size();
    let rect = activity.content_rect();
    Viewport {
        width: size.width.max(1),
        height: size.height.max(1),
        insets: crate::safe_area::content_insets(
            size.width,
            size.height,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        ),
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    if let Err(error) = run(app) {
        eprintln!("Rgine Android player failed: {error:#}");
    }
}

fn run(app: AndroidApp) -> Result<()> {
    let package: Package = serde_json::from_slice(&asset(&app, "project.json")?)?;
    let data_dir = app
        .internal_data_path()
        .context("missing Android application data path")?
        .join("rgine");
    let reader = app.clone();
    let game = BundlePlayer::open(&package.index, 42, move |hash| {
        Ok(Arc::from(asset(&reader, hash.to_hex().as_str())?))
    })?;
    let activity = app.clone();
    let event_loop = EventLoop::builder().with_android_app(app).build()?;
    let mut player = Player {
        activity,
        name: package.name,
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
        hud_scene: None,
        hud: None,
        hud_router: HudPointerRouter::default(),
        pointers: VecDeque::new(),
        touches: BTreeMap::new(),
        next_touch: 2,
        lifecycle: VecDeque::new(),
    };
    event_loop.run_app(&mut player)?;
    Ok(())
}

struct Player {
    activity: AndroidApp,
    name: String,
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
    hud_scene: Option<String>,
    hud: Option<HudDocument>,
    hud_router: HudPointerRouter,
    pointers: VecDeque<Pointer>,
    touches: BTreeMap<u64, u32>,
    next_touch: u32,
    lifecycle: VecDeque<Lifecycle>,
}

impl Player {
    fn frame(&mut self) -> Result<()> {
        let now = Instant::now();
        if now < self.next {
            return Ok(());
        }
        self.next += TICK;
        if now.saturating_duration_since(self.next) > TICK * 4 {
            self.next = now + TICK;
        }
        let advanced = if self.pending || self.game.session().is_none() {
            self.pending = self.game.poll()?.is_pending();
            !self.pending
        } else {
            let viewport = viewport(
                self.surface.as_ref().context("missing surface")?,
                &self.activity,
            );
            let routed = self
                .pointers
                .pop_front()
                .map(|pointer| {
                    let layout = self
                        .hud
                        .as_ref()
                        .map(|hud| {
                            hud.layout_localized(
                                viewport,
                                self.surface
                                    .as_ref()
                                    .expect("surface active")
                                    .hud_scale_factor(),
                                &self.game.session().expect("active session").frame.state,
                                self.game
                                    .session()
                                    .expect("active session")
                                    .project
                                    .manifest
                                    .localization
                                    .as_ref(),
                                None,
                            )
                        })
                        .transpose();
                    layout.map(|layout| self.hud_router.route(layout.as_ref(), pointer))
                })
                .transpose()?;
            let input = Input {
                saved: self.saved.take(),
                actions: routed
                    .as_ref()
                    .and_then(|route| route.action.clone())
                    .into_iter()
                    .collect(),
                pointer: routed.and_then(|route| route.pointer),
                viewport: Some(viewport),
                lifecycle: self.lifecycle.pop_front(),
                calendar: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .map(|elapsed| elapsed.as_secs() as i64),
                ..Default::default()
            };
            self.pending = self.game.step(&input)?.is_pending();
            !self.pending
        };
        if let Some(session) = self.game.session() {
            if self.hud_scene.as_deref() != Some(session.frame.scene.as_str()) {
                self.hud_router.clear();
                let id = format!("ui-{}", session.frame.scene);
                self.hud = session
                    .assets
                    .payload(&id)
                    .map(|bytes| HudDocument::parse(bytes, &session.project.manifest.actions))
                    .transpose()?;
                self.hud_scene = Some(session.frame.scene.clone());
            }
            if !self.checkpoint_opened {
                self.checkpoint = NativeCheckpoint::open(
                    &self.data_dir,
                    session.project.manifest.save_id.as_deref(),
                )?;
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
                && let Some(payload) = &session.frame.checkpoint
                && let Some(checkpoint) = &mut self.checkpoint
            {
                checkpoint.save(payload)?;
            }
            if advanced
                && let Some(audio) = &mut self.audio
                && let Err(error) = crate::native_audio::submit(audio, session)
            {
                eprintln!("Android audio cue unavailable: {error}");
            }
            let layout = self
                .hud
                .as_ref()
                .map(|hud| {
                    hud.layout_localized(
                        viewport(
                            self.surface.as_ref().expect("surface active"),
                            &self.activity,
                        ),
                        self.surface
                            .as_ref()
                            .expect("surface active")
                            .hud_scale_factor(),
                        &session.frame.state,
                        session.project.manifest.localization.as_ref(),
                        None,
                    )
                })
                .transpose()?;
            self.surface
                .as_mut()
                .context("missing surface")?
                .draw_with_hud(session, layout.as_ref())?;
        }
        Ok(())
    }

    fn touch(&mut self, touch: winit::event::Touch) {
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
        if let Some(id) = id
            && self.pointers.len() < 64
        {
            self.pointers.push_back(Pointer {
                id,
                phase,
                x: touch.location.x as f32,
                y: touch.location.y as f32,
            });
        }
    }
}

impl ApplicationHandler for Player {
    fn resumed(&mut self, loop_: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        let result = (|| {
            let window =
                Arc::new(loop_.create_window(Window::default_attributes().with_title(&self.name))?);
            self.surface = Some(DesktopSurface::new(window)?);
            self.audio = match AudioOutput::open(32) {
                Ok(audio) => Some(audio),
                Err(error) => {
                    eprintln!("Android audio output unavailable: {error}");
                    None
                }
            };
            self.lifecycle.push_back(Lifecycle::Resume);
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(error) = result {
            eprintln!("Rgine Android surface failed: {error:#}");
            loop_.exit();
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.surface = None;
        self.audio = None;
        self.lifecycle.push_back(Lifecycle::Suspend);
        self.touches.clear();
        self.pointers.clear();
        self.hud_router.clear();
    }

    fn window_event(&mut self, loop_: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.window().id() != id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => loop_.exit(),
            WindowEvent::Touch(touch) => self.touch(touch),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.frame() {
                    eprintln!("Rgine Android frame failed: {error:#}");
                    loop_.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, loop_: &ActiveEventLoop) {
        if let Some(surface) = &self.surface {
            if Instant::now() >= self.next {
                surface.window().request_redraw();
            }
            loop_.set_control_flow(ControlFlow::WaitUntil(self.next));
        }
    }
}
