mod android_device;
mod android_export;
mod build;
mod cook;
mod desktop_export;
mod engines;
mod export;
mod import;
mod jobs;
mod mcp;
mod model_import;
mod modules;
mod package_media;
mod preview;
mod profile;
mod scaffold;
mod soak;
mod symbols;
mod toolchain;
mod workspace;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{fs, path::PathBuf};
use workspace::{Workspace, atomic_write};

#[derive(Parser)]
#[command(
    version = env!("RGINE_VERSION"),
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
    /// List ADB devices or inspect a running Android app.
    AndroidDevice(android_device::Request),
    /// Start a project in the recommended folder layout.
    New(scaffold::New),
    /// Create and register a scene, script, prefab or HUD.
    Create(scaffold::Create),
    /// Move or rename a registered file and update its references. IDs stay the same.
    Move(scaffold::Move),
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
        /// Draw on this rendering tier only: portable, standard or advanced.
        #[arg(long, value_parser = parse_tier)]
        tier: Option<rgine_runtime::Tier>,
    },
    /// Prepare a content-addressed bundle for web, windows, macos, linux, ios or android.
    Cook {
        #[arg(long,default_value="web",value_parser=cook::parse_target)]
        target: rgine_runtime::CookTarget,
    },
    /// Compile the native Rust modules of the game.
    Modules {
        #[command(subcommand)]
        command: modules::Request,
    },
    /// Plan or apply a versioned text scene import.
    Import(import::Options),
    /// List the project's named build profiles.
    BuildProfiles,
    /// Build all selected targets of a named project profile.
    Build {
        #[arg(long)]
        profile: String,
        #[arg(long, value_parser = build::parse_target)]
        target: Option<rgine_runtime::ExportTarget>,
        #[arg(long)]
        web_host: Option<PathBuf>,
    },
    /// Cook and package a game build. The iOS target exports a development simulator app.
    Export {
        #[arg(long, default_value = "web", value_parser = cook::parse_target)]
        target: rgine_runtime::CookTarget,
        /// Mark this export as a development build. Release exports require a clean pinned engine.
        #[arg(long)]
        development: bool,
        /// Package the web export as an itch.io HTML5 upload ZIP.
        #[arg(long)]
        itch: bool,
        /// Compact shipped Rhai scripts; native release exports do this by default.
        #[arg(long)]
        harden: bool,
        /// Authenticate and encrypt cooked media in the web package.
        #[arg(long)]
        encrypt_assets: bool,
        /// Attach the live hierarchy inspector to a development web export.
        #[arg(long)]
        inspector: bool,
        /// Show the engine version and commit in the bottom-left corner of a web export.
        #[arg(long)]
        version_label: bool,
        #[arg(long)]
        output: Option<PathBuf>,
        /// Folder that keeps script lines and player symbols by build ID. Releases use the
        /// project's symbols folder by default. A development export writes them only here.
        #[arg(long)]
        symbols: Option<PathBuf>,
        /// Defaults to target/<platform>-host in the selected engine checkout, or to the
        /// project's own players when it has native modules.
        #[arg(long)]
        host: Option<PathBuf>,
    },
    /// Find the script line and engine functions behind an error copied from a game.
    ExplainError {
        /// File with the copied text. Reads standard input when omitted.
        text: Option<PathBuf>,
        /// Symbols folder, or one build's archive. Defaults to the project's symbols folder.
        #[arg(long)]
        symbols: Option<PathBuf>,
    },
    /// Verify the content addresses and encrypted media in an exported web directory.
    Verify {
        #[arg(long)]
        package: PathBuf,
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
    /// List, clean or remove the engine checkouts on this computer.
    Engines(engines::Options),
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
        /// Compare release logging with no logging, and fail above 1% of p95 update time.
        #[arg(long, conflicts_with = "render")]
        logs: bool,
        /// Fail if the project's performance limits for this scenario and system are not met.
        #[arg(long, conflicts_with = "logs")]
        check: bool,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Repeat a scenario for a long time and fail when memory grows.
    Soak {
        #[arg(long)]
        scenario: String,
        #[arg(long, default_value_t = 30.)]
        minutes: f64,
        /// Draw every tick with the native offscreen renderer.
        #[arg(long)]
        render: bool,
        /// Growth above the level after warmup that fails, in percent.
        #[arg(long, default_value_t = 5.)]
        limit: f64,
        /// An action that the script has to reject. It is pressed once per round.
        #[arg(long)]
        fault: Option<String>,
    },
}

#[derive(Subcommand)]
enum Comparison {
    Compare {
        baseline: PathBuf,
        candidate: PathBuf,
    },
}

fn parse_tier(value: &str) -> Result<rgine_runtime::Tier, String> {
    serde_json::from_value(json!(value))
        .map_err(|_| "expected portable, standard or advanced".to_owned())
}

/// Run the command line. A game with native modules builds this library into a
/// program of its own.
pub fn main() -> Result<()> {
    let args = Options::parse();
    if let Command::New(options) = args.command {
        println!(
            "{}",
            serde_json::to_string_pretty(&scaffold::new(options)?)?
        );
        return Ok(());
    }
    if let Command::AndroidDevice(request) = args.command {
        println!(
            "{}",
            serde_json::to_string_pretty(&android_device::run(request)?)?
        );
        return Ok(());
    }
    if let Command::Engines(options) = args.command {
        println!("{}", serde_json::to_string_pretty(&engines::run(options)?)?);
        return Ok(());
    }
    if let Command::Verify { package } = &args.command {
        println!(
            "{}",
            serde_json::to_string_pretty(&package_media::verify(package)?)?
        );
        return Ok(());
    }
    let workspace = Workspace::open(&args.project)?;
    // A first link has no earlier engine to compare with.
    if !matches!(&args.command, Command::Link { .. }) || workspace.0.join("rgine.lock").is_file() {
        engines::remember(&workspace.0);
    }
    if let Command::ExplainError { text, symbols } = &args.command {
        let text = match text {
            Some(path) => std::fs::read_to_string(path)?,
            None => std::io::read_to_string(std::io::stdin())?,
        };
        let found = symbols::explain(&workspace, symbols.as_deref(), &text)?;
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(());
    }
    if let Command::Build {
        profile,
        target,
        web_host,
    } = &args.command
    {
        let result = build::run_profile(
            &workspace,
            profile,
            *target,
            web_host.as_deref(),
            args.allow_engine_override,
        )?;
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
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
        engines::remember(&workspace.0);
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
        !is_release_export
            || !matches!(
                &args.command,
                Command::Export {
                    inspector: true,
                    ..
                }
            ),
        "scene inspector requires a development build"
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
    if matches!(
        &args.command,
        Command::Validate
            | Command::Capture { .. }
            | Command::Mcp { .. }
            | Command::Test { .. }
            | Command::Profile { command: None, .. }
            | Command::Soak { .. }
    ) {
        modules::delegate(&workspace, matches!(&args.command, Command::Mcp { .. }))?;
    }
    let web_host = |host: Option<PathBuf>| {
        host.unwrap_or_else(|| modules::players(&workspace, &engine_status).join("web-host"))
    };
    let mut enforce = false;
    let result = match args.command {
        Command::AndroidDevice(_) | Command::New(_) | Command::Engines(_) => unreachable!(),
        Command::Create(options) => scaffold::create(&workspace, options)?,
        Command::Move(options) => scaffold::move_file(&workspace, options)?,
        Command::Validate => {
            let game = rgine_runtime::Session::start(workspace.load()?, 0)?;
            rgine_render::ui_html::HudStateCheck::default().check(&game)?;
            let project = game.project;
            rgine_render::ui_html::check_project(&project)?;
            let mut warnings = workspace.version_control_warnings(&project);
            warnings.extend(rgine_render::ui_html::native_warnings(&project)?);
            json!({"name":project.manifest.name,"revision":project.revision,
                "renderingTier":project.manifest.tier,
                "scenes":project.scenes.len(),"scenarios":project.tests.keys().collect::<Vec<_>>(),
                "warnings":warnings,
                "engine":engine_status.clone()})
        }
        Command::Plan { file } => {
            workspace.plan_batch(&serde_json::from_slice(&fs::read(file)?)?)?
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
        Command::Capture { output, tier } => {
            let mut project = workspace.load()?;
            if let Some(tier) = tier {
                project.manifest.force_tier(tier)?;
            }
            let game = rgine_runtime::Session::start(project, 0)?;
            let image = rgine_render::capture(&game)?;
            let output = output.unwrap_or_else(|| {
                workspace
                    .0
                    .join(".rgine/captures")
                    .join(format!("{}-entry.png", game.project.revision))
            });
            workspace.artifacts()?;
            atomic_write(&output, &image.png)?;
            json!({"path":output,"adapter":image.adapter,"backend":image.backend,"renderingTier":image.tier,
                "revision":game.project.revision,"engine":engine_status.clone()})
        }
        Command::Mcp { host } => {
            eprintln!("Rgine engine selection: {engine_status}");
            let host = web_host(host);
            return mcp::serve(workspace, engine_status, args.allow_engine_override, host);
        }
        Command::Preview { host, port } => {
            eprintln!("Rgine engine selection: {engine_status}");
            let host = web_host(host);
            return preview::serve(workspace, &host, port);
        }
        Command::Cook { target } => {
            let mut result = cook::run(&workspace, &workspace.load()?, target)?.report;
            result["engine"] = engine_status.clone();
            result
        }
        Command::Modules {
            command: modules::Request::Build(options),
        } => modules::build(&workspace, &engine_status, options)?,
        Command::Import(options) => import::run(&workspace, options)?,
        Command::Build { .. } => unreachable!("handled before ordinary project verification"),
        Command::BuildProfiles => {
            let project = workspace.load()?;
            json!({"revision":project.revision,"profiles":project.manifest.build_profiles,
                "pendingExportTargets":build::PENDING_EXPORT_TARGETS})
        }
        Command::Verify { .. } | Command::ExplainError { .. } => unreachable!(),
        Command::Export {
            target,
            development,
            itch,
            harden,
            encrypt_assets,
            inspector,
            version_label,
            output,
            symbols,
            host,
        } => {
            use rgine_runtime::{BuildMode, BuildOptions, CookTarget, ExportTarget};
            let target = match target {
                CookTarget::Web if itch => ExportTarget::ItchHtml5Zip,
                CookTarget::Web => ExportTarget::WebStatic,
                CookTarget::Macos => ExportTarget::Macos,
                CookTarget::Linux => ExportTarget::Linux,
                CookTarget::Windows => ExportTarget::Windows,
                CookTarget::Android => ExportTarget::Android,
                CookTarget::Ios => ExportTarget::Ios,
            };
            ensure!(
                target.is_web() || !(itch || encrypt_assets || version_label),
                "--itch, --encrypt-assets and --version-label currently require the web target"
            );
            let build = build::Selection {
                name: None,
                target,
                options: BuildOptions {
                    harden,
                    encrypt_assets,
                    inspector,
                    version_label,
                },
                mode: if development {
                    BuildMode::Development
                } else {
                    BuildMode::Release
                },
                symbols,
            };
            let output = output
                .unwrap_or_else(|| workspace.0.join(".rgine/builds").join(build.output_name()));
            build.export(
                &workspace,
                &workspace.load()?,
                &engine_status,
                host.as_deref(),
                &output,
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
            eprint!("{}", cook::log_lines(&result["log"]));
            if let Some(object) = result.as_object_mut() {
                object.insert("engine".into(), engine_status.clone());
            }
            result
        }
        Command::Soak {
            scenario,
            minutes,
            render,
            limit,
            fault,
        } => {
            let options = soak::Options {
                scenario,
                minutes,
                render,
                limit,
                fault,
            };
            let mut result = soak::soak(workspace.load()?, &options, &jobs::Progress::default())?;
            result["engine"] = engine_status.clone();
            result
        }
        Command::Profile {
            command,
            scenario,
            warmup,
            frames,
            render,
            logs,
            check,
            output,
        } => {
            ensure!(
                !check || command.is_none(),
                "--check applies to a new measurement"
            );
            enforce = check;
            let result = match command {
                None if logs => profile::logging_cost(
                    || workspace.load(),
                    &scenario.context("--scenario required")?,
                    warmup,
                    frames,
                )?,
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
    if enforce {
        // The report is already written, so a failed check can be studied.
        profile::enforce(&result)?;
    }
    Ok(())
}
