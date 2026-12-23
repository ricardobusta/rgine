use crate::{
    DesktopSurface,
    native_failure::{Choice, NativeGame, catch},
    native_gamepads::android::{Controllers as Devices, Motion, is_controller},
    native_host::{Display, SILENT},
    native_input::{Controllers, NativeBindings},
};
use anyhow::{Context, Result};
use rgine_runtime::{AudioOutput, BundlePlayer, Input, Session, StreamIndex, Viewport};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    ffi::CString,
    io::Read,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalPosition,
    event::{DeviceId, StartCause, Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::android::{
        EventLoopBuilderExtAndroid,
        activity::{
            AndroidApp, InputStatus,
            input::{Axis, InputEvent, KeyAction, Keycode, MotionAction, MotionEvent},
        },
    },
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

/// The name of a connected input device, or nothing once it is gone.
fn device_name(app: &AndroidApp, device: i32) -> Result<Option<String>> {
    use jni::{
        JavaVM, jni_sig, jni_str,
        objects::{JObject, JString},
    };
    // SAFETY: the activity and its virtual machine outlive the native thread.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let name = vm.attach_current_thread(|env| -> jni::errors::Result<Option<String>> {
        let device: JObject = env
            .call_static_method(
                jni_str!("android/view/InputDevice"),
                jni_str!("getDevice"),
                jni_sig!("(I)Landroid/view/InputDevice;"),
                &[device.into()],
            )?
            .l()?;
        if device.is_null() {
            return Ok(None);
        }
        let name = env
            .call_method(
                &device,
                jni_str!("getName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let name = env.cast_local::<JString>(name)?;
        Ok(Some(name.try_to_string(env)?))
    })?;
    Ok(name)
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
        bindings: None,
        devices: Devices::default(),
        controllers: Controllers::default(),
        checked: Instant::now(),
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
    bindings: Option<NativeBindings>,
    devices: Devices,
    controllers: Controllers,
    /// When the player last looked for disconnected controllers.
    checked: Instant,
}

/// The touches in one motion event, as the event loop would report them.
fn touches(motion: &MotionEvent) -> Vec<Touch> {
    let (phase, changed) = match motion.action() {
        MotionAction::Down | MotionAction::PointerDown => (TouchPhase::Started, true),
        MotionAction::Up | MotionAction::PointerUp => (TouchPhase::Ended, true),
        MotionAction::Move => (TouchPhase::Moved, false),
        MotionAction::Cancel => (TouchPhase::Cancelled, false),
        _ => return Vec::new(),
    };
    motion
        .pointers()
        .filter(|pointer| !changed || pointer.pointer_index() == motion.pointer_index())
        .map(|pointer| Touch {
            device_id: DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(pointer.x().into(), pointer.y().into()),
            force: None,
            id: pointer.pointer_id() as u64,
        })
        .collect()
}

fn joystick(motion: &MotionEvent) -> Motion {
    let pointer = motion.pointer_at_index(0);
    let axis = |axis| pointer.axis_value(axis);
    Motion {
        left: [axis(Axis::X), axis(Axis::Y)],
        right: [axis(Axis::Z), axis(Axis::Rz)],
        hat: [axis(Axis::HatX), axis(Axis::HatY)],
        // Devices report a trigger under one of two names.
        triggers: [
            axis(Axis::Ltrigger).max(axis(Axis::Brake)),
            axis(Axis::Rtrigger).max(axis(Axis::Gas)),
        ],
    }
}

impl Player {
    /// Read the whole input queue. The event loop reports no joystick axes, so
    /// the player takes every event before the loop does.
    fn read_input(&mut self, loop_: &ActiveEventLoop) {
        let activity = self.activity.clone();
        let Ok(mut events) = activity.input_events_iter() else {
            return;
        };
        let name = |device| {
            device_name(&activity, device)
                .ok()
                .flatten()
                .unwrap_or_else(|| "Controller".into())
        };
        let mut touched = Vec::new();
        while events.next(|event| {
            match event {
                InputEvent::MotionEvent(motion) if is_controller(motion.source().into()) => {
                    let device = motion.device_id();
                    self.devices
                        .motion(device, || name(device), joystick(motion));
                }
                InputEvent::MotionEvent(motion) => touched.extend(touches(motion)),
                InputEvent::KeyEvent(key) if is_controller(key.source().into()) => {
                    let device = key.device_id();
                    let down = key.action() == KeyAction::Down;
                    let code = key.key_code().into();
                    self.devices.key(device, || name(device), code, down);
                }
                // The system changes the volume.
                InputEvent::KeyEvent(key)
                    if matches!(
                        key.key_code(),
                        Keycode::VolumeUp | Keycode::VolumeDown | Keycode::VolumeMute
                    ) =>
                {
                    return InputStatus::Unhandled;
                }
                _ => {}
            }
            InputStatus::Handled
        }) {}
        drop(events);
        for touch in touched {
            self.touch(loop_, touch);
        }
        if self.checked.elapsed() > Duration::from_secs(1) {
            self.checked = Instant::now();
            // Keep a controller whose state could not be read.
            self.devices
                .retain(|device| !matches!(device_name(&activity, device), Ok(None)));
        }
    }

    /// The error window owns the input while it is open.
    fn touch(&mut self, loop_: &ActiveEventLoop, touch: Touch) {
        if !self.game.failures.is_open() {
            self.game.host.queue_touch(touch);
        } else if let Some(surface) = &self.surface {
            let display = display(surface, &self.activity);
            let choice = self.game.failures.touch(display, touch);
            self.choose(loop_, choice);
        }
    }

    fn frame(&mut self) -> Result<()> {
        let surface = self.surface.as_mut().context("missing surface")?;
        let display = display(surface, &self.activity);
        if self.game.failures.is_open() {
            return self.game.draw_window(surface, display);
        }
        let controls = |game: &Session, input: &mut Input| {
            if self.bindings.is_none() {
                self.bindings = Some(NativeBindings::new(
                    game.project.manifest.input.as_ref(),
                    &game.project.manifest.actions,
                )?);
            }
            if let Some(bindings) = &self.bindings
                && !game.frame.suspended
            {
                let connected = self.devices.poll();
                let pressed = bindings.sample(&mut self.controllers, &connected);
                input.actions.extend(pressed.map(str::to_owned));
                input.movement = bindings.movement(&BTreeSet::new(), &mut self.controllers);
            }
            Ok(())
        };
        if self
            .game
            .host
            .advance(Instant::now(), display, self.audio.as_mut(), controls)?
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
        self.controllers.clear();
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
                self.bindings = None;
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
    fn new_events(&mut self, loop_: &ActiveEventLoop, _: StartCause) {
        self.read_input(loop_);
    }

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
        self.controllers.clear();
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
            WindowEvent::Touch(touch) => self.touch(loop_, touch),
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
