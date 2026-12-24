use rgine_module_api::{
    GameModuleV1, ModuleErrorV1, StateV1, TickInputV1, TickOutputV1, export_module, json,
};

#[derive(Default)]
struct Counter;

impl GameModuleV1 for Counter {
    fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
        let count = state.whole("count").unwrap_or(0) + u64::from(input.action("increment"));
        let mut output = TickOutputV1::state(json!({"count": count}));
        if input.action("save") {
            output.request_checkpoint()?;
        }
        Ok(output)
    }
}

export_module!("counter", state_version = 1, Counter);
