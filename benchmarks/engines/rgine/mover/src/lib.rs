//! The `moving` workload as a native module.
use rgine_module_api::{
    CommandV1, GameModuleV1, ModuleErrorV1, PoseV1, StateV1, TickInputV1, TickOutputV1,
    export_module, json, math,
};

#[derive(Default)]
struct Mover;

impl GameModuleV1 for Mover {
    fn update(&self, input: TickInputV1, _: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
        // The ground is not movable.
        let count = input.entities.len() - 1;
        let columns = (count as f64).sqrt().ceil() as usize;
        let half = (columns - 1) as f64 * 0.55;
        let mut output = TickOutputV1::state(json!({}));
        for index in 0..count {
            let (column, row) = ((index % columns) as f64, (index / columns) as f64);
            let bob = math::sin(input.tick as f64 * 0.035 + index as f64 * 0.13) * 0.12;
            output.request(CommandV1::Pose {
                entity: format!("m{index}"),
                pose: PoseV1 {
                    position: [column * 1.1 - half, bob, half - row * 1.1],
                    yaw: ((input.tick as usize * 2 + index * 17) % 360) as f64,
                },
            })?;
        }
        Ok(output)
    }
}

export_module!("mover", state_version = 1, Mover);
