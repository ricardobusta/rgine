//! Exercise what differs between targets, and fail on request.
use rgine_module_api::{
    CommandV1, GameModuleV1, ModuleErrorV1, PoseV1, StateV1, TICK_RATE, TickInputV1, TickOutputV1,
    export_module, json, math,
};

#[derive(Default)]
struct Probe;

impl GameModuleV1 for Probe {
    fn update(
        &self,
        mut input: TickInputV1,
        state: StateV1,
    ) -> Result<TickOutputV1, ModuleErrorV1> {
        if input.action("fail") {
            return Err(ModuleErrorV1::new("rule", "injected failure"));
        }
        if input.action("invalid") {
            return Ok(TickOutputV1::state(json!("not an object")));
        }
        assert!(!input.action("panic"), "injected panic");

        let speed = if input.action("spin") { 40. } else { 0. };
        let speed = math::exp(-1. / f64::from(TICK_RATE)) * state.number("speed").unwrap_or(1.)
            + speed * input.random.unit();
        let angle = state.number("angle").unwrap_or(0.) + speed / f64::from(TICK_RATE);
        let position = [math::sin(angle) * 2., 0., math::cos(angle) * 2.];
        let before = input.poses.as_ref().map(|poses| poses["box"].position);
        let mut output = TickOutputV1::state(json!({
            "angle": angle,
            "speed": speed,
            "heading": math::atan2(position[0], position[2]),
            "before": before,
            "scriptTicks": input.scene_state.as_ref().map(|state| state["ticks"].clone()),
            "rolls": [input.random.below(6), input.random.below(6)],
        }));
        output.request(CommandV1::Pose {
            entity: "box".into(),
            pose: PoseV1 {
                position,
                yaw: math::atan2(position[0], position[2]).to_degrees(),
            },
        })?;
        Ok(output)
    }
}

export_module!("probe", state_version = 1, Probe);
