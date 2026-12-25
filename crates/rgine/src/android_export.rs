use crate::{cook, export, jobs::Progress, workspace::Workspace};
use anyhow::{Context, Result, bail, ensure};
use rgine_runtime::{CookTarget, Project};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub struct AndroidBuild<'a> {
    pub host: &'a Path,
    pub output: &'a Path,
    pub development: bool,
    pub harden: bool,
    pub profile_name: Option<&'a str>,
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn tool_dir(root: &Path, section: &str, name: &str) -> Result<PathBuf> {
    let directory = root.join(section);
    let mut versions = fs::read_dir(&directory)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.join(name).is_file())
        .collect::<Vec<_>>();
    versions.sort();
    versions
        .pop()
        .with_context(|| format!("missing Android SDK {section}/{name}"))
}

fn run(command: &mut Command) -> Result<()> {
    let output = command.output()?;
    if !output.status.success() {
        bail!(
            "Android packaging command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

impl AndroidBuild<'_> {
    pub fn run(
        &self,
        workspace: &Workspace,
        project: &Project,
        engine: &Value,
        progress: &Progress,
    ) -> Result<Value> {
        ensure!(
            !export::entry_exists(self.output)?,
            "choose an unused build output path"
        );
        let sdk = PathBuf::from(
            env::var_os("ANDROID_HOME").context("set ANDROID_HOME to the Android SDK")?,
        );
        let tools = tool_dir(&sdk, "build-tools", "aapt")?;
        let platform = tool_dir(&sdk, "platforms", "android.jar")?;
        let features = project.web_features();
        let host = self.host.join(features);
        let library = host.join("librgine_render.so");
        ensure!(
            library.is_file(),
            "missing Android player, run tools/build-android {}",
            project.web_features()
        );
        ensure!(
            !self.development || host.join("debug.keystore").is_file(),
            "missing Android development key, run tools/build-android"
        );
        let mut bundle =
            cook::run_with_progress(workspace, project, CookTarget::Android, progress)?;
        let protection = bundle.compact_scripts(project, self.harden, progress)?;
        let (profile, signature) = if self.development {
            ("development", "debug")
        } else {
            ("release", "unsigned")
        };
        let parent = self
            .output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let assets = staging.path().join("assets/rgine");
        fs::create_dir_all(&assets)?;
        let mut files = BTreeMap::new();
        let total = bundle.sources.len() as u64;
        for (path, bytes) in bundle.sources {
            progress.step("stage", files.len() as u64, total)?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            let blob = assets.join(&hash);
            if !blob.exists() {
                fs::write(blob, bytes)?;
            }
            files.insert(path, hash);
        }
        fs::copy(host.join("NOTICES.txt"), assets.join("NOTICES.txt"))?;
        fs::copy(host.join("NOTICES.txt"), staging.path().join("NOTICES.txt"))?;
        let identity = bundle
            .manifest
            .save_id
            .as_deref()
            .unwrap_or(&bundle.manifest.name);
        let id = format!(
            "org.rgine.game.p{}",
            &blake3::hash(identity.as_bytes()).to_hex()[..16]
        );
        let mut index = json!({"target":"android","targetArch":"aarch64","revision":project.revision,
            "name":bundle.manifest.name,"files":files,"grids":bundle.stream["grids"],
            "materialGrids":bundle.stream["materialGrids"],"buildProfile":profile,"signature":signature,
            "applicationId":id,"engine":export::artifact_engine(engine)});
        if let Some(name) = self.profile_name {
            index["buildProfileName"] = json!(name);
        }
        if let Some(protection) = &protection {
            index["protection"] = protection.clone();
        }
        crate::modules::describe(project, &mut index);
        let manifest = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"{id}\">\n<uses-sdk android:minSdkVersion=\"26\" android:targetSdkVersion=\"34\"/>\n<application android:label=\"{}\" android:hasCode=\"false\" android:extractNativeLibs=\"true\"><activity android:name=\"android.app.NativeActivity\" android:exported=\"true\" android:configChanges=\"orientation|screenSize|keyboardHidden\"><meta-data android:name=\"android.app.lib_name\" android:value=\"rgine_render\"/><intent-filter><action android:name=\"android.intent.action.MAIN\"/><category android:name=\"android.intent.category.LAUNCHER\"/></intent-filter></activity></application></manifest>\n",
            xml(&bundle.manifest.name)
        );
        let manifest_file = staging.path().join("AndroidManifest.xml");
        fs::write(&manifest_file, manifest)?;
        let lib_path = staging.path().join("lib/arm64-v8a/librgine_render.so");
        fs::create_dir_all(lib_path.parent().unwrap())?;
        fs::copy(library, &lib_path)?;
        if !self.development {
            export::verify_host_contents(
                &host,
                &[lib_path.clone(), assets.join("NOTICES.txt")],
                engine,
                features,
            )?;
        }
        export::seal_identity(&mut index, &lib_path)?;
        fs::write(assets.join("project.json"), serde_json::to_vec(&index)?)?;
        let size = export::package_size(&export::list_files(staging.path())?)?;
        let limit = project
            .manifest
            .budgets
            .get(&CookTarget::Android)
            .and_then(|b| b.max_uncompressed_bytes);
        if let Some(limit) = limit {
            ensure!(
                size <= limit,
                "Android export size budget exceeded: package needs {size} bytes, limit is {limit}"
            );
        }
        let apk = staging.path().join("Game.apk");
        run(Command::new(tools.join("aapt"))
            .arg("package")
            .arg("-f")
            .arg("-M")
            .arg(&manifest_file)
            .arg("-I")
            .arg(platform.join("android.jar"))
            .arg("-A")
            .arg(staging.path().join("assets"))
            .arg("-F")
            .arg(&apk))?;
        run(Command::new(tools.join("aapt"))
            .current_dir(staging.path())
            .arg("add")
            .arg("Game.apk")
            .arg("lib/arm64-v8a/librgine_render.so"))?;
        let aligned = staging.path().join("aligned.apk");
        run(Command::new(tools.join("zipalign"))
            .arg("-f")
            .arg("4")
            .arg(&apk)
            .arg(&aligned))?;
        fs::rename(&aligned, &apk)?;
        if self.development {
            run(Command::new(tools.join("apksigner"))
                .arg("sign")
                .arg("--ks")
                .arg(host.join("debug.keystore"))
                .arg("--ks-key-alias")
                .arg("androiddebugkey")
                .arg("--ks-pass")
                .arg("pass:android")
                .arg("--key-pass")
                .arg("pass:android")
                .arg(&apk))?;
            run(Command::new(tools.join("apksigner"))
                .arg("verify")
                .arg(&apk))?;
        }
        fs::remove_file(&manifest_file)?;
        fs::remove_dir_all(staging.path().join("assets"))?;
        fs::remove_dir_all(staging.path().join("lib"))?;
        let entries = export::list_files(staging.path())?;
        progress.publish(&index)?;
        ensure!(
            !export::entry_exists(self.output)?,
            "choose an unused build output path"
        );
        fs::rename(staging.path(), self.output)?;
        let mut report = json!({"target":"android","targetArch":"aarch64","revision":project.revision,
            "path":self.output,"buildId":index["buildId"],"entrypoint":"Game.apk","buildProfile":profile,"signature":signature,
            "applicationId":id,"packageFiles":entries.len(),"uncompressedBytes":size,"engine":engine,"cook":bundle.report});
        if let Some(protection) = protection {
            report["protection"] = protection;
        }
        if let Some(limit) = limit {
            report["maxUncompressedBytes"] = json!(limit);
        }
        if let Some(name) = self.profile_name {
            report["buildProfileName"] = json!(name);
        }
        Ok(report)
    }
}
