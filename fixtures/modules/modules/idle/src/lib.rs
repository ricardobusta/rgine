//! No entry in game.toml, so no player may contain this crate.
use rgine_module_api::{
    GameModuleV1, ModuleErrorV1, StateV1, TickInputV1, TickOutputV1, export_module, json,
};

#[derive(Default)]
struct Idle;

impl GameModuleV1 for Idle {
    fn update(&self, _: TickInputV1, _: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
        Ok(TickOutputV1::state(
            json!({"marker": "undeclared-idle-module"}),
        ))
    }
}

export_module!("idle", state_version = 1, Idle);
