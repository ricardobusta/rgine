//! Turn a failure into a stable code and text that a player can copy.
use crate::{BuildMode, LoggedError, ScriptError, Session};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Write as _},
    sync::{Mutex, Once},
};

/// Bounded queues that drop new work when they are full.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Pool {
    Particles,
    Presentation,
    /// Playing sounds, their decoded samples and queued native audio commands.
    Audio,
    /// Pointer contacts waiting for a tick.
    Input,
}

impl Pool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Particles => "particles",
            Self::Presentation => "presentation",
            Self::Audio => "audio",
            Self::Input => "input",
        }
    }
}

/// A defect whose code does not follow from a more specific error type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Defect {
    pub code: &'static str,
    pub message: String,
}

impl fmt::Display for Defect {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}

impl std::error::Error for Defect {}

impl Defect {
    pub const HUD: &'static str = "RG-HUD";
    pub const POOL: &'static str = "RG-POOL";
    pub const PANIC: &'static str = "RG-PANIC";
    pub const GRAPHICS: &'static str = "RG-GRAPHICS";
    pub const ASSET: &'static str = "RG-ASSET";
    pub const SHADER: &'static str = "RG-SHADER";
    pub const MODULE: &'static str = "RG-MODULE";

    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn full_pool(pool: Pool, detail: &str) -> Self {
        let name = pool.name();
        Self::new(
            Self::POOL,
            format!(
                "The {name} pool is full and dropped new entries ({detail}). \
                 Raise its limit, or add \"{name}\" to allow_overflow in game.toml"
            ),
        )
    }
}

/// The code groups reports of one kind across builds.
pub fn error_code(error: &anyhow::Error) -> &'static str {
    if let Some(logged) = error.downcast_ref::<LoggedError>() {
        return error_code(&logged.error);
    }
    for cause in error.chain() {
        if cause.is::<ScriptError>() {
            return "RG-SCRIPT";
        }
        if let Some(defect) = cause.downcast_ref::<Defect>() {
            return defect.code;
        }
    }
    "RG-ENGINE"
}

/// Identity of a packaged build, read from its `project.json`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildIdentity {
    pub build_id: Option<String>,
    pub build_profile: Option<BuildMode>,
    pub revision: Option<String>,
    pub engine: EngineIdentity,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct EngineIdentity {
    pub commit: Option<String>,
}

impl BuildIdentity {
    /// A package without a profile comes from a development host.
    pub fn mode(&self) -> BuildMode {
        self.build_profile.unwrap_or(BuildMode::Development)
    }
}

pub struct FailureReport<'a> {
    pub code: &'a str,
    pub message: &'a str,
    pub count: u64,
    pub build: &'a BuildIdentity,
    pub platform: &'a str,
    pub graphics: &'a str,
    pub game: Option<&'a Session>,
    pub trace: Option<&'a str>,
}

/// Records quoted in the copied text, newest last.
const QUOTED: usize = 20;

impl fmt::Display for FailureReport<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let or_unknown = |value: &Option<String>| value.clone().unwrap_or("unknown".into());
        writeln!(out, "{}: {}", self.code, self.message)?;
        writeln!(out, "Occurrences: {}", self.count)?;
        let mode = match self.build.mode() {
            BuildMode::Development => "development",
            BuildMode::Release => "release",
        };
        writeln!(out, "Build: {} ({mode})", or_unknown(&self.build.build_id))?;
        // A package streams its files, so only its index has the full revision.
        // A live preview has no package and changes with each edit.
        let revision = match self.game {
            Some(game) if self.build.build_id.is_none() => Some(game.project.revision.clone()),
            _ => self.build.revision.clone(),
        };
        writeln!(out, "Project: {}", or_unknown(&revision))?;
        writeln!(out, "Engine: {}", or_unknown(&self.build.engine.commit))?;
        writeln!(out, "Platform: {}, {}", self.platform, self.graphics)?;
        if let Some(game) = self.game {
            let frame = &game.frame;
            writeln!(
                out,
                "Scene: {}, tick {}, seed {}",
                frame.scene, frame.tick, frame.seed
            )?;
            let records = game.log().records();
            if records.len() > 0 {
                let skip = records.len().saturating_sub(QUOTED);
                writeln!(out, "Log:")?;
                for record in records.skip(skip) {
                    writeln!(out, "  {record}")?;
                }
            }
        }
        if let Some(trace) = self.trace {
            writeln!(out, "Stack:\n{}", trace.trim_end())?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct PanicRecord {
    pub message: String,
    pub trace: Option<String>,
}

static LAST_PANIC: Mutex<Option<PanicRecord>> = Mutex::new(None);

/// Keep the message, source location and stack of a panic on any thread. The
/// default hook still prints it on native targets.
pub fn install_panic_hook() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(add_panic_hook);
}

fn add_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = info
            .payload()
            .downcast_ref::<&str>()
            .map(ToString::to_string)
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic without a message".into());
        let mut message = String::new();
        if let Some(location) = info.location() {
            let _ = write!(message, "{location}: ");
        }
        message += &text;
        #[cfg(not(target_arch = "wasm32"))]
        let trace = Some(stack::capture());
        // The browser adds its own stack to a WebAssembly error.
        #[cfg(target_arch = "wasm32")]
        let trace = None;
        let mut last = LAST_PANIC.lock().unwrap_or_else(|lock| lock.into_inner());
        // A panic while unwinding must not hide the first cause.
        last.get_or_insert(PanicRecord { message, trace });
        drop(last);
        previous(info);
    }));
}

/// Stack addresses that stay meaningful after the package loses its symbols.
#[cfg(not(target_arch = "wasm32"))]
mod stack {
    use std::fmt::Write as _;

    const MAX_FRAMES: usize = 64;

    /// Every other address is written as its distance from this function, so
    /// it does not depend on where the system loaded the player.
    #[unsafe(no_mangle)]
    #[inline(never)]
    extern "C" fn rgine_symbol_anchor() -> u32 {
        std::hint::black_box(0x5247_494e)
    }

    pub fn capture() -> String {
        let named = std::backtrace::Backtrace::force_capture().to_string();
        let anchor = rgine_symbol_anchor as extern "C" fn() -> u32 as usize;
        std::hint::black_box(rgine_symbol_anchor());
        let mut text = String::new();
        // A development player still has its names.
        if named.contains("rgine_runtime::") {
            text += &named;
        }
        for address in addresses() {
            let distance = address.wrapping_sub(anchor) as isize;
            let sign = if distance < 0 { '-' } else { '+' };
            let _ = writeln!(text, "  engine{sign}0x{:x}", distance.unsigned_abs());
        }
        text
    }

    #[cfg(unix)]
    fn addresses() -> Vec<usize> {
        use std::ffi::{c_int, c_void};
        // Part of the unwinder that every Rust program with panics links.
        unsafe extern "C" {
            fn _Unwind_Backtrace(
                visit: extern "C" fn(*mut c_void, *mut c_void) -> c_int,
                data: *mut c_void,
            ) -> c_int;
            fn _Unwind_GetIP(context: *mut c_void) -> usize;
        }
        extern "C" fn visit(context: *mut c_void, data: *mut c_void) -> c_int {
            // SAFETY: `data` is the vector below, and the unwinder passes a valid context.
            let (frames, address) =
                unsafe { (&mut *data.cast::<Vec<usize>>(), _Unwind_GetIP(context)) };
            frames.push(address);
            // Any value except 0 ends the walk.
            c_int::from(frames.len() >= MAX_FRAMES)
        }
        let mut frames = Vec::with_capacity(MAX_FRAMES);
        // SAFETY: the callback runs only during this call, while `frames` is alive.
        unsafe { _Unwind_Backtrace(visit, (&raw mut frames).cast()) };
        frames
    }

    #[cfg(windows)]
    fn addresses() -> Vec<usize> {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn RtlCaptureStackBackTrace(
                skip: u32,
                count: u32,
                frames: *mut *mut c_void,
                hash: *mut u32,
            ) -> u16;
        }
        let mut frames = [std::ptr::null_mut::<c_void>(); MAX_FRAMES];
        // SAFETY: the buffer holds MAX_FRAMES entries and the hash is optional.
        let count = unsafe {
            RtlCaptureStackBackTrace(
                0,
                MAX_FRAMES as u32,
                frames.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        frames[..usize::from(count)]
            .iter()
            .map(|frame| *frame as usize)
            .collect()
    }
}

/// Say which part of the game a panic came from. The host takes the record
/// later, with its stack. Returns the new message if the hook is installed.
#[cfg(feature = "game-modules")]
pub(crate) fn name_panic(source: &str) -> Option<String> {
    let mut last = LAST_PANIC.lock().unwrap_or_else(|lock| lock.into_inner());
    let record = last.as_mut()?;
    record.message = format!("{source}: {}", record.message);
    Some(record.message.clone())
}

pub fn take_panic() -> Option<PanicRecord> {
    LAST_PANIC
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn codes_survive_context_and_attached_logs() {
        let pool = anyhow::Error::from(Defect::full_pool(Pool::Audio, "32 voices"));
        assert_eq!(error_code(&pool), "RG-POOL");
        let wrapped = Err::<(), _>(pool).context("step 3").unwrap_err();
        assert_eq!(error_code(&wrapped), "RG-POOL");
        let logged = anyhow::Error::from(LoggedError {
            error: wrapped,
            log: "line".into(),
        });
        assert_eq!(error_code(&logged), "RG-POOL");
        assert_eq!(error_code(&anyhow::anyhow!("other")), "RG-ENGINE");
    }

    #[test]
    fn report_has_enough_identity_without_a_game() {
        let build: BuildIdentity = serde_json::from_value(serde_json::json!({
            "buildId":"abc", "buildProfile":"release", "revision":"r1",
            "engine":{"commit":"e1", "dirty":false}, "files":{}
        }))
        .unwrap();
        let text = FailureReport {
            code: "RG-ENGINE",
            message: "broken",
            count: 2,
            build: &build,
            platform: "linux x86_64",
            graphics: "Vulkan",
            game: None,
            trace: None,
        }
        .to_string();
        assert_eq!(
            text,
            "RG-ENGINE: broken\nOccurrences: 2\nBuild: abc (release)\nProject: r1\nEngine: e1\nPlatform: linux x86_64, Vulkan\n"
        );
    }
}
