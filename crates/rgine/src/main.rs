mod cook;
mod export;
mod jobs;
mod mcp;
mod preview;
mod profile;
mod toolchain;
mod workspace;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{fs, path::PathBuf};
use workspace::{Workspace, atomic_write};

#[derive(Parser)]
#[command(
    version,
    about = "Develop, inspect, replay, and profile Rgine projects"
)]
struct Options {
    #[arg(long, global = true, default_value = ".")]
    project: PathBuf,
    /// Permit a project lock mismatch or modified engine checkout for development work.
    #[arg(long, global = true)]
    allow_engine_override: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate all declared content and compile game scripts.
    Validate,
    /// Plan ordered project changes from a JSON file, without writing source.
    Plan { file: PathBuf },
    /// Apply a batch JSON file using the two revisions returned by plan.
    Apply {
        file: PathBuf,
        #[arg(long)]
        revision: String,
        #[arg(long)]
        next_revision: String,
        #[arg(long)]
        operation: String,
    },
    /// Finalize a completed edit or roll back an interrupted partial write.
    Recover,
    /// Print the generated project guide.
    Guide,
    /// Print machine-readable project and replay schemas.
    Schemas,
    /// Render the entry scene to a PNG using the local GPU.
    Capture {
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Prepare a content-addressed bundle for web, windows, macos, linux, ios or android.
    Cook {
        #[arg(long,default_value="web",value_parser=cook::parse_target)]
        target: rgine_runtime::CookTarget,
    },
    /// Cook a new static browser build in an unused output folder.
    Export {
        /// Mark this export as a development build. Release exports require a clean pinned engine.
        #[arg(long)]
        development: bool,
        /// Package the web export as an itch.io HTML5 upload ZIP.
        #[arg(long)]
        itch: bool,
        #[arg(long)]
        output: Option<PathBuf>,
        /// Defaults to the engine checkout's target/web-host.
        #[arg(long)]
        host: Option<PathBuf>,
    },
    /// Serve MCP tools and project resources over stdio.
    Mcp {
        /// Browser host directory for MCP exports. Defaults to the engine checkout's target/web-host.
        #[arg(long)]
        host: Option<PathBuf>,
    },
    /// Start a local browser player that reloads project changes on save.
    Preview {
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Defaults to the engine checkout's target/web-host.
        #[arg(long)]
        host: Option<PathBuf>,
    },
    /// Pin this project to an engine checkout and configure its local Codex MCP server.
    Link {
        /// Engine source checkout. Defaults to the checkout this CLI was built from.
        #[arg(long)]
        engine_path: Option<PathBuf>,
        /// Explicitly replace an existing commit pin.
        #[arg(long)]
        update_pin: bool,
    },
    /// Run a fixed-step replay with assertions.
    Test {
        /// Replay against target-specific cooked files, using the native simulation.
        #[arg(long,value_parser=cook::parse_target)]
        target: Option<rgine_runtime::CookTarget>,
        #[arg(long)]
        scenario: String,
        #[arg(long)]
        seed: Option<u32>,
    },
    /// Measure CPU timing or compare two captured runs.
    Profile {
        #[command(subcommand)]
        command: Option<Comparison>,
        #[arg(long)]
        scenario: Option<String>,
        #[arg(long, default_value_t = 120)]
        warmup: u32,
        #[arg(long, default_value_t = 300)]
        frames: u32,
        /// Include the native offscreen renderer and timestamp queries when available.
        #[arg(long)]
        render: bool,
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum Comparison {
    Compare {
        baseline: PathBuf,
        candidate: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Options::parse();
    let workspace = Workspace::open(&args.project)?;
    if let Command::Link {
        engine_path,
        update_pin,
    } = &args.command
    {
        workspace.artifacts()?;
        let result = toolchain::link_project(
            &workspace.0,
            engine_path.as_deref(),
            *update_pin,
            args.allow_engine_override,
            &std::env::current_exe()?,
        )?;
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    let is_release_export = matches!(
        &args.command,
        Command::Export {
            development: false,
            ..
        }
    );
    ensure!(
        !is_release_export || !args.allow_engine_override,
        "--allow-engine-override on export requires --development"
    );
    let engine_status = if matches!(&args.command, Command::Schemas) {
        json!({"pinned":false,"override":false})
    } else {
        toolchain::verify_project(&workspace.0, args.allow_engine_override, is_release_export)?
    };
    let web_host = |host: Option<PathBuf>| {
        host.unwrap_or_else(|| {
            engine_status["sourceRoot"]
                .as_str()
                .map(PathBuf::from)
                .unwrap_or_else(toolchain::source_checkout_default)
                .join("target/web-host")
        })
    };
    let result = match args.command {
        Command::Validate => {
            let project = rgine_runtime::Session::start(workspace.load()?, 0)?.project;
            json!({"name":project.manifest.name,"revision":project.revision,
                "scenes":project.scenes.len(),"scenarios":project.tests.keys().collect::<Vec<_>>(),
                "engine":engine_status.clone()})
        }
        Command::Plan { file } => {
            workspace.plan_batch(serde_json::from_slice(&fs::read(file)?)?)?
        }
        Command::Apply {
            file,
            revision,
            next_revision,
            operation,
        } => workspace.apply_batch(workspace::BatchCommit {
            batch: serde_json::from_slice(&fs::read(file)?)?,
            revision,
            next_revision,
            operation,
        })?,
        Command::Recover => workspace.recover()?,
        Command::Guide => {
            print!("{}", workspace.load()?.guide());
            return Ok(());
        }
        Command::Schemas => workspace::schemas(),
        Command::Capture { output } => {
            let game = rgine_runtime::Session::start(workspace.load()?, 0)?;
            let image = rgine_render::capture(&game)?;
            let output = output.unwrap_or_else(|| {
                workspace
                    .0
                    .join(".rgine/captures")
                    .join(format!("{}-entry.png", game.project.revision))
            });
            workspace.artifacts()?;
            atomic_write(&output, &image.png)?;
            json!({"path":output,"adapter":image.adapter,"backend":image.backend,
                "revision":game.project.revision,"engine":engine_status.clone()})
        }
        Command::Mcp { host } => {
            eprintln!("Rgine engine selection: {engine_status}");
            let host = web_host(host);
            return mcp::serve(workspace, engine_status, args.allow_engine_override, host);
        }
        Command::Preview { host, port } => {
            eprintln!("Rgine engine selection: {engine_status}");
            return preview::serve(workspace, &web_host(host), port);
        }
        Command::Cook { target } => {
            let mut result = cook::run(&workspace, &workspace.load()?, target)?.report;
            result["engine"] = engine_status.clone();
            result
        }
        Command::Export {
            development,
            itch,
            output,
            host,
        } => {
            let output = output.unwrap_or_else(|| {
                let name = if itch { "itch-html5.zip" } else { "web" };
                workspace.0.join(".rgine/builds").join(name)
            });
            export::WebBuild {
                host: &web_host(host),
                output: &output,
                development,
                itch,
            }
            .run(
                &workspace,
                &workspace.load()?,
                engine_status.clone(),
                &jobs::Progress::default(),
            )?
        }
        Command::Link { .. } => unreachable!("handled before project verification"),
        Command::Test {
            scenario,
            seed,
            target,
        } => {
            let mut result = cook::test(&workspace, &scenario, seed, target)?;
            if let Some(object) = result.as_object_mut() {
                object.insert("engine".into(), engine_status.clone());
            }
            result
        }
        Command::Profile {
            command,
            scenario,
            warmup,
            frames,
            render,
            output,
        } => {
            let result = match command {
                Some(Comparison::Compare {
                    baseline,
                    candidate,
                }) => profile::compare(
                    serde_json::from_slice(&fs::read(baseline)?)?,
                    serde_json::from_slice(&fs::read(candidate)?)?,
                )?,
                None => profile::profile(
                    workspace.load()?,
                    &scenario.context("--scenario required")?,
                    warmup,
                    frames,
                    render,
                )?,
            };
            let mut result = result;
            if let Some(object) = result.as_object_mut() {
                object.insert("engine".into(), engine_status.clone());
            }
            if let Some(path) = output {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                atomic_write(&path, &serde_json::to_vec_pretty(&result)?)?;
            }
            result
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
