//! The next release of `counter`. It stores the count under another name, and
//! how often the player saved. `tools/test-modules.py` builds it to test the
//! saves of version 1.
use rgine_module_api::{
    GameModuleV1, ModuleErrorV1, StateV1, TickInputV1, TickOutputV1, export_module, json,
};

#[derive(Default)]
struct Counter;

impl GameModuleV1 for Counter {
    fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
        let total = state.whole("total").unwrap_or(0) + u64::from(input.action("increment"));
        let saves = state.whole("saves").unwrap_or(0) + u64::from(input.action("save"));
        // The script and the HUD still read `count`.
        let mut output =
            TickOutputV1::state(json!({"total": total, "saves": saves, "count": total}));
        if input.action("save") {
            output.request_checkpoint()?;
        }
        Ok(output)
    }

    fn migrate(&self, from_version: u32, saved: StateV1) -> Result<StateV1, ModuleErrorV1> {
        match (from_version, saved.whole("count")) {
            (1, Some(count)) => Ok(StateV1::new(
                json!({"total": count, "saves": 1, "count": count}),
            )),
            _ => Err(ModuleErrorV1::new(
                "bad-save",
                "expected a count of version 1",
            )),
        }
    }
}

export_module!("counter", state_version = 2, Counter);
