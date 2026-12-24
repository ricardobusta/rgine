use crate::{MAX_COMMANDS, ModuleErrorV1, PoseV1, StateV1};
use serde_json::Value;

/// A request that the engine checks and applies after the whole tick succeeds.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum CommandV1 {
    /// Save the game with the state that this tick commits. Needs `checkpoint`.
    Checkpoint,
    /// Place a movable entity for this tick. Needs `presentation`.
    Pose { entity: String, pose: PoseV1 },
    /// Place the main camera: position, then yaw and pitch in degrees. Needs
    /// `presentation`.
    Camera([f64; 5]),
    /// Play a sound asset or an audio cue. Needs `presentation`.
    Sound(String),
}

/// The result of one update. Nothing in it takes effect if any participant of
/// the tick fails.
#[derive(Clone, Debug, PartialEq)]
pub struct TickOutputV1 {
    state: StateV1,
    commands: Vec<CommandV1>,
}

impl TickOutputV1 {
    pub fn state(value: Value) -> Self {
        StateV1::new(value).into()
    }

    /// Add a request. A tick accepts up to 256 of them from one module.
    pub fn request(&mut self, command: CommandV1) -> Result<(), ModuleErrorV1> {
        if self.commands.len() == MAX_COMMANDS {
            return Err(ModuleErrorV1::new(
                "too-many-commands",
                format!("a tick accepts {MAX_COMMANDS} commands from one module"),
            ));
        }
        self.commands.push(command);
        Ok(())
    }

    pub fn request_checkpoint(&mut self) -> Result<(), ModuleErrorV1> {
        self.request(CommandV1::Checkpoint)
    }

    pub fn into_parts(self) -> (StateV1, Vec<CommandV1>) {
        (self.state, self.commands)
    }
}

impl From<StateV1> for TickOutputV1 {
    fn from(state: StateV1) -> Self {
        Self {
            state,
            commands: Vec::new(),
        }
    }
}
