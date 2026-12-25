//! Serve a development session directly from registered project inputs.
use crate::workspace::Workspace;
use anyhow::{Context, Result, anyhow};
use rgine_runtime::{CookTarget, Project};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
use tiny_http::{Method, Request, Server, StatusCode};

type Stamp = Option<(PathBuf, SystemTime, u64)>;

fn stamp(workspace: &Workspace, name: &str) -> Stamp {
    let path = workspace.source(name).ok()?;
    let meta = fs::metadata(&path).ok()?;
    Some((path, meta.modified().ok()?, meta.len()))
}

#[derive(Default)]
struct Preview {
    watched: BTreeMap<String, Stamp>,
    valid_stamps: BTreeMap<String, Stamp>,
    current: Option<Project>,
    blobs: BTreeMap<String, Arc<[u8]>>,
    index: Vec<u8>,
    revision: String,
    error: Option<String>,
}

fn player_project(project: &Project) -> Result<Project> {
    let (mut manifest, mut sources) = if project.manifest.model_import.is_some() {
        project.cook(CookTarget::Web)?
    } else {
        (project.manifest.clone(), project.sources.clone())
    };
    crate::cook::pack_shaders(project, &mut manifest, &mut sources);
    let game = toml::to_string(&manifest)?.into_bytes();
    sources.insert("game.toml".into(), game.into());
    Project::read_cached(Some(project), |name| {
        let source = sources.get(name).cloned();
        source.context("missing generated preview asset")
    })
}

impl Preview {
    fn refresh(&mut self, workspace: &Workspace) {
        if !self.watched.is_empty()
            && self
                .watched
                .iter()
                .all(|(name, previous)| stamp(workspace, name) == *previous)
        {
            return;
        }
        // Track even a missing or invalid input so the next save can recover.
        let mut watched = BTreeMap::new();
        let result = workspace.snapshot(|| {
            watched.clear();
            crate::model_import::read(
                workspace,
                self.current.as_ref(),
                &crate::jobs::Progress::default(),
                |name| {
                    let before = stamp(workspace, name);
                    let reuse = before.is_some() && self.valid_stamps.get(name) == Some(&before);
                    watched.insert(name.to_owned(), before);
                    if reuse
                        && let Some(bytes) = self.current.as_ref().and_then(|p| p.sources.get(name))
                    {
                        return Ok(bytes.clone());
                    }
                    Ok(fs::read(workspace.source(name)?)?.into())
                },
            )
        });
        // The previous project still names its modules when a save breaks the new one.
        if let Some(project) = result.as_ref().ok().or(self.current.as_ref()) {
            for name in crate::modules::watched(workspace, project).unwrap_or_default() {
                let stamp = stamp(workspace, &name);
                watched.insert(name, stamp);
            }
        }
        self.watched = watched;
        let result = result.and_then(|project| {
            rgine_render::ui_html::check_project(&project)?;
            Ok(project)
        });
        let project = match result {
            Ok(project) => project,
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                return;
            }
        };
        if self
            .current
            .as_ref()
            .is_some_and(|old| old.web_features() != project.web_features())
        {
            self.error = Some(format!(
                "physics modules changed, run {} and restart preview",
                project.web_build_command()
            ));
            return;
        }
        if self.current.as_ref().is_some_and(|old| {
            old.manifest.modules != project.manifest.modules
                || old.module_sources != project.module_sources
        }) {
            self.error = Some(
                "native modules changed. Run `rgine modules build --target web` and restart preview"
                    .into(),
            );
            return;
        }
        // The watch list retains the authoring inputs. The browser receives
        // only compiled models, the shaders its scenes use and the runtime inventory.
        let player = match player_project(&project) {
            Ok(player) => player,
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                return;
            }
        };
        let mut blobs = BTreeMap::new();
        let mut files = BTreeMap::new();
        let mut sizes = BTreeMap::new();
        for (name, bytes) in &player.sources {
            let hash = player.source_hash(name).to_hex().to_string();
            files.insert(name, hash.clone());
            sizes.insert(name, bytes.len());
            blobs.insert(hash, bytes.clone());
        }
        let stream = match player.stream_plan() {
            Ok(plan) => plan,
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                return;
            }
        };
        let mut index = json!({
            "stream":stream,
            "livePreview":true, "name":project.manifest.name, "saveId":project.manifest.save_id,
            "revision":project.revision, "files":files, "sizes":sizes, "localization":project.manifest.localization,
            "assets":player.manifest.assets, "actions":project.manifest.actions
        });
        if let Some(settings) = &project.manifest.input {
            match settings.resolve(&project.manifest.actions) {
                Ok(bindings) => index["inputBindings"] = json!(bindings),
                Err(error) => {
                    self.error = Some(format!("{error:#}"));
                    return;
                }
            }
        }
        self.index = index.to_string().into_bytes();
        self.blobs = blobs;
        self.revision.clone_from(&project.revision);
        self.current = Some(project);
        self.valid_stamps.clone_from(&self.watched);
        self.error = None;
    }
}

/// Answer one request and end its connection. `tiny_http` can queue a new
/// connection behind the open ones when several arrive together, so a kept
/// connection would leave the page waiting for a file.
fn send(req: Request, code: u16, kind: &str, bytes: &[u8]) {
    let head = format!(
        "HTTP/1.1 {code} {}\r\nConnection: close\r\nContent-Type: {kind}\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n\r\n",
        StatusCode(code).default_reason_phrase(),
        bytes.len(),
    );
    let mut writer = req.into_writer();
    // Closing a tab mid-transfer should leave other previews running.
    let _ = writer
        .write_all(head.as_bytes())
        .and_then(|()| writer.write_all(bytes))
        .and_then(|()| writer.flush());
}

/// Messages and errors from the open pages, shown in the terminal and kept in
/// `.rgine/logs/preview.log` for the current server run.
struct PageLog {
    file: fs::File,
    remaining: usize,
}

impl PageLog {
    const MAX_MESSAGE: u64 = 64 * 1024;
    const MAX_FILE: usize = 1024 * 1024;

    fn create(workspace: &Workspace) -> Result<Self> {
        let directory = workspace.artifacts()?.join("logs");
        fs::create_dir_all(&directory)?;
        Ok(Self {
            file: fs::File::create(directory.join("preview.log"))?,
            remaining: Self::MAX_FILE,
        })
    }

    fn receive(&mut self, mut request: Request) -> Result<()> {
        let mut bytes = Vec::new();
        if let Err(error) = request
            .as_reader()
            .take(Self::MAX_MESSAGE)
            .read_to_end(&mut bytes)
        {
            eprintln!("Could not read a preview message: {error}");
            return Ok(());
        }
        // Script text must not control the terminal.
        let mut text: String = String::from_utf8_lossy(&bytes)
            .chars()
            .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
            .collect();
        text.push('\n');
        eprint!("{text}");
        if text.len() <= self.remaining {
            self.remaining -= text.len();
            self.file.write_all(text.as_bytes())?;
        }
        send(request, 204, "text/plain", b"");
        Ok(())
    }
}

pub fn serve(workspace: Workspace, host: &Path, port: u16) -> Result<()> {
    let mut preview = Preview::default();
    preview.refresh(&workspace);
    if let Some(error) = &preview.error {
        return Err(anyhow!("{error}"));
    }
    let project = preview.current.as_ref();
    let project = project.context("missing preview project")?;
    crate::modules::check_player(&workspace, project, &host.join(project.web_features()))?;
    let host = crate::export::select_host(host, project)?;
    let host_file = |name: &str| {
        fs::read(host.join(name)).context("build the browser host with tools/build-web first")
    };
    let wasm = host_file("rgine_render_bg.wasm")?;
    let bindings = host_file("rgine_render.js")?;
    let server = Server::http(("127.0.0.1", port)).map_err(|error| anyhow!("{error}"))?;
    let address = server.server_addr().to_string();
    println!("http://{address}/");
    let mut log = PageLog::create(&workspace)?;
    for request in server.incoming_requests() {
        let local = request
            .headers()
            .iter()
            .any(|h| h.field.equiv("Host") && h.value.as_str() == address);
        if local && request.method() == &Method::Post && request.url() == "/log" {
            let same_page = request.headers().iter().any(|h| {
                h.field.equiv("Origin") && h.value.as_str() == format!("http://{address}")
            });
            if same_page {
                log.receive(request)?;
            } else {
                send(request, 403, "text/plain", b"Forbidden");
            }
            continue;
        }
        if !local || request.method() != &Method::Get {
            send(request, 403, "text/plain", b"Forbidden");
            continue;
        }
        let path = request
            .url()
            .split('?')
            .next()
            .unwrap_or_default()
            .to_owned();
        let page;
        let (mime, bytes): (&str, &[u8]) = match path.as_str() {
            "/" | "/index.html" => {
                page = crate::export::web_page(preview.current.as_ref());
                ("text/html", page.as_bytes())
            }
            "/player.js" => ("text/javascript", include_bytes!("../../../web/player.js")),
            "/stream.js" => ("text/javascript", include_bytes!("../../../web/stream.js")),
            "/decode.js" => ("text/javascript", include_bytes!("../../../web/decode.js")),
            "/loading.js" => ("text/javascript", include_bytes!("../../../web/loading.js")),
            "/controls.js" => (
                "text/javascript",
                include_bytes!("../../../web/controls.js"),
            ),
            "/ui-scale.js" => (
                "text/javascript",
                include_bytes!("../../../web/ui-scale.js"),
            ),
            "/errors.js" => ("text/javascript", include_bytes!("../../../web/errors.js")),
            "/sounds.js" => ("text/javascript", include_bytes!("../../../web/sounds.js")),
            "/preview.js" => ("text/javascript", include_bytes!("../../../web/preview.js")),
            "/saves.js" => ("text/javascript", include_bytes!("../../../web/saves.js")),
            "/input-settings.js" => (
                "text/javascript",
                include_bytes!("../../../web/input-settings.js"),
            ),
            "/rgine_render.js" => ("text/javascript", &bindings),
            "/rgine_render_bg.wasm" => ("application/wasm", &wasm),
            "/project.json" => {
                preview.refresh(&workspace);
                ("application/json", &preview.index)
            }
            "/changes" => {
                preview.refresh(&workspace);
                if let Some(error) = &preview.error {
                    send(
                        request,
                        200,
                        "application/json",
                        json!({"error":error}).to_string().as_bytes(),
                    );
                    continue;
                }
                if request.url().strip_prefix("/changes?revision=") == Some(&preview.revision) {
                    send(request, 204, "text/plain", b"");
                    continue;
                }
                ("application/json", &preview.index)
            }
            _ => match path
                .strip_prefix('/')
                .and_then(|key| preview.blobs.get(key))
            {
                Some(bytes) => ("application/octet-stream", bytes),
                None => {
                    send(request, 404, "text/plain", b"Missing preview resource");
                    continue;
                }
            },
        };
        send(request, 200, mime, bytes);
    }
    Ok(())
}
