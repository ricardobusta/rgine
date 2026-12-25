use anyhow::{Context, Result, ensure};
use rgine_runtime::{
    BuildMode, CookTarget, PerformanceBudget, PresentationPoolStats, Project, Session,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

pub fn profile(
    project: Project,
    name: &str,
    warmup: u32,
    frames: u32,
    render: bool,
) -> Result<Value> {
    measure(
        project,
        name,
        warmup,
        frames,
        render,
        &crate::jobs::Progress::default(),
    )
}

pub fn measure(
    project: Project,
    name: &str,
    warmup: u32,
    frames: u32,
    render: bool,
    progress: &crate::jobs::Progress,
) -> Result<Value> {
    ensure!(
        (1..=100_000).contains(&frames) && warmup <= 100_000,
        "profile frame count out of bounds"
    );
    let scenario = project.tests.get(name).context("unknown scenario")?.clone();
    let target = desktop_target();
    let budget = target
        .and_then(|target| project.manifest.budgets.get(&target))
        .and_then(|budget| budget.performance.get(name))
        .copied();
    let mut session = Session::start(project, scenario.seed)?;
    let mut particle_times = Vec::new();
    let mut modules = ModuleSamples::default();
    let mut samples = Vec::with_capacity(frames as usize);
    let mut rendering = Vec::with_capacity(frames as usize);
    let resolution = [session.frame.viewport.width, session.frame.viewport.height];
    let (mut offscreen, render_error) = if render {
        match rgine_render::Offscreen::for_tiers(
            frames,
            resolution,
            &session.project.manifest.tiers(),
        ) {
            Ok(renderer) => (Some(renderer), None),
            Err(error)
                if error
                    .downcast_ref::<rgine_render::AdapterUnavailable>()
                    .is_some() =>
            {
                (None, Some(error.to_string()))
            }
            Err(error) => return Err(error),
        }
    } else {
        (None, None)
    };
    let mut peak_gpu = rgine_render::GpuAssets::default();
    let mut peak_triangles = 0;
    let mut peak_mesh_draw_calls = 0;
    let mut peak_mesh_instances = 0;
    let mut peak_instance_upload_bytes = 0;
    let mut peak_skin_upload_bytes = 0;
    let mut peak_bytes = 0;
    let mut presentation_pool = None;
    let mut particle_pool = None;
    let (mut step, mut elapsed) = (0, 0);
    let started = Instant::now();
    for index in 0..warmup + frames {
        if index % 16 == 0 {
            progress.step("profile", index.into(), (warmup + frames).into())?;
        }
        if step == scenario.steps.len() {
            session = Session::start(session.project, scenario.seed)?;
            step = 0;
        }
        let current = &scenario.steps[step];
        let held = current.input.held();
        let input = if elapsed == 0 { &current.input } else { &held };
        let overflows_before = session.presentation_overflows();
        let particle_overflows_before = session.particle_overflows();
        session.time_particles();
        let start = Instant::now();
        session.step(input)?;
        let update_us = start.elapsed().as_secs_f64() * 1_000_000.;
        if let Some(renderer) = &mut offscreen {
            let (triangles, submission) = renderer.draw(&session, index.checked_sub(warmup))?;
            session.assets.track_gpu(renderer.gpu_work());
            if index >= warmup {
                rendering.push(submission.as_secs_f64() * 1_000_000.);
                peak_triangles = peak_triangles.max(triangles);
                peak_mesh_draw_calls = peak_mesh_draw_calls.max(renderer.mesh_draw_calls());
                peak_mesh_instances = peak_mesh_instances.max(renderer.mesh_instances());
                peak_instance_upload_bytes =
                    peak_instance_upload_bytes.max(renderer.instance_upload_bytes());
                peak_skin_upload_bytes = peak_skin_upload_bytes.max(renderer.skin_upload_bytes());
                let gpu = renderer.gpu_assets();
                if gpu.bytes() > peak_gpu.bytes() {
                    peak_gpu = gpu;
                }
            }
        }
        if index >= warmup {
            samples.push(update_us);
            modules.add(&session);
            if let Some(time) = session.time_particles() {
                particle_times.push(time.as_secs_f64() * 1_000_000.);
            }
            peak_bytes = peak_bytes.max(session.assets.resident_bytes());
            sample_pool(
                &mut presentation_pool,
                session.presentation_pool_stats(),
                session.presentation_overflows() - overflows_before,
            );
            sample_pool(
                &mut particle_pool,
                session.particle_stats(),
                session.particle_overflows() - particle_overflows_before,
            );
        }
        elapsed += 1;
        if elapsed == current.ticks {
            step += 1;
            elapsed = 0;
        }
    }
    let gpu = if let Some(renderer) = &mut offscreen {
        renderer.finish()?
    } else {
        vec![]
    };
    let gpu_timestamp_supported = offscreen
        .as_ref()
        .is_some_and(rgine_render::Offscreen::timestamps_supported);
    let gpu_timestamp_coverage =
        gpu_timestamp_supported.then_some(gpu.len() as f64 / f64::from(frames));
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
    let backend = offscreen.as_ref().map_or_else(
        || if render { "unavailable" } else { "headless" },
        |r| r.backend.as_str(),
    );
    let adapter = offscreen.as_ref().map(|r| &r.adapter);
    let tier = offscreen.as_ref().map(|r| r.tier);
    let mut report = json!({"scenario":name,"revision":session.project.revision,"seed":scenario.seed,
        "backend":backend,"adapter":adapter,"renderingTier":tier,"renderRequested":render,"renderAvailable":offscreen.is_some(),
        "renderError":render_error,"resolution":render.then_some(resolution),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "build":if cfg!(debug_assertions){"debug"}else{"release"},
        "frames":frames,"warmup":warmup,"elapsedMs":elapsed_ms,
        "cpuUpdateUs":stats(samples),"cpuRenderSubmitUs":stats(rendering),"peakTriangles":peak_triangles,"peakResidentBytes":peak_bytes,
        "peakMeshDrawCalls":render.then_some(peak_mesh_draw_calls),"peakMeshInstances":render.then_some(peak_mesh_instances),
        "peakInstanceUploadBytes":render.then_some(peak_instance_upload_bytes),
        "peakSkinUploadBytes":render.then_some(peak_skin_upload_bytes),
        "peakGpuAssetBytes":render.then_some(peak_gpu.bytes()),"gpuAssetsAtPeak":render.then_some(peak_gpu),
        "gpuTimingScope":"render_passes","gpuTimestampSupported":gpu_timestamp_supported,"gpuTimestampCoverage":gpu_timestamp_coverage,
        "gpuMs":stats(gpu),"assets":session.assets.report(),"memory":session.memory(),"presentationPool":presentation_pool,
        "particlePool":particle_pool,"particleUpdateUs":stats(particle_times)});
    modules.report(&mut report);
    if let (Some(target), Some(budget)) = (target, budget) {
        report["performance"] = verdict(target, &budget, &report);
    }
    Ok(report)
}

/// What the native modules cost in each measured tick.
#[derive(Default)]
struct ModuleSamples {
    totals: Vec<f64>,
    modules: BTreeMap<String, (Vec<f64>, usize, usize)>,
}

impl ModuleSamples {
    fn add(&mut self, session: &Session) {
        let costs = session.module_costs();
        if costs.is_empty() {
            return;
        }
        let mut total = 0.;
        for (id, cost) in costs {
            let time = cost.time.as_secs_f64() * 1_000_000.;
            total += time;
            let (times, bytes, commands) = self.modules.entry(id).or_default();
            times.push(time);
            *bytes = cost.state_bytes.max(*bytes);
            *commands = cost.commands.max(*commands);
        }
        self.totals.push(total);
    }

    fn report(self, report: &mut Value) {
        if self.modules.is_empty() {
            return;
        }
        let modules = self.modules.into_iter();
        let modules = modules.map(|(id, (times, bytes, commands))| {
            let entry = json!({"updateUs":stats(times), "peakStateBytes":bytes,
                "peakCommands":commands});
            (id, entry)
        });
        report["modules"] = Value::Object(modules.collect());
        report["moduleUpdateUs"] = stats(self.totals);
    }
}

/// The export target whose limits apply to a profile on this computer.
fn desktop_target() -> Option<CookTarget> {
    match std::env::consts::OS {
        "linux" => Some(CookTarget::Linux),
        "macos" => Some(CookTarget::Macos),
        "windows" => Some(CookTarget::Windows),
        _ => None,
    }
}

/// Compare a report with the limits of its scenario. A limit without a
/// measurement leaves `passed` null.
fn verdict(target: CookTarget, budget: &PerformanceBudget, report: &Value) -> Value {
    let rendered = report["renderAvailable"] == true;
    let checks: Vec<_> = budget
        .limits()
        .map(|(name, limit)| {
            let measured = match name {
                "max_update_p95_us" => &report["cpuUpdateUs"]["p95"],
                "max_render_submit_p95_us" => &report["cpuRenderSubmitUs"]["p95"],
                "max_gpu_p95_ms" => &report["gpuMs"]["p95"],
                "max_triangles" if rendered => &report["peakTriangles"],
                "max_mesh_draw_calls" if rendered => &report["peakMeshDrawCalls"],
                "max_module_update_p95_us" => &report["moduleUpdateUs"]["p95"],
                "max_live_particles" => &report["particlePool"]["highWater"],
                "max_particle_update_p95_us" => &report["particleUpdateUs"]["p95"],
                _ => &Value::Null,
            };
            let passed = measured.as_f64().map(|value| value <= limit);
            json!({"limit":name, "allowed":limit, "measured":measured, "passed":passed})
        })
        .collect();
    let passed = if checks.iter().any(|check| check["passed"] == false) {
        json!(false)
    } else if checks.iter().any(|check| check["passed"].is_null()) {
        Value::Null
    } else {
        json!(true)
    };
    json!({"target":target, "passed":passed, "checks":checks})
}

/// Fail unless the report has limits and meets every one of them.
pub fn enforce(report: &Value) -> Result<()> {
    let performance = report.get("performance").with_context(|| {
        format!(
            "no performance budget for scenario {} on {}",
            report["scenario"],
            std::env::consts::OS
        )
    })?;
    let failures: Vec<_> = performance["checks"]
        .as_array()
        .context("invalid performance report")?
        .iter()
        .filter(|check| check["passed"] != true)
        .map(|check| {
            let name = check["limit"].as_str().unwrap_or_default();
            let allowed = check["allowed"].as_f64().unwrap_or_default();
            if check["measured"].is_null() {
                format!("{name} was not measured")
            } else {
                format!("{name} is {allowed}, measured {}", check["measured"])
            }
        })
        .collect();
    ensure!(
        failures.is_empty(),
        "performance budget not met: {}",
        failures.join("; ")
    );
    Ok(())
}

fn sample_pool(
    report: &mut Option<PresentationPoolStats>,
    current: Option<PresentationPoolStats>,
    overflow_delta: u64,
) {
    if let Some(current) = current {
        let stats = report.get_or_insert_with(Default::default);
        stats.capacity = stats.capacity.max(current.capacity);
        stats.high_water = stats.high_water.max(current.active);
        stats.active = current.active;
        stats.rejected_insertions = stats.rejected_insertions.saturating_add(overflow_delta);
    } else if let Some(stats) = report {
        stats.active = 0;
    }
}

fn stats(mut samples: Vec<f64>) -> Value {
    if samples.is_empty() {
        return Value::Null;
    }
    samples.sort_by(f64::total_cmp);
    let p = |v: usize| samples[(samples.len() * v).div_ceil(100) - 1];
    json!({"median":p(50),"p95":p(95),"max":p(100),"samples":samples.len()})
}

/// Most that logging may add to the p95 update time of a release game.
const LOG_LIMIT_PERCENT: f64 = 1.;
/// Each tick is timed this many times. Its shortest time has the least noise
/// from other programs.
const LOG_ROUNDS: usize = 15;

/// Play one scenario with and without logging, tick by tick, and compare.
pub fn logging_cost(
    load: impl Fn() -> Result<Project>,
    name: &str,
    warmup: u32,
    frames: u32,
) -> Result<Value> {
    let project = load()?;
    let scenario = project.tests.get(name).context("unknown scenario")?;
    let inputs: Vec<_> = scenario
        .steps
        .iter()
        .flat_map(|step| {
            let held = step.input.held();
            std::iter::once(step.input.clone()).chain(std::iter::repeat_n(
                held,
                (step.ticks as usize).saturating_sub(1),
            ))
        })
        .collect();
    let (warmup, frames) = (warmup as usize, frames as usize);
    ensure!(
        !inputs.is_empty() && frames > 0 && warmup + frames <= 100_000,
        "profile frame count out of bounds"
    );
    // Logging off, a release game, and a development game.
    let start = |project: Project, mode: usize| -> Result<(Session, u64)> {
        let mut game = Session::start(project, scenario.seed)?;
        match mode {
            0 => game.disable_script_log(),
            1 => game.set_mode(BuildMode::Release),
            _ => game.set_mode(BuildMode::Development),
        }
        Ok((game, 0))
    };
    let mut games = Vec::new();
    for mode in 0..3 {
        games.push(start(load()?, mode)?);
    }
    let mut best = vec![[f64::INFINITY; 3]; warmup + frames];
    for round in 0..LOG_ROUNDS {
        for (index, best) in best.iter_mut().enumerate() {
            let tick = index % inputs.len();
            if tick == 0 {
                let played = std::mem::take(&mut games).into_iter().enumerate();
                for (mode, (game, _)) in played {
                    games.push(start(game.project, mode)?);
                }
            }
            // Change the order, because the first game loads the caches.
            for turn in 0..3 {
                let mode = (index + round + turn) % 3;
                let (game, cursor) = &mut games[mode];
                let started = Instant::now();
                game.step(&inputs[tick])?;
                if mode > 0 {
                    for record in game.log().follow(cursor) {
                        std::hint::black_box(record.to_string());
                    }
                }
                let elapsed = started.elapsed().as_secs_f64() * 1_000_000.;
                best[mode] = best[mode].min(elapsed);
            }
        }
    }
    let times = |mode: usize| stats(best[warmup..].iter().map(|tick| tick[mode]).collect());
    let [off, release, development] = [0, 1, 2].map(times);
    let percent = |on: &Value| -> Result<f64> {
        let p95 = |stats: &Value| stats["p95"].as_f64().context("no samples");
        Ok((p95(on)? / p95(&off)? - 1.) * 100.)
    };
    let cost = percent(&release)?;
    ensure!(
        cost <= LOG_LIMIT_PERCENT,
        "release logging costs {cost:.2}% of the p95 update time, limit is {LOG_LIMIT_PERCENT}%"
    );
    Ok(json!({
        "scenario":name, "revision":project.revision, "rounds":LOG_ROUNDS,
        "releaseP95Percent":cost, "limitPercent":LOG_LIMIT_PERCENT,
        "developmentP95Percent":percent(&development)?,
        "updateUs":{"off":off, "release":release, "development":development},
    }))
}

pub fn compare(before: Value, after: Value) -> Result<Value> {
    for field in [
        "scenario",
        "seed",
        "backend",
        "adapter",
        "resolution",
        "os",
        "arch",
        "build",
        "frames",
        "warmup",
    ] {
        ensure!(
            before.get(field).is_some() && before[field] == after[field],
            "incompatible profiles: {field}"
        );
    }
    if !before["gpuMs"].is_null() || !after["gpuMs"].is_null() {
        ensure!(
            before["gpuTimingScope"] == after["gpuTimingScope"],
            "incompatible GPU timing scopes"
        );
    }
    let mut deltas = json!({});
    for metric in [
        "cpuUpdateUs",
        "cpuRenderSubmitUs",
        "gpuMs",
        "particleUpdateUs",
    ] {
        if metric != "cpuUpdateUs" && before[metric].is_null() && after[metric].is_null() {
            continue;
        }
        // Reports from before this measurement stay comparable.
        if metric == "particleUpdateUs" && (before[metric].is_null() || after[metric].is_null()) {
            continue;
        }
        for field in ["median", "p95", "max"] {
            let old = before[metric][field].as_f64().context("invalid baseline")?;
            let new = after[metric][field]
                .as_f64()
                .context("invalid measurement")?;
            deltas[metric][field] = json!(new - old);
        }
    }
    for metric in ["peakTriangles", "peakResidentBytes", "peakGpuAssetBytes"] {
        if let (Some(old), Some(new)) = (before[metric].as_i64(), after[metric].as_i64()) {
            deltas[metric] = json!(new - old);
        }
    }
    for pool in ["presentationPool", "particlePool"] {
        for field in ["capacity", "active", "highWater", "overflows"] {
            if let (Some(old), Some(new)) =
                (before[pool][field].as_i64(), after[pool][field].as_i64())
            {
                deltas[pool][field] = json!(new - old);
            }
        }
    }
    Ok(json!({"delta":deltas, "before":before["revision"],"after":after["revision"]}))
}
