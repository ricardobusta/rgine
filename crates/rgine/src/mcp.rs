use crate::{
    jobs,
    profile::profile,
    workspace::{
        Batch, BatchCommit, Commit, Edit, PrefabCommit, PrefabEdit, SourceCommit, SourceEdit,
        SourceRead, Workspace,
    },
};
use anyhow::{Context, Result, bail, ensure};
use rgine_runtime::{Input, Session};
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Run {
    scenario: String,
    seed: Option<u32>,
    target: Option<rgine_runtime::CookTarget>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Profile {
    scenario: String,
    frames: Option<u32>,
    warmup: Option<u32>,
    render: Option<bool>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Start {
    seed: Option<u32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Step {
    ticks: u32,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Inspect {
    view: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExplainError {
    /// Text copied from the error window or the game log.
    text: String,
    /// Symbols folder or one build's archive. Defaults to the project's symbols folder.
    symbols: Option<std::path::PathBuf>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    capture: Option<bool>,
}

fn tool<T: JsonSchema>(name: &str, description: &str) -> Value {
    json!({"name":name,"description":description,"inputSchema":schema_for!(T)})
}

fn tools() -> Value {
    json!({"tools":[
        tool::<Inspect>("project_inspect","Read project, guide, schemas, manifest, capabilities, prefabs, assets, tests, scenes/ID (resolved), source-scenes/ID (local), prefabs/ID, assets/ID, or tests/ID."),
        tool::<Batch>("project_plan_batch","Validate ordered entity, hierarchy, lighting, field and source changes together, or create and move scenes, scripts, prefabs, HUDs and assets. Use source-scenes/ID for local coordinates. Returns diffs and both revisions."),
        tool::<BatchCommit>("project_apply_batch","Apply exactly the planned batch using revision, nextRevision and a fresh operation ID. Retry the same request after interruption."),
        tool::<Edit>("project_plan_edit","Validate an edit to an existing JSON pointer in a named scene. Returns a diff and expected revision."),
        tool::<Commit>("project_apply_edit","Commit one planned scene edit using its original revision and a unique operation ID. Call preview_reload to activate."),
        tool::<PrefabEdit>("project_plan_prefab_edit","Validate an edit to an existing JSON pointer in a named prefab. Returns a diff and expected revision."),
        tool::<PrefabCommit>("project_apply_prefab_edit","Commit one planned prefab edit using its original revision and a unique operation ID. Call preview_reload to activate."),
        tool::<SourceRead>("project_read_source","Read a registered Rhai scene script or ui-* HTML asset and its current source revision."),
        tool::<SourceEdit>("project_plan_source","Validate a complete edit to a registered Rhai scene script or ui-* HTML file. Returns hashes, changed content and expected revision."),
        tool::<SourceCommit>("project_apply_source","Atomically write a planned Rhai or HTML edit using its original revision and a unique operation ID. Call preview_reload to activate."),
        tool::<Start>("preview_start","Start a headless preview at the project entry scene with an optional seed."),
        tool::<Empty>("preview_reload","Validate the working copy and apply it to the current preview, keeping compatible state."),
        tool::<Input>("preview_input","Advance one tick with input. Movement is [right,forward], look is [yaw,pitch] in degrees. Pointers are applied in order. Players holds input by player number in projects with several players."),
        tool::<Step>("preview_step","Advance 1 to 3600 ticks with neutral input."),
        tool::<Snapshot>("preview_snapshot","Inspect scene, target, tick, game state, residency and applied revision. Set capture to write a PNG using the host GPU."),
        tool::<Empty>("preview_stop","Release the active preview."),
        tool::<Run>("test_run","Replay a scenario in the native simulation. Set target to verify cooked content loaded on demand and inspect bundleReads and bundleStreaming for worker timings and staging bytes. Uses the scenario seed unless overridden."),
        tool::<crate::cook::Request>("asset_cook","Prepare target variants in the project's ignored cache. Return the bundle index, byte counts and reuse statistics."),
        tool::<crate::android_device::Request>("android_device","List ADB devices or inspect a running Android package with recent process logs, CPU, memory, and Android UI frame statistics."),
        tool::<ExplainError>("error_explain","Find the script line and engine functions behind error text copied from an exported game. Uses the symbols that the export kept for the same build ID."),
        tool::<jobs::Build>("build_export","Queue web-static, itch-html5-zip, macos, linux, windows, android or ios under .rgine/builds. Native exports require a player built for that target. Android exports signed development APKs or unsigned release APKs. On macOS, ios supports development builds for the iOS Simulator. Poll job_status."),
        tool::<jobs::NamedBuild>("build_export_profile","Queue one target from a named project build profile at the given project revision. Inspect build-profiles to discover mode, targets and options."),
        tool::<jobs::Request>("job_start","Queue an asynchronous test, profile, cook or native module build for one project revision. Reuse operation only for an identical retry within this session."),
        tool::<jobs::Handle>("job_status","Read progress, status and final result for a job in this session."),
        tool::<jobs::Handle>("job_cancel","Request cancellation of a pending or running job. Poll job_status until terminal. Publishing and completed jobs keep their actual outcome."),
        tool::<Profile>("profile_run","Measure CPU update time for a named replay after warmup. Times are in microseconds.")
    ]})
}

struct Preview {
    session: Session,
    log: u64,
    hud: rgine_render::ui_html::HudStateCheck,
}

impl Preview {
    fn step(&mut self, input: &Input) -> Result<()> {
        self.session.step(input)?;
        self.session.check_pools()?;
        self.hud.check(&self.session)
    }

    /// Return the snapshot with the messages logged since the last response.
    /// A failure carries the same messages after its text.
    fn report(&mut self, result: Result<()>) -> Result<Value> {
        let records: Vec<_> = self.session.log().follow(&mut self.log).collect();
        if let Err(error) = result {
            if records.is_empty() {
                return Err(error);
            }
            let lines: Vec<_> = records.iter().map(ToString::to_string).collect();
            bail!("{error:#}\nLog before the failure:\n{}", lines.join("\n"));
        }
        let mut snapshot = self.session.snapshot();
        if !records.is_empty() {
            snapshot["log"] = json!(records);
        }
        Ok(snapshot)
    }
}

struct Server {
    workspace: Workspace,
    preview: Option<Preview>,
    engine_status: Value,
    jobs: jobs::Jobs,
}

impl Server {
    fn inspect(&self, view: &str) -> Result<Value> {
        let project = self.workspace.load()?;
        let content = match view {
            "guide" => json!(project.guide()),
            "schemas" => crate::workspace::schemas(),
            "manifest" => json!(project.manifest),
            "project" | "summary" => json!({
                "name":project.manifest.name,
                "description":project.manifest.description,
                "entry":project.manifest.entry,
                "scenes":project.manifest.scenes.keys().collect::<Vec<_>>(),
                "prefabs":project.manifest.prefabs.keys().collect::<Vec<_>>(),
                "assets":project.manifest.assets.keys().collect::<Vec<_>>(),
                "tests":project.manifest.tests.keys().collect::<Vec<_>>()
            }),
            "assets" => json!(project.manifest.assets),
            "prefabs" => json!(project.manifest.prefabs),
            "tests" => json!(project.manifest.tests),
            "build-profiles" => json!(project.manifest.build_profiles),
            "capabilities" => json!({
                "engine":self.engine_status.clone(),
                "runner":"headless",
                "tickRate":rgine_runtime::TICK_RATE,
                "preview":{"mode":"fixed-tick-simulation","active":self.preview.is_some(),
                    "capture":"optional-host-gpu","reload":"preview_reload",
                    "browser":{"command":"rgine --project PATH preview","reload":"on-save",
                        "separateSession":true,"pollIntervalMs":100}},
                "renderingTier":{"manifestField":"tier", "minimum":project.manifest.tier,
                    "targetMaximums":rgine_runtime::ExportTarget::ALL.into_iter()
                        .map(|target| (target, target.cook_target().tier()))
                        .collect::<std::collections::BTreeMap<_, _>>()},
                "scripts":"rhai",
                "entityActivation":{"scriptField":"active","snapshotField":"inactiveEntities"},
                "animationClips":{"sceneField":"skeletons.ID.clips","scriptField":"animations",
                    "eventField":"animations","snapshotField":"animations"},
                "audioCues":{"manifestField":"audio_cues","scriptField":"sound",
                    "snapshotFields":["sound","soundPlayback"]},
                "services":project.manifest.services,
                "nativeModules":{
                    "manifestField":"modules", "interface":"v1", "language":"rust",
                    "capabilities":rgine_runtime::MODULE_CAPABILITIES,
                    "scriptField":"event.modules", "snapshotFields":["modules","moduleDigest"],
                    "build":{"job":"build_modules","command":"rgine modules build"},
                    "declared":project.module_set()
                },
                "physics":{
                    "dimensions":["2d","3d"], "commands":["move","velocity","impulse"],
                    "events":["contact_started","contact_ended","sensor_entered","sensor_exited"],
                    "checkpoint":{"saveField":"save_physics","restoreField":"restore_physics","payloadField":"physics"},
                    "buildWeb":project.web_build_command()
                },
                "ui":"registered-ui-html",
                "sourceEditLimitBytes":1_048_576,
                "persistence":{"native":"sqlite","web":"indexeddb"},
                "exportTargets": if cfg!(target_os = "macos") {
                    &["web-static","itch-html5-zip","macos","ios","android"][..]
                } else if cfg!(target_os = "linux") {
                    &["web-static","itch-html5-zip","linux","android"][..]
                } else if cfg!(target_os = "windows") {
                    &["web-static","itch-html5-zip","windows","android"][..]
                } else {
                    &["web-static","itch-html5-zip","android"][..]
                },
                "pendingExportTargets":crate::build::PENDING_EXPORT_TARGETS,
                "cookTargets":["web","windows","macos","linux","ios","android"],
                "operations":[
                    "project_inspect","project_plan_batch","project_apply_batch","project_plan_edit","project_apply_edit",
                    "project_plan_prefab_edit","project_apply_prefab_edit",
                    "project_read_source","project_plan_source","project_apply_source",
                    "preview_start","preview_reload","preview_input","preview_step",
                    "preview_snapshot","preview_stop","test_run","profile_run","asset_cook","android_device","error_explain",
                    "build_export","build_export_profile","job_start","job_status","job_cancel"
                ],
                "profiling":{"cpuUpdate":true,"renderSubmit":true,"gpuTimestamps":"optional"}
            }),
            _ if view.starts_with("source-scenes/") => {
                let id = view.strip_prefix("source-scenes/").unwrap();
                let path = project.manifest.scenes.get(id).context("unknown scene")?;
                serde_json::from_slice(&project.sources[path])?
            }
            _ if view.starts_with("assets/") => {
                let id = view.strip_prefix("assets/").unwrap();
                json!(project.manifest.assets.get(id).context("unknown asset")?)
            }
            _ if view.starts_with("prefabs/") => {
                let id = view.strip_prefix("prefabs/").unwrap();
                let path = project.manifest.prefabs.get(id).context("unknown prefab")?;
                let content: Value = serde_json::from_slice(
                    project.sources.get(path).context("unknown prefab source")?,
                )?;
                json!({"path":path,"content":content})
            }
            _ if view.starts_with("tests/") => {
                let id = view.strip_prefix("tests/").unwrap();
                json!({
                    "path":project.manifest.tests.get(id).context("unknown test")?,
                    "scenario":project.tests.get(id).context("unknown test")?
                })
            }
            _ => {
                let scene = view
                    .strip_prefix("scenes/")
                    .context("unknown project view")?;
                json!(project.scenes.get(scene).context("unknown scene")?)
            }
        };
        Ok(json!({"revision":project.revision,"content":content}))
    }

    fn invoke(&mut self, name: &str, args: Value) -> Result<Value> {
        let workspace = &self.workspace;
        match name {
            "android_device" => crate::android_device::run(serde_json::from_value(args)?),
            "error_explain" => {
                let request: ExplainError = serde_json::from_value(args)?;
                let folder = request.symbols.map(|path| workspace.0.join(path));
                crate::symbols::explain(workspace, folder.as_deref(), &request.text)
            }
            "project_inspect" => {
                let inspect: Inspect = serde_json::from_value(args)?;
                self.inspect(inspect.view.as_deref().unwrap_or("manifest"))
            }
            "project_plan_batch" => workspace.plan_batch(&serde_json::from_value(args)?),
            "project_apply_batch" => workspace.apply_batch(serde_json::from_value(args)?),
            "project_plan_edit" => workspace.plan(serde_json::from_value(args)?),
            "project_apply_edit" => workspace.apply(serde_json::from_value(args)?),
            "project_plan_prefab_edit" => workspace.plan_prefab(serde_json::from_value(args)?),
            "project_apply_prefab_edit" => workspace.apply_prefab(serde_json::from_value(args)?),
            "project_read_source" => workspace.read_source(serde_json::from_value(args)?),
            "project_plan_source" => workspace.plan_source(serde_json::from_value(args)?),
            "project_apply_source" => workspace.apply_source(serde_json::from_value(args)?),
            "build_export" => self
                .jobs
                .submit(serde_json::from_value::<jobs::Build>(args)?.into()),
            "build_export_profile" => self
                .jobs
                .submit(serde_json::from_value::<jobs::NamedBuild>(args)?.into()),
            "job_start" => self.jobs.submit(serde_json::from_value(args)?),
            "job_status" | "job_cancel" => self
                .jobs
                .status(serde_json::from_value(args)?, name == "job_cancel"),
            "test_run" => {
                let opts: Run = serde_json::from_value(args)?;
                let mut result =
                    crate::cook::test(workspace, &opts.scenario, opts.seed, opts.target)?;
                if let Some(object) = result.as_object_mut() {
                    object.insert("engine".into(), self.engine_status.clone());
                }
                Ok(result)
            }
            "asset_cook" => {
                let request: crate::cook::Request = serde_json::from_value(args)?;
                let mut result =
                    crate::cook::run(workspace, &workspace.load()?, request.target)?.report;
                result["engine"] = self.engine_status.clone();
                Ok(result)
            }
            "profile_run" => {
                let opts: Profile = serde_json::from_value(args)?;
                let mut result = profile(
                    workspace.load()?,
                    &opts.scenario,
                    opts.warmup.unwrap_or(120),
                    opts.frames.unwrap_or(300),
                    opts.render.unwrap_or(false),
                )?;
                if let Some(object) = result.as_object_mut() {
                    object.insert("engine".into(), self.engine_status.clone());
                }
                Ok(result)
            }
            "preview_start" => {
                let opts: Start = serde_json::from_value(args)?;
                let session = Session::start(workspace.load()?, opts.seed.unwrap_or(0))?;
                let mut preview = Preview {
                    session,
                    log: 0,
                    hud: Default::default(),
                };
                let checked = preview.hud.check(&preview.session);
                let result = preview.report(checked)?;
                self.preview = Some(preview);
                Ok(result)
            }
            "preview_stop" => {
                serde_json::from_value::<Empty>(args)?;
                Ok(json!({"stopped":self.preview.take().is_some()}))
            }
            _ => {
                let current = self.preview.as_mut().context("start a preview first")?;
                match name {
                    "preview_input" => {
                        let input = serde_json::from_value(args)?;
                        let result = current.step(&input);
                        return current.report(result);
                    }
                    "preview_step" => {
                        let step: Step = serde_json::from_value(args)?;
                        ensure!((1..=3600).contains(&step.ticks), "ticks outside [1,3600]");
                        let result =
                            (0..step.ticks).try_for_each(|_| current.step(&Input::default()));
                        return current.report(result);
                    }
                    "preview_reload" => {
                        serde_json::from_value::<Empty>(args)?;
                        let next = workspace
                            .snapshot(|| workspace.read_project(Some(&current.session.project)))?;
                        let result = current
                            .session
                            .reload(next)
                            .and_then(|()| current.hud.check(&current.session));
                        return current.report(result);
                    }
                    "preview_snapshot" => {
                        let options: Snapshot = serde_json::from_value(args)?;
                        if options.capture == Some(true) {
                            let preview = &current.session;
                            let image = rgine_render::capture(preview)?;
                            let path = workspace.artifacts()?.join("captures").join(format!(
                                "{}-{}.png",
                                preview.project.revision, preview.frame.tick
                            ));
                            crate::workspace::atomic_write(&path, &image.png)?;
                            let mut snapshot = current.report(Ok(()))?;
                            snapshot["capture"] = json!({"path":path,"backend":image.backend,"adapter":image.adapter,"renderingTier":image.tier});
                            return Ok(snapshot);
                        }
                    }
                    _ => bail!("unknown tool {name}"),
                }
                current.report(Ok(()))
            }
        }
    }

    fn handle(&mut self, method: &str, params: &Value) -> Result<Value> {
        match method {
            "initialize" => {
                let supported = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                let protocol = if supported.contains(&asked) {
                    asked
                } else {
                    supported[0]
                };
                Ok(json!({"protocolVersion":protocol,
                    "capabilities":{"tools":{},"resources":{},"prompts":{}},
                    "serverInfo":{"name":"rgine","version":env!("CARGO_PKG_VERSION")},
                    "instructions":"Read rgine://project/guide first. Use preview_start before preview commands."}))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(tools()),
            "tools/call" => {
                let name = params["name"].as_str().context("tool name required")?;
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.invoke(name, args) {
                    Ok(data) => Ok(
                        json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data}),
                    ),
                    Err(error) => Ok(
                        json!({"isError":true,"content":[{"type":"text","text":format!("{error:#}")}]}),
                    ),
                }
            }
            "resources/list" => {
                let mut views = vec![
                    "project".to_string(),
                    "guide".to_string(),
                    "schemas".into(),
                    "manifest".into(),
                    "capabilities".into(),
                    "prefabs".into(),
                    "assets".into(),
                    "tests".into(),
                ];
                if let Ok(project) = self.workspace.load() {
                    views.extend(
                        project
                            .scenes
                            .keys()
                            .map(|id| format!("source-scenes/{id}")),
                    );
                    views.extend(project.scenes.keys().map(|id| format!("scenes/{id}")));
                    views.extend(
                        project
                            .manifest
                            .prefabs
                            .keys()
                            .map(|id| format!("prefabs/{id}")),
                    );
                    views.extend(
                        project
                            .manifest
                            .assets
                            .keys()
                            .map(|id| format!("assets/{id}")),
                    );
                    views.extend(
                        project
                            .manifest
                            .tests
                            .keys()
                            .map(|id| format!("tests/{id}")),
                    );
                }
                views.extend(
                    self.jobs
                        .manifests()
                        .iter()
                        .map(|uri| uri["rgine://project/".len()..].to_owned()),
                );
                Ok(
                    json!({"resources":views.iter().map(|id|json!({"uri":format!("rgine://project/{id}"),
                    "name":id,"mimeType":if id=="guide" {"text/markdown"} else {"application/json"}})).collect::<Vec<_>>()}),
                )
            }
            "resources/templates/list" => Ok(json!({"resourceTemplates":[]})),
            "resources/read" => {
                let uri = params["uri"].as_str().context("uri required")?;
                let view = uri
                    .strip_prefix("rgine://project/")
                    .context("unknown URI")?;
                let content = if view.starts_with("builds/") {
                    self.jobs.manifest(uri)?
                } else {
                    self.inspect(view)?
                };
                let (mime, text) = if view == "guide" {
                    (
                        "text/markdown",
                        content["content"].as_str().unwrap().to_owned(),
                    )
                } else {
                    ("application/json", content.to_string())
                };
                Ok(json!({"contents":[{"uri":uri,"mimeType":mime,"text":text}]}))
            }
            "prompts/list" => Ok(
                json!({"prompts":[{"name":"verify_game","description":"Validate the current project using its declared scenarios."}]}),
            ),
            "prompts/get" => {
                ensure!(params["name"] == "verify_game", "unknown prompt");
                Ok(
                    json!({"messages":[{"role":"user","content":{"type":"text","text":"Read rgine://project/guide. Run test_run for each scenario listed in the manifest. Report the tested revision and any failed assertions."}}]}),
                )
            }
            _ => bail!("unknown method {method}"),
        }
    }
}

pub fn serve(
    workspace: Workspace,
    engine_status: Value,
    allow_override: bool,
    host: std::path::PathBuf,
) -> Result<()> {
    let mut server = Server {
        jobs: jobs::Jobs::new(workspace.0.clone(), allow_override, host)?,
        workspace,
        preview: None,
        engine_status,
    };
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request = serde_json::from_str::<Value>(&line?);
        let reply = match request {
            Err(e) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":e.to_string()}})
            }
            Ok(r) => {
                let method = r["method"].as_str().unwrap_or_default();
                if r.get("id").is_none() {
                    continue;
                }
                match server.handle(method, &r["params"]) {
                    Ok(result) => json!({"jsonrpc":"2.0","id":r["id"],"result":result}),
                    Err(e) => {
                        let code = if e.to_string().starts_with("unknown method") {
                            -32601
                        } else {
                            -32602
                        };
                        json!({"jsonrpc":"2.0","id":r["id"],"error":{"code":code,"message":format!("{e:#}")}})
                    }
                }
            }
        };
        writeln!(stdout, "{reply}")?;
        stdout.flush()?;
    }
    Ok(())
}
