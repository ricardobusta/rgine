//! Shared simulation and project data for Rgine hosts.
mod assets;
mod display;
mod project;
#[cfg(not(target_arch = "wasm32"))]
pub mod saves;
mod script;
mod session;

pub use assets::*;
pub use display::*;
pub use project::*;
use script::Script;
pub use session::*;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub fn replay(project: Project, name: &str, seed: Option<u32>) -> Result<Value> {
    let scenario = project
        .tests
        .get(name)
        .with_context(|| format!("unknown scenario {name}"))?
        .clone();
    replay_scenario(project, name, &scenario, seed)
}

/// Keep the scenario outside the cooked inventory so shipping never requires test files.
pub fn replay_scenario(
    project: Project,
    name: &str,
    scenario: &Scenario,
    seed: Option<u32>,
) -> Result<Value> {
    replay_with_progress(project, name, scenario, seed, |_, _| Ok(()))
}

/// Hosts may report progress or cancel between fixed simulation ticks.
pub fn replay_with_progress(
    project: Project,
    name: &str,
    scenario: &Scenario,
    seed: Option<u32>,
    mut progress: impl FnMut(u64, u64) -> Result<()>,
) -> Result<Value> {
    let total = scenario
        .steps
        .iter()
        .map(|step| u64::from(step.ticks))
        .sum();
    let mut ticks = 0;
    let mut session = Session::start(project, seed.unwrap_or(scenario.seed))?;
    let mut assertions = 0;
    for (index, step) in scenario.steps.iter().enumerate() {
        progress(ticks, total)?;
        ticks += 1;
        session
            .step(&step.input)
            .with_context(|| format!("step {index}"))?;
        let held = Input {
            movement: step.input.movement,
            ..Default::default()
        };
        for _ in 1..step.ticks {
            if ticks % 32 == 0 {
                progress(ticks, total)?;
            }
            ticks += 1;
            session.step(&held)?;
        }
        let snapshot = session.snapshot();
        for (pointer, expected) in &step.expect {
            let actual = snapshot
                .pointer(pointer)
                .with_context(|| format!("step {index}: missing {pointer}"))?;
            ensure!(
                actual == expected,
                "{name} step {index} tick {}: {pointer} expected {expected}, got {actual}",
                session.frame.tick
            );
            assertions += 1;
        }
    }
    Ok(json!({"scenario":name,"assertions":assertions,"snapshot":session.snapshot()}))
}
