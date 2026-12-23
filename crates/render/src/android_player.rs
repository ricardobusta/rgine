use crate::{
    DesktopSurface,
    native_host::{Display, NativeHost},
};
use anyhow::{Context, Result};
use rgine_runtime::{AudioOutput, BundlePlayer, StreamIndex, Viewport};
use serde::Deserialize;
use std::{ffi::CString, io::Read, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp},
    window::{Window, WindowId},
};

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

fn display(surface: &DesktopSurface, activity: &AndroidApp) -> Display {
    let size = surface.size();
    let rect = activity.content_rect();
    Display {
        viewport: Viewport {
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
        },
        hud_scale: surface.hud_scale_factor(),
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
        host: NativeHost::new(game, data_dir),
        surface: None,
        audio: None,
    };
    event_loop.run_app(&mut player)?;
    Ok(())
}

struct Player {
    activity: AndroidApp,
    name: String,
    host: NativeHost,
    surface: Option<DesktopSurface>,
    audio: Option<AudioOutput>,
}

impl Player {
    fn frame(&mut self) -> Result<()> {
        let surface = self.surface.as_mut().context("missing surface")?;
        let display = display(surface, &self.activity);
        if self
            .host
            .advance(Instant::now(), display, self.audio.as_mut(), |_, _| Ok(()))?
        {
            let layout = self.host.hud_layout(display)?;
            let session = self.host.session().context("missing packaged session")?;
            surface.draw_with_hud(session, layout.as_ref())?;
        }
        Ok(())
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
            self.host.resume();
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(error) = result {
            eprintln!("Rgine Android surface failed: {error:#}");
            loop_.exit();
        }
    }

    fn suspended(&mut self, loop_: &ActiveEventLoop) {
        if let Err(error) = self.host.suspend(self.audio.as_mut()) {
            eprintln!("Rgine Android suspension failed: {error:#}");
            loop_.exit();
        }
        self.surface = None;
        self.audio = None;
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
            WindowEvent::Touch(touch) => self.host.queue_touch(touch),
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
            if Instant::now() >= self.host.next_tick() {
                surface.window().request_redraw();
            }
            loop_.set_control_flow(ControlFlow::WaitUntil(self.host.next_tick()));
        }
    }
}
