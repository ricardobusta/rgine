//! Convert authoring models into virtual RGM assets before project validation.
use crate::{
    cook,
    jobs::Progress,
    workspace::{Workspace, atomic_write},
};
use anyhow::{Context, Result, ensure};
use rgine_runtime::{Manifest, Mesh, ModelImport, ModelSource, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const CONVERTER: &[u8] = include_bytes!("model_import.py");

#[derive(Deserialize, Serialize)]
struct CachedModel {
    mesh: String,
    glb: String,
    details: Value,
}

fn paths(source: &ModelSource) -> impl Iterator<Item = &String> {
    std::iter::once(&source.path).chain(source.dependencies.iter())
}

fn key(import: &ModelImport, source: &ModelSource, hash: impl Fn(&str) -> blake3::Hash) -> String {
    let mut builder = blake3::Hasher::new();
    builder.update(CONVERTER);
    builder.update(import.blender_version.as_bytes());
    for path in paths(source) {
        builder
            .update(path.as_bytes())
            .update(&[0])
            .update(hash(path).as_bytes());
    }
    builder.finalize().to_hex().to_string()
}

fn safe_path(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && !path
            .split('/')
            .next()
            .is_some_and(|root| root.eq_ignore_ascii_case(".rgine"))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn blender() -> PathBuf {
    if let Some(path) = std::env::var_os("RGINE_BLENDER") {
        return path.into();
    }
    let app = PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender");
    if cfg!(target_os = "macos") && app.is_file() {
        return app;
    }
    "blender".into()
}

fn record(cache: &Path, key: &str) -> Option<CachedModel> {
    serde_json::from_slice(&cook::lookup(cache, key)?).ok()
}

fn cached(cache: &Path, key: &str) -> Option<Arc<[u8]>> {
    let record = record(cache, key)?;
    let glb = blake3::Hash::from_hex(&record.glb).ok()?;
    let mesh = blake3::Hash::from_hex(&record.mesh).ok()?;
    let mesh_path = cache.join(format!("{}.blob", mesh.to_hex()));
    let glb_path = cache.join(format!("model-{}.glb", glb.to_hex()));
    if !mesh_path.symlink_metadata().ok()?.is_file() || !glb_path.symlink_metadata().ok()?.is_file()
    {
        return None;
    }
    let bytes = fs::read(mesh_path).ok()?;
    if blake3::hash(&bytes) != mesh || blake3::hash(&fs::read(glb_path).ok()?) != glb {
        return None;
    }
    Some(bytes.into())
}

fn convert(
    root: &Path,
    cache_key: &str,
    version: &str,
    source: &ModelSource,
    inputs: &BTreeMap<String, Arc<[u8]>>,
    progress: &Progress,
) -> Result<Arc<[u8]>> {
    let cache = root.join("cache");
    if let Some(mesh) = cached(&cache, cache_key) {
        return Ok(mesh);
    }
    let work = tempfile::tempdir_in(root.join("temp"))?;
    let model_root = work.path().join("source");
    for path in paths(source) {
        let output = model_root.join(path);
        fs::create_dir_all(output.parent().expect("staged source parent"))?;
        fs::write(output, &inputs[path])?;
    }
    let script = work.path().join("convert.py");
    fs::write(&script, CONVERTER)?;
    let log_path = work.path().join("blender.log");
    let log = fs::File::create(&log_path)?;
    let mut blender = Command::new(blender())
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--offline-mode",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&script)
        .arg("--")
        .arg(model_root.join(&source.path))
        .arg(&model_root)
        .arg(work.path())
        .arg(version)
        .current_dir(work.path())
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .context("start Blender; set RGINE_BLENDER to the Blender executable")?;
    let started = Instant::now();
    let status = loop {
        let check = progress.step("model-conversion", 0, 1).and_then(|()| {
            ensure!(
                started.elapsed() < Duration::from_secs(120),
                "Blender conversion exceeded 120 seconds"
            );
            blender.try_wait().context("poll Blender")
        });
        match check {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = blender.kill();
                let _ = blender.wait();
                return Err(error);
            }
        }
    };
    if !status.success() {
        let mut log = fs::File::open(log_path)?;
        log.seek(SeekFrom::Start(log.metadata()?.len().saturating_sub(4096)))?;
        let mut tail = Vec::new();
        log.read_to_end(&mut tail)?;
        anyhow::bail!(
            "Blender conversion failed for {} ({status}): {}",
            source.path,
            String::from_utf8_lossy(&tail).trim()
        );
    }
    let mesh =
        fs::read(work.path().join("model.rgm")).context("Blender did not generate an RGM mesh")?;
    Mesh::decode(&mesh)?;
    let glb =
        fs::read(work.path().join("model.glb")).context("Blender did not generate a GLB file")?;
    ensure!(
        glb.get(..8) == Some(b"glTF\x02\0\0\0".as_slice()),
        "Blender output is not GLB 2"
    );
    let glb_hash = blake3::hash(&glb).to_hex().to_string();
    atomic_write(&cache.join(format!("model-{glb_hash}.glb")), &glb)?;
    let mesh_hash = cook::store_blob(&cache, &mesh)?;
    let details = serde_json::from_slice(&fs::read(work.path().join("report.json"))?)?;
    cook::store(
        &cache,
        cache_key,
        &serde_json::to_vec(&CachedModel {
            mesh: mesh_hash,
            glb: glb_hash,
            details,
        })?,
    )?;
    Ok(mesh.into())
}

pub(crate) fn read(
    workspace: &Workspace,
    previous: Option<&Project>,
    progress: &Progress,
    mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
) -> Result<Project> {
    let game = read("game.toml").context("game.toml")?;
    let manifest: Manifest = toml::from_str(std::str::from_utf8(&game)?).context("game.toml")?;
    let mut inputs = BTreeMap::from([("game.toml".to_owned(), game)]);
    if let Some(import) = manifest.model_import {
        let digits: Vec<_> = import.blender_version.split('.').collect();
        ensure!(
            digits.len() == 3 && digits.iter().all(|digit| digit.parse::<u16>().is_ok()),
            "model_import.blender_version must pin a Blender major.minor.patch version"
        );
        let mut outputs = BTreeMap::new();
        for (id, source) in &import.sources {
            let asset = manifest
                .assets
                .get(id)
                .with_context(|| format!("unknown model asset {id}"))?;
            ensure!(
                safe_path(&asset.path)
                    && asset.path.ends_with(".rgm")
                    && !workspace.0.join(&asset.path).exists()
                    && !workspace.0.join(&asset.path).is_symlink(),
                "model asset {id} requires an unused virtual .rgm path"
            );
            ensure!(
                outputs.insert(asset.path.as_str(), source).is_none(),
                "model imports share virtual path {}",
                asset.path
            );
            let extension = Path::new(&source.path)
                .extension()
                .and_then(|ext| ext.to_str());
            ensure!(
                matches!(extension, Some("blend" | "fbx")),
                "model source {} must use .blend or .fbx",
                source.path
            );
            ensure!(
                !manifest
                    .assets
                    .values()
                    .any(|asset| asset.path == source.path),
                "authoring model {} cannot also be a runtime asset",
                source.path
            );
            for path in paths(source) {
                ensure!(safe_path(path), "invalid model source path {path:?}");
                if !inputs.contains_key(path) {
                    inputs.insert(
                        path.clone(),
                        read(path).with_context(|| format!("model source {path}"))?,
                    );
                }
            }
        }
        for (path, source) in outputs {
            let root = workspace.artifacts()?;
            let cache_key = key(&import, source, |path| blake3::hash(&inputs[path]));
            let bytes = convert(
                &root,
                &cache_key,
                &import.blender_version,
                source,
                &inputs,
                progress,
            )?;
            inputs.insert(path.to_owned(), bytes);
        }
    }
    let mut project = Project::read_cached(previous, |name| {
        inputs.get(name).cloned().map_or_else(|| read(name), Ok)
    })?;
    rgine_render::materials::validate(&project)?;
    crate::modules::attach(workspace, &mut project)?;
    Ok(project)
}

pub(crate) fn report(project: &Project, cache: &Path) -> Result<Option<Value>> {
    let Some(import) = &project.manifest.model_import else {
        return Ok(None);
    };
    let mut models = serde_json::Map::new();
    for (id, source) in &import.sources {
        let key = key(import, source, |path| project.source_hash(path));
        let record = record(cache, &key).context("missing validated model cache entry")?;
        models.insert(
            id.clone(),
            json!({"key":key, "source":source.path,
            "glb":cache.join(format!("model-{}.glb", record.glb)), "details":record.details}),
        );
    }
    Ok(Some(Value::Object(models)))
}
