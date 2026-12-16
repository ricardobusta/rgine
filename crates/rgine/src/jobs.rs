//! A bounded worker per MCP session. Each Project and its Rhai VM live on
//! the worker thread. Only progress and serialized results cross threads.
use crate::{cook, export, profile, toolchain, workspace::Workspace};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{CookTarget, Project};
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

#[derive(Debug, Copy, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum Target {
    WebStatic,
    ItchHtml5Zip,
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Profile {
    Development,
    Release,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Build {
    revision: String,
    operation: String,
    target: Target,
    profile: Profile,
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
    #[schemars(skip)]
    #[serde(skip_deserializing)]
    Export {
        target: Target,
        profile: Profile,
    },
}

impl From<Build> for Request {
    fn from(b: Build) -> Self {
        Self {
            revision: b.revision,
            operation: b.operation,
            task: Task::Export {
                target: b.target,
                profile: b.profile,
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
        let release = matches!(
            self.request.task,
            Task::Export {
                profile: Profile::Release,
                ..
            }
        );
        ensure!(
            !(release && allow_override),
            "release export forbids engine overrides"
        );
        let engine = toolchain::verify_project(&workspace.0, allow_override, release)?;
        let project = workspace.snapshot(|| {
            Project::read(|path| {
                progress.step("load", 0, 0)?;
                Ok(fs::read(workspace.source(path)?)?)
            })
        })?;
        ensure!(
            project.revision == self.request.revision,
            "revision conflict: expected {}, found {}",
            self.request.revision,
            project.revision
        );
        let mut result = match &self.request.task {
            Task::Export { target, profile } => {
                let itch = matches!(target, Target::ItchHtml5Zip);
                let name = if itch {
                    format!("{}.zip", self.id)
                } else {
                    self.id.clone()
                };
                let output = workspace.artifacts()?.join("builds").join(name);
                let build = export::WebBuild {
                    host,
                    output: &output,
                    development: matches!(profile, Profile::Development),
                    itch,
                };
                let mut report = build.run(workspace, &project, engine, &progress)?;
                report["manifestUri"] = json!(self.uri());
                return Ok(report);
            }
            Task::Test {
                scenario,
                seed,
                target,
            } => cook::test_project(workspace, project, scenario, *seed, *target, &progress)?,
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
