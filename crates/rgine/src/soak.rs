//! Play one scenario for a long time and compare memory with its warm level.
use crate::jobs::Progress;
use anyhow::{Context, Result, ensure};
use rgine_runtime::{Input, Project, ScriptError, Session};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Highest number of samples in one run.
const SAMPLES: u32 = 600;
/// Parts of the run that warm up, and that then set the level to hold.
const WARMUP_PARTS: u32 = 10;

pub struct Options {
    pub scenario: String,
    pub minutes: f64,
    pub render: bool,
    /// Growth above the warm level that fails the run, in percent.
    pub limit: f64,
    /// Press this action once after each round. The script has to reject it.
    pub fault: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    seconds: f64,
    ticks: u64,
    /// Memory of this process that is in RAM.
    process_bytes: Option<u64>,
    /// Payloads that the renderer holds or that its frames still use.
    gpu_payload_bytes: Option<u64>,
    /// Graphics memory behind every buffer and texture.
    gpu_allocated_bytes: Option<u64>,
}

pub fn soak(project: Project, options: &Options, progress: &Progress) -> Result<Value> {
    ensure!(
        options.minutes > 0. && options.minutes <= 1440. && options.limit > 0.,
        "soak duration or limit out of bounds"
    );
    let scenario = project
        .tests
        .get(&options.scenario)
        .context("unknown scenario")?
        .clone();
    let mut session = Session::start(project, scenario.seed)?;
    let viewport = session.frame.viewport;
    let mut screen = options
        .render
        .then(|| {
            rgine_render::Offscreen::for_tiers(
                1,
                [viewport.width, viewport.height],
                &session.project.manifest.tiers(),
            )
        })
        .transpose()?;
    let duration = Duration::from_secs_f64(options.minutes * 60.);
    let interval = duration / SAMPLES;
    let started = Instant::now();
    let mut samples: Vec<Sample> = Vec::new();
    let (mut ticks, mut rounds, mut scene_changes, mut faults) = (0, 0u64, 0u64, 0u64);
    'run: loop {
        for step in &scenario.steps {
            let held = step.input.held();
            for tick in 0..step.ticks {
                let input = if tick == 0 { &step.input } else { &held };
                let scene = session.frame.scene.clone();
                session
                    .step(input)
                    .with_context(|| format!("round {rounds}, tick {ticks}"))?;
                session.check_pools()?;
                scene_changes += u64::from(session.frame.scene != scene);
                ticks += 1;
                if let Some(screen) = &mut screen {
                    screen.draw(&session, None)?;
                    screen.wait()?;
                    session.assets.track_gpu(screen.gpu_work());
                }
                let elapsed = started.elapsed();
                if elapsed >= interval * samples.len() as u32 {
                    samples.push(Sample {
                        seconds: elapsed.as_secs_f64(),
                        ticks,
                        process_bytes: process_bytes(),
                        gpu_payload_bytes: screen.is_some().then(|| gpu_payload(&session)),
                        gpu_allocated_bytes: screen
                            .as_ref()
                            .and_then(rgine_render::Offscreen::allocated_bytes),
                    });
                    progress.step("soak", elapsed.as_secs(), duration.as_secs())?;
                }
                if elapsed >= duration {
                    break 'run;
                }
            }
        }
        rounds += 1;
        if let Some(action) = &options.fault {
            fail_once(&mut session, action)?;
            faults += 1;
        }
    }
    let measured = [
        ("process", samples.iter().map(|s| s.process_bytes).collect()),
        (
            "gpuPayload",
            samples.iter().map(|s| s.gpu_payload_bytes).collect(),
        ),
        (
            "gpuAllocated",
            samples.iter().map(|s| s.gpu_allocated_bytes).collect(),
        ),
    ];
    let mut memory = json!({});
    let mut over = Vec::new();
    for (name, values) in measured {
        let values: Option<Vec<u64>> = values;
        let Some(values) = values else {
            memory[name] = Value::Null;
            continue;
        };
        let growth = growth(&values)?;
        if growth.percent > options.limit {
            over.push(format!("{name} grew {:.2}%", growth.percent));
        }
        memory[name] = json!(growth);
    }
    ensure!(
        over.is_empty(),
        "memory passed the {}% limit after {ticks} ticks: {}\n{}",
        options.limit,
        over.join(", "),
        serde_json::to_string(&memory)?
    );
    // About sixty samples show the trend in a report.
    let trend: Vec<_> = samples.iter().step_by(samples.len().div_ceil(60)).collect();
    Ok(json!({
        "scenario":options.scenario, "revision":session.project.revision,
        "seconds":started.elapsed().as_secs_f64(), "limitPercent":options.limit,
        "ticks":ticks, "rounds":rounds, "sceneChanges":scene_changes, "scriptFaults":faults,
        "backend":screen.as_ref().map(|screen| &screen.backend),
        "adapter":screen.as_ref().map(|screen| &screen.adapter),
        "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
        "build":if cfg!(debug_assertions) {"debug"} else {"release"},
        "memory":memory, "engineMemory":session.memory(), "samples":trend,
    }))
}

/// A rejected tick leaves the session as it was, and must free its memory.
fn fail_once(session: &mut Session, action: &str) -> Result<()> {
    let input = Input {
        actions: vec![action.to_owned()],
        ..Default::default()
    };
    let error = session
        .step(&input)
        .err()
        .with_context(|| format!("the script accepted the fault {action}"))?;
    if error.chain().any(|cause| cause.is::<ScriptError>()) {
        return Ok(());
    }
    Err(error)
}

fn gpu_payload(session: &Session) -> u64 {
    let gpu = &session.memory()["gpu"];
    ["bytes", "pendingBytes"]
        .iter()
        .filter_map(|field| gpu[field].as_u64())
        .sum()
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Growth {
    warm_bytes: u64,
    peak_bytes: u64,
    percent: f64,
}

/// Skip the first tenth of the run. The highest value of the second tenth is
/// the level that the rest is compared with.
fn growth(values: &[u64]) -> Result<Growth> {
    let part = values.len() / WARMUP_PARTS as usize;
    ensure!(part > 0, "the soak was too short to measure");
    let highest = |values: &[u64]| values.iter().copied().max().unwrap_or(0);
    let warm_bytes = highest(&values[part..2 * part]);
    let peak_bytes = highest(&values[2 * part..]);
    let percent = if warm_bytes == 0 {
        0.
    } else {
        (peak_bytes as f64 / warm_bytes as f64 - 1.).max(0.) * 100.
    };
    Ok(Growth {
        warm_bytes,
        peak_bytes,
        percent,
    })
}

#[cfg(target_os = "linux")]
fn process_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(target_os = "macos")]
fn process_bytes() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<mach2::task_info::mach_task_basic_info>::uninit();
    let mut count = mach2::task_info::MACH_TASK_BASIC_INFO_COUNT;
    let status = unsafe {
        mach2::task::task_info(
            mach2::traps::mach_task_self(),
            mach2::task_info::MACH_TASK_BASIC_INFO,
            info.as_mut_ptr().cast(),
            &mut count,
        )
    };
    (status == mach2::kern_return::KERN_SUCCESS
        && count == mach2::task_info::MACH_TASK_BASIC_INFO_COUNT)
        .then(|| unsafe { info.assume_init().resident_size })
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn process_bytes() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kilobytes: u64 = String::from_utf8(output.stdout).ok()?.trim().parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(not(unix))]
fn process_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_compares_the_run_with_its_warm_level() -> Result<()> {
        let mut values = vec![100; 20];
        // A peak while the game warms up does not raise the level.
        values[0] = 500;
        assert_eq!(growth(&values)?.percent, 0.);
        values[2] = 110;
        values[19] = 121;
        let result = growth(&values)?;
        assert_eq!((result.warm_bytes, result.peak_bytes), (110, 121));
        assert!((result.percent - 10.).abs() < 1e-9);
        assert!(growth(&[1; 9]).is_err());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn the_process_size_is_known() {
        assert!(process_bytes().unwrap() > 1024 * 1024);
    }
}
