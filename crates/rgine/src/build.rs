use crate::{
    android_export::AndroidBuild,
    desktop_export::{DesktopBuild, DesktopTarget},
    export::WebBuild,
    jobs::Progress,
    modules, toolchain,
    workspace::Workspace,
};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{BuildMode, BuildOptions, ExportTarget, Project};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) const PENDING_EXPORT_TARGETS: [ExportTarget; 0] = [];

pub fn parse_target(value: &str) -> std::result::Result<ExportTarget, String> {
    serde_json::from_value(json!(value)).map_err(|error| error.to_string())
}

pub(crate) struct Selection<'a> {
    pub name: Option<&'a str>,
    pub target: ExportTarget,
    pub mode: BuildMode,
    pub options: BuildOptions,
    /// Where to keep the symbols of this export. Releases always keep them.
    pub symbols: Option<PathBuf>,
}

fn desktop(target: ExportTarget) -> Option<DesktopTarget> {
    match target {
        ExportTarget::Macos => Some(DesktopTarget::Macos),
        ExportTarget::Linux => Some(DesktopTarget::Linux),
        ExportTarget::Windows => Some(DesktopTarget::Windows),
        ExportTarget::Ios => Some(DesktopTarget::Ios),
        ExportTarget::WebStatic | ExportTarget::ItchHtml5Zip | ExportTarget::Android => None,
    }
}

impl<'a> Selection<'a> {
    pub fn named(
        project: &Project,
        name: &'a str,
        target: Option<ExportTarget>,
    ) -> Result<Vec<Self>> {
        let profile = project
            .manifest
            .build_profiles
            .get(name)
            .with_context(|| format!("unknown build profile {name}"))?;
        let targets = if let Some(target) = target.as_ref() {
            ensure!(
                profile.targets.contains(target),
                "target {target:?} is not in build profile {name}"
            );
            std::slice::from_ref(target)
        } else {
            &profile.targets
        };
        for target in targets {
            project.check_tier(target.cook_target())?;
        }
        Ok(targets
            .iter()
            .map(|&target| Self {
                name: Some(name),
                target,
                mode: profile.mode,
                options: profile.options.get(&target).copied().unwrap_or_default(),
                symbols: None,
            })
            .collect())
    }

    /// Native desktop releases always ship compact scripts. Other builds ask for it.
    fn compacts_scripts(&self) -> bool {
        self.options.harden || (self.mode == BuildMode::Release && desktop(self.target).is_some())
    }

    pub fn suffix(&self) -> &'static str {
        match self.target {
            ExportTarget::ItchHtml5Zip => ".zip",
            ExportTarget::Macos | ExportTarget::Ios => ".app",
            _ => "",
        }
    }

    pub fn output_name(&self) -> &'static str {
        match self.target {
            ExportTarget::WebStatic => "web",
            ExportTarget::ItchHtml5Zip => "itch-html5.zip",
            ExportTarget::Macos => "Game.app",
            ExportTarget::Linux => "linux",
            ExportTarget::Windows => "windows",
            ExportTarget::Android => "android",
            ExportTarget::Ios => "Game-ios.app",
        }
    }

    pub fn export(
        &self,
        workspace: &Workspace,
        project: &Project,
        engine: &Value,
        host_override: Option<&Path>,
        output: &Path,
        progress: &Progress,
    ) -> Result<Value> {
        project.check_tier(self.target.cook_target())?;
        rgine_render::ui_html::check_project(project)?;
        let release = self.mode == BuildMode::Release;
        let host = host_override.map_or_else(|| self.host(workspace, engine), Path::to_owned);
        let modules = modules::provenance(workspace, project, release)?;
        modules::check_player(workspace, project, &host.join(project.web_features()))?;
        let folder = self
            .symbols
            .clone()
            .or_else(|| release.then(|| workspace.0.join("symbols")));
        let warnings = |output: &Path| Vec::from_iter(workspace.export_warning(output));
        let Some(folder) = folder else {
            let mut report = self.package(workspace, project, engine, &host, output, progress)?;
            if let Some(modules) = modules {
                report["nativeModules"] = modules;
            }
            report["warnings"] = json!(warnings(output));
            return Ok(report);
        };
        ensure!(
            !folder.starts_with(output),
            "keep the symbols outside the package"
        );
        let file = self.player_symbols(project, &host);
        ensure!(
            file.is_file() || !release,
            "the player has no symbols, build it again with tools/build-{}",
            match self.target {
                ExportTarget::WebStatic | ExportTarget::ItchHtml5Zip => "web",
                ExportTarget::Android => "android",
                target => desktop(target).map_or("web", DesktopTarget::name),
            }
        );
        let mut report = self.package(workspace, project, engine, &host, output, progress)?;
        if let Some(modules) = modules {
            report["nativeModules"] = modules;
        }
        if self.symbols.is_none() {
            workspace.ignore_symbols(project)?;
        }
        let symbols = crate::symbols::write(
            project,
            &folder,
            &report,
            self.compacts_scripts(),
            file.is_file().then_some(file.as_path()),
        )?;
        report["symbols"] = json!(symbols);
        report["warnings"] = json!(warnings(output));
        Ok(report)
    }

    /// The folder where the build scripts leave the player of this target.
    fn host(&self, workspace: &Workspace, engine: &Value) -> PathBuf {
        let name = match (self.target, desktop(self.target)) {
            (_, Some(target)) => target.name(),
            (ExportTarget::Android, _) => "android",
            _ if self.options.inspector => "web-inspector",
            _ => "web",
        };
        modules::players(workspace, engine).join(format!("{name}-host"))
    }

    /// Debug data that the player build scripts write beside the player.
    fn player_symbols(&self, project: &Project, host: &Path) -> PathBuf {
        let name = match (self.target, desktop(self.target)) {
            (_, Some(target)) => target.symbols(),
            (ExportTarget::Android, _) => "librgine_render.so",
            _ => "rgine_render_bg.wasm",
        };
        host.join(project.web_features()).join("symbols").join(name)
    }

    fn package(
        &self,
        workspace: &Workspace,
        project: &Project,
        engine: &Value,
        host: &Path,
        output: &Path,
        progress: &Progress,
    ) -> Result<Value> {
        match self.target {
            ExportTarget::Android => {
                ensure!(
                    self.mode == BuildMode::Development,
                    "Android export supports development APKs"
                );
            }
            ExportTarget::Ios => {
                ensure!(
                    self.mode == BuildMode::Development,
                    "iOS export supports development builds for the iOS Simulator"
                );
                ensure!(
                    cfg!(target_os = "macos"),
                    "iOS Simulator packaging requires macOS with Xcode"
                );
            }
            _ => {}
        }
        let development = self.mode == BuildMode::Development;
        ensure!(
            !self.options.inspector || (self.target.is_web() && development),
            "scene inspector requires a development build for web"
        );
        if let Some(target) = desktop(self.target) {
            ensure!(
                !self.options.encrypt_assets,
                "asset encryption currently requires a web target"
            );
            return DesktopBuild {
                target,
                host,
                output,
                development,
                harden: self.compacts_scripts(),
                profile_name: self.name,
            }
            .run(workspace, project, engine, progress);
        }
        if self.target == ExportTarget::Android {
            ensure!(
                !(self.options.harden || self.options.encrypt_assets),
                "hardening options currently require a web target"
            );
            return AndroidBuild {
                host,
                output,
                profile_name: self.name,
            }
            .run(workspace, project, engine, progress);
        }
        WebBuild {
            host,
            output,
            development,
            itch: self.target == ExportTarget::ItchHtml5Zip,
            harden: self.options.harden,
            encrypt_assets: self.options.encrypt_assets,
            inspector: self.options.inspector,
            version_label: self.options.version_label,
            profile_name: self.name,
        }
        .run(workspace, project, engine.clone(), progress)
    }
}

pub fn run_profile(
    workspace: &Workspace,
    name: &str,
    target: Option<ExportTarget>,
    web_host_override: Option<&Path>,
    allow_override: bool,
) -> Result<Value> {
    let project = workspace.load()?;
    let builds = Selection::named(&project, name, target)?;
    let engine = toolchain::verify_project(
        &workspace.0,
        allow_override,
        builds[0].mode == BuildMode::Release,
    )?;
    let dir = workspace.artifacts()?.join("builds");
    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}-"))
        .tempdir_in(&dir)?;
    let basename = staging
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('.'))
        .context("invalid build directory")?;
    let output = dir.join(basename);
    let mut artifacts = Vec::new();
    for build in builds {
        let host = web_host_override.filter(|_| build.target.is_web());
        let file = build.output_name();
        let mut report = build.export(
            workspace,
            &project,
            &engine,
            host,
            &staging.path().join(file),
            &Progress::default(),
        )?;
        report["path"] = json!(output.join(file));
        artifacts.push(report);
    }
    ensure!(
        !crate::export::entry_exists(&output)?,
        "build directory already exists"
    );
    fs::rename(staging.path(), &output)?;
    Ok(json!({"profile":name, "revision":project.revision, "path":output, "artifacts":artifacts}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_releases_compact_scripts_by_default() {
        let compacts = |target, mode, harden| {
            Selection {
                name: None,
                target,
                mode,
                options: BuildOptions {
                    harden,
                    ..Default::default()
                },
                symbols: None,
            }
            .compacts_scripts()
        };
        for target in [
            ExportTarget::Macos,
            ExportTarget::Linux,
            ExportTarget::Windows,
        ] {
            assert!(compacts(target, BuildMode::Release, false));
            assert!(!compacts(target, BuildMode::Development, false));
            assert!(compacts(target, BuildMode::Development, true));
        }
        assert!(!compacts(
            ExportTarget::WebStatic,
            BuildMode::Release,
            false
        ));
    }
}
