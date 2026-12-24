//! Interface version 1 between Rgine and the native modules of a game.
//!
//! A module is a deterministic function of its input and its state. It must not
//! read clocks, files, threads, the environment or the network, and must not keep
//! anything in statics or cells, because a replay could not repeat that. Two more
//! things differ between targets: the iteration order of `HashMap`, so use
//! [`Map`] and [`Set`], and functions such as `f32::sin`, so use [`math`].
#![forbid(unsafe_code)]
pub mod math;
mod output;
mod random;
mod state;

pub use output::{CommandV1, TickOutputV1};
pub use random::RandomV1;
/// JSON values for [`StateV1`].
pub use serde_json::{Value, json};
pub use state::StateV1;
use std::{fmt, sync::Arc};

/// Map with the same order on every target.
pub use std::collections::BTreeMap as Map;
/// Set with the same order on every target.
pub use std::collections::BTreeSet as Set;

/// Version of the types in this crate that end in `V1`.
pub const INTERFACE: u32 = 1;
/// Fixed ticks in one second.
pub const TICK_RATE: u32 = 60;
/// Serialized size of one module's state.
pub const MAX_STATE_BYTES: usize = 64 * 1024;
/// Nested arrays and objects in one state.
pub const MAX_STATE_DEPTH: usize = 32;
/// Commands that one module returns from one tick.
pub const MAX_COMMANDS: usize = 256;
/// Largest whole number that a browser save keeps exact.
pub const MAX_INTEGER: u64 = (1 << 53) - 1;

/// The rules of one game system. The engine calls it once per tick in every
/// scene that declares it.
pub trait GameModuleV1 {
    /// Return the next state and the requests of this tick. The first call of a
    /// session gets an empty object, unless a save supplies the state.
    fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1>;

    /// Convert a saved state from an older schema to the declared one.
    fn migrate(&self, from_version: u32, saved: StateV1) -> Result<StateV1, ModuleErrorV1> {
        let _ = saved;
        Err(ModuleErrorV1::new(
            "migration",
            format!("no migration from state version {from_version}"),
        ))
    }
}

/// What a module crate exports as `MODULE`. Use [`export_module!`].
pub struct ModuleV1 {
    pub id: &'static str,
    /// Schema version of the state that this code reads and writes.
    pub state_version: u32,
    pub create: fn() -> Box<dyn GameModuleV1>,
}

/// Export a module under its stable ID.
///
/// ```
/// use rgine_module_api::*;
///
/// #[derive(Default)]
/// struct Counter;
///
/// impl GameModuleV1 for Counter {
///     fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
///         let count = state.whole("count").unwrap_or(0) + u64::from(input.action("increment"));
///         Ok(TickOutputV1::state(json!({"count": count})))
///     }
/// }
///
/// export_module!("counter", state_version = 1, Counter);
/// assert_eq!(MODULE.id, "counter");
/// ```
#[macro_export]
macro_rules! export_module {
    ($id:literal, state_version = $version:literal, $module:ty) => {
        pub static MODULE: $crate::ModuleV1 = $crate::ModuleV1 {
            id: $id,
            state_version: $version,
            create: || Box::new(<$module as Default>::default()),
        };
    };
}

/// Why the engine calls `update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseV1 {
    /// The scene has just been entered. No time passes.
    Enter,
    /// A live edit changed scene data or scripts. No time passes.
    Reload,
    /// One fixed tick of `1 / TICK_RATE` seconds.
    Step,
}

/// Controls of one player, or of all players together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControlsV1 {
    /// Buttons pressed during this tick, in order. A second press repeats the name.
    pub actions: Vec<String>,
    pub held: Set<String>,
    pub released: Vec<String>,
    /// Right and forward, from -1 to 1.
    pub movement: [f32; 2],
    /// Yaw and pitch in degrees.
    pub look: [f32; 2],
    /// Declared axes from -1 to 1. An axis with one value leaves the second at 0.
    pub axes: Map<String, [f32; 2]>,
}

/// Position in world units and rotation around Y in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseV1 {
    pub position: [f64; 3],
    pub yaw: f64,
}

/// Everything a module can know about a tick. Every participant of the tick,
/// including the scene script, sees the values that the last tick committed.
#[derive(Clone, Debug)]
pub struct TickInputV1 {
    pub tick: u64,
    pub phase: PhaseV1,
    pub scene: String,
    /// All players together.
    pub controls: ControlsV1,
    /// Each player in order, starting with player 1.
    pub players: Vec<ControlsV1>,
    /// Stable IDs of the scene's entities, in scene order.
    pub entities: Arc<[String]>,
    /// State of the scene script. Needs the `scene-state` capability.
    pub scene_state: Option<Value>,
    /// Poses of the movable entities. Needs the `poses` capability.
    pub poses: Option<Map<String, PoseV1>>,
    /// Numbers that depend on the session seed, module ID, tick and phase.
    pub random: RandomV1,
}

impl TickInputV1 {
    /// Whether any player pressed this button during the tick.
    pub fn action(&self, name: &str) -> bool {
        self.controls.actions.iter().any(|action| action == name)
    }

    pub fn held(&self, name: &str) -> bool {
        self.controls.held.contains(name)
    }
}

/// A rule that the module could not apply. The tick is rolled back and play can
/// continue. A panic ends the session instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleErrorV1 {
    /// Stable name of the problem in the module's own words.
    pub code: String,
    pub message: String,
}

impl ModuleErrorV1 {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ModuleErrorV1 {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ModuleErrorV1 {}
