//! A bounded worker per MCP session. Each Project and its Rhai VM live on
//! the worker thread. Only progress and serialized results cross threads.
use crate::{build::Selection, cook, modules, profile, toolchain, workspace::Workspace};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{BuildMode, BuildOptions, CookTarget, ExportTarget};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const CAPACITY: usize = 8;
const HISTORY: usize = 32;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Build {
    revision: String,
    operation: String,
    target: ExportTarget,
    profile: BuildMode,
    #[serde(default)]
    harden: bool,
    #[serde(default, rename = "encryptAssets")]
    encrypt_assets: bool,
    #[serde(default)]
    inspector: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NamedBuild {
    revision: String,
    operation: String,
    target: ExportTarget,
    profile_name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    revision: String,
    operation: String,
    task: Task,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Task {
    Test {
        scenario: String,
        seed: Option<u32>,
        target: Option<CookTarget>,
    },
    Profile {
        scenario: String,
        warmup: Option<u32>,
        frames: Option<u32>,
        render: Option<bool>,
    },
    Cook {
        target: CookTarget,
    },
    /// Compile the native modules, without a target into the program that tests use.
    BuildModules {
        target: Option<CookTarget>,
    },
    #[schemars(skip)]
    #[serde(skip_deserializing)]
    Export {
        target: ExportTarget,
        profile: BuildMode,
        harden: bool,
        encrypt_assets: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        inspector: bool,
    },
    #[schemars(skip)]
    #[serde(skip_deserializing)]
    ExportProfile {
        target: ExportTarget,
        profile_name: String,
    },
}

impl From<NamedBuild> for Request {
    fn from(build: NamedBuild) -> Self {
        Self {
            revision: build.revision,
            operation: build.operation,
            task: Task::ExportProfile {
                target: build.target,
                profile_name: build.profile_name,
            },
        }
    }
}

impl From<Build> for Request {
    fn from(b: Build) -> Self {
        Self {
            revision: b.revision,
            operation: b.operation,
            task: Task::Export {
                target: b.target,
                profile: b.profile,
                harden: b.harden,
                encrypt_assets: b.encrypt_assets,
                inspector: b.inspector,
            },
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Handle {
    job_id: String,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Queued,
    Running,
    Cancelling,
    Publishing,
    Succeeded,
    Failed,
    Cancelled,
}

impl Status {
    fn terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

struct State {
    status: Status,
    stage: &'static str,
    completed: u64,
    total: u64,
    result: Option<Value>,
    error: Option<String>,
    manifest: Option<Value>,
}

impl State {
    fn cancel(&mut self) {
        self.status = match self.status {
            Status::Queued => Status::Cancelled,
            Status::Running => Status::Cancelling,
            // Once publication starts, report the actual outcome of the rename.
            other => other,
        };
    }
}

#[derive(Default)]
pub struct Progress(Option<Arc<Mutex<State>>>);

impl Progress {
    /// No locking on the ordinary synchronous CLI path.
    pub fn step(&self, stage: &'static str, completed: u64, total: u64) -> Result<()> {
        if let Some(state) = &self.0 {
            let mut state = state.lock().unwrap();
            ensure!(state.status == Status::Running, "job cancelled");
            state.stage = stage;
            state.completed = completed;
            state.total = total;
        }
        Ok(())
    }

    pub fn publish(&self, manifest: &Value) -> Result<()> {
        if let Some(state) = &self.0 {
            let mut state = state.lock().unwrap();
            ensure!(state.status == Status::Running, "job cancelled");
            state.stage = "publish";
            state.completed = 0;
            state.total = 1;
            state.status = Status::Publishing;
            state.manifest = Some(manifest.clone());
        }
        Ok(())
    }
}

struct Job {
    id: String,
    request: Request,
    state: Arc<Mutex<State>>,
}

impl Job {
    fn uri(&self) -> String {
        format!("rgine://project/builds/{}/project.json", self.id)
    }

    fn status(&self) -> Value {
        let s = self.state.lock().unwrap();
        json!({"jobId":self.id,"operation":self.request.operation,"revision":self.request.revision,
            "task":self.request.task,"status":s.status,"terminal":s.status.terminal(),
            "progress":{"stage":s.stage,"completed":s.completed,"total":s.total},
            "result":s.result,"error":s.error})
    }

    fn run(
        &self,
        workspace: &Workspace,
        allow_override: bool,
        host: &std::path::Path,
    ) -> Result<Value> {
        let progress = Progress(Some(self.state.clone()));
        progress.step("verify", 0, 1)?;
        let project = workspace.snapshot(|| {
            crate::model_import::read(workspace, None, &progress, |path| {
                progress.step("load", 0, 0)?;
                Ok(fs::read(workspace.source(path)?)?.into())
            })
        })?;
        ensure!(
            project.revision == self.request.revision,
            "revision conflict: expected {}, found {}",
            self.request.revision,
            project.revision
        );
        let build = match &self.request.task {
            Task::Export {
                target,
                profile,
                harden,
                encrypt_assets,
                inspector,
            } => Some(Selection {
                name: None,
                target: *target,
                mode: *profile,
                options: BuildOptions {
                    harden: *harden,
                    encrypt_assets: *encrypt_assets,
                    inspector: *inspector,
                    ..Default::default()
                },
                symbols: None,
            }),
            Task::ExportProfile {
                target,
                profile_name,
            } => Selection::named(&project, profile_name, Some(*target))?.pop(),
            _ => None,
        };
        let release = build
            .as_ref()
            .is_some_and(|build| build.mode == BuildMode::Release);
        let engine = toolchain::verify_project(&workspace.0, allow_override, release)?;
        if let Some(build) = build {
            let output = workspace.artifacts()?.join("builds").join(format!(
                "{}{}",
                self.id,
                build.suffix()
            ));
            let mut report = build.export(
                workspace,
                &project,
                &engine,
                (build.target.is_web() && !build.options.inspector).then_some(host),
                &output,
                &progress,
            )?;
            report["manifestUri"] = json!(self.uri());
            return Ok(report);
        }
        let mut result = match &self.request.task {
            Task::Export { .. } | Task::ExportProfile { .. } => unreachable!(),
            Task::Test {
                scenario,
                seed,
                target,
            } => cook::test_project(workspace, project, scenario, *seed, *target, &progress)?,
            Task::BuildModules { target } => {
                progress.step("compile", 0, 0)?;
                let options = modules::Build {
                    target: *target,
                    ..Default::default()
                };
                modules::build(workspace, &engine, options)?
            }
            Task::Cook { target } => {
                cook::run_with_progress(workspace, &project, *target, &progress)?.report
            }
            Task::Profile {
                scenario,
                warmup,
                frames,
                render,
            } => profile::measure(
                project,
                scenario,
                warmup.unwrap_or(120),
                frames.unwrap_or(300),
                render.unwrap_or(false),
                &progress,
            )?,
        };
        result["engine"] = engine;
        result["revision"] = json!(self.request.revision);
        Ok(result)
    }

    fn execute(&self, workspace: &Workspace, allow_override: bool, host: &std::path::Path) {
        {
            let mut state = self.state.lock().unwrap();
            if state.status == Status::Cancelled {
                return;
            }
            state.status = Status::Running;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.run(workspace, allow_override, host)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("job panicked")));
        let mut state = self.state.lock().unwrap();
        if state.status == Status::Cancelling {
            state.status = Status::Cancelled;
        } else {
            match result {
                Ok(value) => {
                    state.status = Status::Succeeded;
                    state.completed = state.total;
                    state.result = Some(value);
                }
                Err(e) => {
                    state.status = Status::Failed;
                    state.manifest = None;
                    state.error = Some(format!("{e:#}"));
                }
            }
        }
    }
}

pub struct Jobs {
    history: VecDeque<Arc<Job>>,
    sender: Option<mpsc::SyncSender<Arc<Job>>>,
    worker: Option<thread::JoinHandle<()>>,
    session: String,
    sequence: u64,
}

impl Jobs {
    pub fn new(root: PathBuf, allow_override: bool, host: PathBuf) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Arc<Job>>(CAPACITY);
        let worker = thread::Builder::new()
            .name("rgine-jobs".into())
            .spawn(move || {
                let workspace = Workspace(root);
                for job in rx {
                    job.execute(&workspace, allow_override, &host);
                }
            })?;
        Ok(Self {
            history: VecDeque::new(),
            sender: Some(tx),
            worker: Some(worker),
            session: format!(
                "job-{}-{}",
                std::process::id(),
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
            ),
            sequence: 0,
        })
    }

    pub fn submit(&mut self, request: Request) -> Result<Value> {
        ensure!(
            blake3::Hash::from_hex(&request.revision).is_ok(),
            "expected full project revision"
        );
        ensure!(
            (1..=96).contains(&request.operation.len())
                && request
                    .operation
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "invalid operation ID"
        );
        if let Some(job) = self
            .history
            .iter()
            .find(|j| j.request.operation == request.operation)
        {
            ensure!(
                json!(job.request) == json!(request),
                "operation ID already used"
            );
            return Ok(job.status());
        }
        self.sequence += 1;
        let job = Arc::new(Job {
            id: format!("{}-{}", self.session, self.sequence),
            request,
            state: Arc::new(Mutex::new(State {
                status: Status::Queued,
                stage: "queued",
                completed: 0,
                total: 0,
                result: None,
                error: None,
                manifest: None,
            })),
        });
        self.sender
            .as_ref()
            .unwrap()
            .try_send(job.clone())
            .map_err(|_| anyhow::anyhow!("job queue full or unavailable"))?;
        if self.history.len() >= HISTORY {
            let index = self
                .history
                .iter()
                .position(|job| job.state.lock().unwrap().status.terminal())
                .expect("bounded queue");
            self.history.remove(index);
        }
        self.history.push_back(job.clone());
        Ok(job.status())
    }

    pub fn status(&self, handle: Handle, cancel: bool) -> Result<Value> {
        let job = self
            .history
            .iter()
            .find(|j| j.id == handle.job_id)
            .context("unknown job ID in this session")?;
        if cancel {
            job.state.lock().unwrap().cancel();
        }
        Ok(job.status())
    }

    pub fn manifests(&self) -> Vec<String> {
        self.history
            .iter()
            .filter(|j| {
                let state = j.state.lock().unwrap();
                state.status == Status::Succeeded && state.manifest.is_some()
            })
            .map(|j| j.uri())
            .collect()
    }

    pub fn manifest(&self, uri: &str) -> Result<Value> {
        let job = self
            .history
            .iter()
            .find(|j| j.uri() == uri)
            .context("unknown build manifest")?;
        let state = job.state.lock().unwrap();
        ensure!(state.status == Status::Succeeded, "build not published");
        state.manifest.clone().context("job has no build manifest")
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        for job in &self.history {
            job.state.lock().unwrap().cancel();
        }
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
