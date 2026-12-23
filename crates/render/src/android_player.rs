use crate::{
    DesktopSurface,
    native_failure::{Choice, NativeGame, catch},
    native_host::{Display, SILENT},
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

/// Put text on the system clipboard through the activity.
fn copy_text(app: &AndroidApp, text: &str) -> Result<()> {
    use jni::{JavaVM, jni_sig, jni_str, objects::JObject};
    // SAFETY: the activity and its virtual machine outlive the native thread.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        // SAFETY: the activity owns this global reference. It is only borrowed.
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let service = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                &activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[(&service).into()],
            )?
            .l()?;
        let label = env.new_string("Error details")?;
        let text = env.new_string(text)?;
        let clip = env
            .call_static_method(
                jni_str!("android/content/ClipData"),
                jni_str!("newPlainText"),
                jni_sig!(
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                ),
                &[(&label).into(), (&text).into()],
            )?
            .l()?;
        env.call_method(
            &manager,
            jni_str!("setPrimaryClip"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[(&clip).into()],
        )?;
        Ok(())
    })?;
    Ok(())
}

fn run(app: AndroidApp) -> Result<()> {
    let document = asset(&app, "project.json")?;
    let package: Package = serde_json::from_slice(&document)?;
    let data_dir = app
        .internal_data_path()
        .context("missing Android application data path")?
        .join("rgine");
    let reader = app.clone();
    let index = package.index;
    let open = move || {
        let reader = reader.clone();
        BundlePlayer::open(&index, 42, move |hash| {
            Ok(Arc::from(asset(&reader, hash.to_hex().as_str())?))
        })
    };
    let game = NativeGame::new(&document, &package.name, &data_dir, Some(&data_dir), open)?;
    let activity = app.clone();
    let event_loop = EventLoop::builder().with_android_app(app).build()?;
    let mut player = Player {
        activity,
        name: package.name,
        game,
        surface: None,
        audio: None,
    };
    event_loop.run_app(&mut player)?;
    player.game.finish()
}

struct Player {
    activity: AndroidApp,
    name: String,
    game: NativeGame,
    surface: Option<DesktopSurface>,
    audio: Option<AudioOutput>,
}

impl Player {
    fn frame(&mut self) -> Result<()> {
        let surface = self.surface.as_mut().context("missing surface")?;
        let display = display(surface, &self.activity);
        if self.game.failures.is_open() {
            return self.game.draw_window(surface, display);
        }
        if self
            .game
            .host
            .advance(Instant::now(), display, self.audio.as_mut(), |_, _| Ok(()))?
        {
            let layout = self.game.host.hud_layout(display)?;
            let silent = self.audio.is_none().then_some(SILENT);
            let notice = self.game.host.notice().or(silent);
            let layout = self.game.failures.decorate(layout, display, notice)?;
            let session = self
                .game
                .host
                .session()
                .context("missing packaged session")?;
            self.game.failures.follow(session);
            surface.draw_with_hud(session, layout.as_ref())?;
        }
        Ok(())
    }

    /// Show a failure in the error window. Play stops until it is dismissed.
    fn fail(&mut self, error: anyhow::Error) {
        if let Err(error) = self.game.fail(error, &mut self.surface) {
            self.stop(&error);
        }
        if let Some(surface) = &self.surface {
            surface.window().request_redraw();
        }
    }

    /// Nothing can draw the window. The next launch offers the log.
    fn stop(&self, error: &anyhow::Error) -> ! {
        self.game.show_system_dialog(error);
        // The run did not end normally, so keep the crash marker.
        std::process::exit(1)
    }

    fn choose(&mut self, loop_: &ActiveEventLoop, choice: Option<Choice>) {
        match choice {
            None => {}
            Some(Choice::Resume) => self.game.failures.close(),
            Some(Choice::Copy) => {
                let activity = &self.activity;
                self.game.failures.copy(|text| copy_text(activity, text));
            }
            Some(Choice::Quit) => loop_.exit(),
            Some(Choice::Restart) => {
                if let Some(audio) = &mut self.audio {
                    let _ = audio.clear();
                }
                if let Err(error) = catch(|| self.game.restart()) {
                    self.fail(error);
                }
            }
        }
        if let Some(surface) = &self.surface {
            surface.window().request_redraw();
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
            let surface = DesktopSurface::new(window)?;
            self.game.started(&surface);
            self.game.failures.set_running(true);
            surface.window().request_redraw();
            self.surface = Some(surface);
            self.audio = match AudioOutput::open(32) {
                Ok(audio) => Some(audio),
                Err(error) => {
                    eprintln!("Android audio output unavailable: {error}");
                    None
                }
            };
            self.game.host.resume();
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(error) = result {
            self.stop(&error);
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        // The window stays open and appears when the player returns.
        if let Err(error) = catch(|| self.game.host.suspend(self.audio.as_mut())) {
            self.fail(error);
        }
        self.surface = None;
        self.audio = None;
        self.game.failures.set_running(false);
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
            WindowEvent::RedrawRequested => {
                if let Err(error) = catch(|| self.frame()) {
                    if self.game.failures.is_open() {
                        self.stop(&error);
                    } else {
                        self.fail(error);
                    }
                }
            }
            WindowEvent::Touch(touch) if self.game.failures.is_open() => {
                if let Some(surface) = &self.surface {
                    let display = display(surface, &self.activity);
                    let choice = self.game.failures.touch(display, touch);
                    self.choose(loop_, choice);
                }
            }
            WindowEvent::Touch(touch) => self.game.host.queue_touch(touch),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, loop_: &ActiveEventLoop) {
        if self.game.failures.is_open() {
            // The window redraws after input only.
            loop_.set_control_flow(ControlFlow::Wait);
            return;
        }
        if let Some(surface) = &self.surface {
            if Instant::now() >= self.game.host.next_tick() {
                surface.window().request_redraw();
            }
            loop_.set_control_flow(ControlFlow::WaitUntil(self.game.host.next_tick()));
        }
    }
}
