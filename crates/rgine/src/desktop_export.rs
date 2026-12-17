use crate::{cook, export, jobs::Progress, workspace::Workspace};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{CookTarget, Project};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DesktopTarget {
    Macos,
    Linux,
    Windows,
}

impl DesktopTarget {
    pub fn name(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Macos => "macOS",
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }

    pub fn host(self, engine: &Value) -> PathBuf {
        engine["sourceRoot"]
            .as_str()
            .map(PathBuf::from)
            .unwrap_or_else(crate::toolchain::source_checkout_default)
            .join(format!("target/{}-host", self.name()))
    }

    fn executable(self) -> &'static str {
        if self == Self::Windows {
            "rgine-player.exe"
        } else {
            "rgine-player"
        }
    }

    fn layout(self, root: &Path, output: &Path) -> (PathBuf, PathBuf, Option<PathBuf>) {
        match self {
            Self::Macos => {
                let app = if output.extension().is_some_and(|ext| ext == "app") {
                    root.to_owned()
                } else {
                    root.join("Game.app")
                };
                let contents = app.join("Contents");
                (
                    contents.join("MacOS/rgine-player"),
                    contents.join("Resources"),
                    Some(contents.join("Info.plist")),
                )
            }
            Self::Linux | Self::Windows => (
                root.join("bin").join(self.executable()),
                root.join("share/rgine"),
                None,
            ),
        }
    }

    fn cook_target(self) -> CookTarget {
        match self {
            Self::Macos => CookTarget::Macos,
            Self::Linux => CookTarget::Linux,
            Self::Windows => CookTarget::Windows,
        }
    }
}

pub struct DesktopBuild<'a> {
    pub target: DesktopTarget,
    pub host: &'a Path,
    pub output: &'a Path,
    pub development: bool,
    pub profile_name: Option<&'a str>,
}

impl DesktopBuild<'_> {
    pub fn run(
        &self,
        workspace: &Workspace,
        project: &Project,
        engine: &Value,
        progress: &Progress,
    ) -> Result<Value> {
        let Self {
            target,
            host,
            output,
            development,
            profile_name,
        } = *self;
        ensure!(
            !export::entry_exists(output)?,
            "choose an unused build output path"
        );
        let features = project.web_features();
        let host = host.join(features);
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let bundle = cook::run_with_progress(workspace, project, target.cook_target(), progress)?;
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let (program, resources, plist) = target.layout(staging.path(), output);
        fs::create_dir_all(program.parent().unwrap())?;
        fs::create_dir_all(&resources)?;
        let notices = resources.join("NOTICES.txt");
        fs::copy(host.join(target.executable()), &program).with_context(|| {
            format!(
                "missing native player, run tools/build-{} {features}",
                target.name()
            )
        })?;
        fs::copy(host.join("NOTICES.txt"), &notices)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        }
        if !development {
            export::verify_host_contents(&host, &[program.clone(), notices], engine, features)?;
        }
        let architecture = match target {
            DesktopTarget::Macos => None,
            DesktopTarget::Linux => Some(linux_architecture(&program)?),
            DesktopTarget::Windows => Some(windows_architecture(&program)?),
        };
        if let Some(plist) = plist {
            fs::write(
                plist,
                info_plist(&bundle.manifest.name, bundle.manifest.save_id.as_deref()),
            )?;
        }
        let mut files = BTreeMap::new();
        let total = bundle.sources.len() as u64;
        for (path, bytes) in bundle.sources {
            progress.step("stage", files.len() as u64, total)?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            let blob = resources.join(&hash);
            if !blob.exists() {
                fs::write(blob, bytes)?;
            }
            files.insert(path, hash);
        }
        let profile = if development {
            "development"
        } else {
            "release"
        };
        let mut index = json!({"target":target.name(),"targetArch":architecture,"revision":project.revision,
        "name":bundle.manifest.name,"files":files,"grids":bundle.stream["grids"],
        "materialGrids":bundle.stream["materialGrids"],"buildProfile":profile,
        "engine":export::artifact_engine(engine)});
        if let Some(name) = profile_name {
            index["buildProfileName"] = json!(name);
        }
        fs::write(resources.join("project.json"), serde_json::to_vec(&index)?)?;
        let entries = export::list_files(staging.path())?;
        let size = export::package_size(&entries)?;
        let limit = project
            .manifest
            .budgets
            .get(&target.cook_target())
            .and_then(|budget| budget.max_uncompressed_bytes);
        if let Some(limit) = limit {
            ensure!(
                size <= limit,
                "{} export size budget exceeded: package needs {size} bytes, limit is {limit}",
                target.label()
            );
        }
        let entry = program
            .strip_prefix(staging.path())?
            .to_string_lossy()
            .replace('\\', "/");
        progress.publish(&index)?;
        ensure!(
            !export::entry_exists(output)?,
            "choose an unused build output path"
        );
        fs::rename(staging.path(), output)?;
        let mut report = json!({"target":target.name(),"targetArch":architecture,"revision":project.revision,"path":output,
        "entrypoint":entry,"buildProfile":profile,"packageFiles":entries.len(),
        "uncompressedBytes":size,"engine":engine,"cook":bundle.report});
        if let Some(limit) = limit {
            report["maxUncompressedBytes"] = json!(limit);
        }
        if let Some(name) = profile_name {
            report["buildProfileName"] = json!(name);
        }
        Ok(report)
    }
}

fn windows_architecture(path: &Path) -> Result<&'static str> {
    let mut file = fs::File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)
        .context("read Windows executable header")?;
    ensure!(
        &dos[..2] == b"MZ",
        "Windows runtime must be a PE executable"
    );
    let offset = u64::from(u32::from_le_bytes(dos[60..64].try_into()?));
    ensure!(
        offset >= dos.len() as u64 && offset + 26 <= file.metadata()?.len(),
        "invalid PE header offset"
    );
    file.seek(SeekFrom::Start(offset))?;
    let mut pe = [0; 26];
    file.read_exact(&mut pe).context("read Windows PE header")?;
    let optional_size = u64::from(u16::from_le_bytes([pe[20], pe[21]]));
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    ensure!(
        &pe[..4] == b"PE\0\0"
            && flags & 0x2002 == 0x0002
            && optional_size >= 112
            && offset + 24 + optional_size <= file.metadata()?.len()
            && pe[24..26] == [0x0b, 0x02],
        "Windows runtime must be a 64-bit PE executable"
    );
    match [pe[4], pe[5]] {
        [0x64, 0x86] => Ok("x86_64"),
        [0x64, 0xaa] => Ok("aarch64"),
        _ => anyhow::bail!("unsupported Windows PE architecture"),
    }
}

fn linux_architecture(path: &Path) -> Result<&'static str> {
    let mut header = [0; 24];
    fs::File::open(path)?
        .read_exact(&mut header)
        .context("read Linux ELF executable header")?;
    ensure!(
        &header[..7] == b"\x7fELF\x02\x01\x01" && matches!([header[16], header[17]], [2 | 3, 0]),
        "Linux runtime must be a 64-bit little-endian ELF executable"
    );
    match [header[18], header[19]] {
        [62, 0] => Ok("x86_64"),
        [183, 0] => Ok("aarch64"),
        _ => anyhow::bail!("unsupported Linux ELF architecture"),
    }
}

fn info_plist(name: &str, save_id: Option<&str>) -> String {
    let display = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let identity = blake3::hash(save_id.unwrap_or(name).as_bytes()).to_hex();
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>rgine-player</string>
<key>CFBundleName</key><string>{display}</string>
<key>CFBundleIdentifier</key><string>org.rgine.game.{identity}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#
    )
}
