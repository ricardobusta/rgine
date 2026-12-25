//! The interfaces between the engine and a system. An engine port implements
//! them, so it can live in its own repository beside a closed SDK. The system
//! needs the Rust standard library with threads and clocks.
use crate::ui_layout::HudLayout;
use anyhow::{Result, bail};
use rgine_runtime::{Gamepad, GpuWork, Pointer, PointerPhase, Session, Viewport};
use serde_json::Value;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

pub use crate::native_audio::AudioSink;

/// The physical surface a frame is prepared for.
#[derive(Clone, Copy)]
pub struct Display {
    pub viewport: Viewport,
    pub hud_scale: f32,
}

/// Draws committed frames into the platform's window or screen.
///
/// Report a renderer that cannot continue with `Defect::GRAPHICS`. The engine
/// then calls [`Graphics::restart`] and shows the error with the new renderer.
pub trait Graphics: Sized {
    /// Graphics interface and device, for error reports.
    fn description(&self) -> String;

    /// Draw the world of a session and the HUD above it. Returns false when
    /// there is nothing to draw into, such as a minimized window.
    fn draw(&mut self, game: &Session, hud: Option<&HudLayout>) -> Result<bool>;

    /// Graphics memory in use and the frames that ended, asked for after each
    /// `draw`. Without it, the memory report shows no graphics memory.
    fn gpu_work(&mut self) -> GpuWork {
        GpuWork::default()
    }

    /// Draw boxes and text on an empty screen, without a game.
    fn draw_hud(&mut self, hud: &HudLayout) -> Result<()>;

    /// Replace a failed renderer, in the same window.
    fn restart(self) -> Result<Self>;
}

/// Where a platform keeps saved games.
pub trait Storage {
    /// Open the slots of the game with this save id. The engine may hold
    /// several handles to the same game at once.
    fn open(&self, save_id: &str) -> Result<Box<dyn SaveSlots>>;
}

pub type SharedStorage = Rc<dyn Storage>;

/// The named records of one game.
pub trait SaveSlots {
    /// The version and payload of a record.
    fn load(&self, slot: &str) -> Result<Option<(u32, Value)>>;

    /// Replace a whole record. When this returns, the new record survives the
    /// end of the process. After an error the old one is still intact. A record
    /// with a newer version must be refused.
    fn replace(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()>;

    /// The same, but this may return before the record is stored, so that a slow
    /// disk does not hold a frame. A newer record of the slot may take its place.
    /// Dropping the slots stores what is left.
    fn replace_later(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        self.replace(slot, version, payload)
    }

    /// Why an earlier `replace_later` failed, once.
    fn take_failure(&mut self) -> Option<anyhow::Error> {
        None
    }

    /// Wait until every record is stored.
    fn finish(&mut self) -> Result<()> {
        Ok(())
    }
}

/// A finger on a touch screen. The system chooses `id` and may reuse it after
/// the finger is lifted.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub id: u64,
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
}

/// What a system tells the engine between two frames.
#[derive(Clone, Debug)]
pub enum Event {
    /// The game lost the screen. It saves before the next event is read.
    Suspend,
    /// The game has the screen again.
    Resume,
    /// The system or the user closes the game. It saves before `run` returns.
    Quit,
    /// `code` is the physical key under its browser name and `text` what it types.
    Key {
        code: String,
        text: String,
        down: bool,
        repeat: bool,
    },
    Pointer(Pointer),
    Touch(Touch),
}

/// A system that the engine runs on, for use with [`crate::player::run`].
/// Systems that call the application instead, as desktop windows and phones
/// do, drive a [`crate::native_failure::NativeGame`] with the same parts.
pub trait Platform {
    type Graphics: Graphics;
    type Audio: AudioSink;

    /// Called once, before the first frame.
    fn graphics(&mut self) -> Result<Self::Graphics>;

    /// Called once. After an error the game runs without sound and says so.
    fn audio(&mut self) -> Result<Self::Audio>;

    /// The next event, or nothing when all were read.
    fn event(&mut self) -> Option<Event>;

    /// Every connected controller, with the browser's button numbers.
    fn gamepads(&mut self) -> Vec<Gamepad>;

    /// Size, safe area and scale of the current surface.
    fn display(&self) -> Display;

    fn now(&self) -> Instant {
        Instant::now()
    }

    /// Return at `until`, or earlier when an event arrives.
    fn wait(&mut self, until: Instant) {
        std::thread::sleep(until.saturating_duration_since(self.now()).min(MAX_WAIT));
    }

    /// Show text with the system's own dialog when the engine cannot draw.
    fn message(&mut self, title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }

    fn copy_text(&mut self, _text: &str) -> Result<()> {
        bail!("this system has no clipboard")
    }
}

const MAX_WAIT: Duration = Duration::from_millis(100);
