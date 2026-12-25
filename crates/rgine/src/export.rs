use crate::{cook, jobs::Progress, package_media::Media, workspace::Workspace};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const ITCH_MAX_FILES: usize = 1000;
const ITCH_MAX_PATH_CHARS: usize = 240;
const ITCH_MAX_UNCOMPRESSED_BYTES: u64 = 500 * 1024 * 1024;
const HOST_FILES: [&str; 3] = ["rgine_render.js", "rgine_render_bg.wasm", "NOTICES.txt"];

pub(crate) fn select_host(root: &Path, project: &rgine_runtime::Project) -> Result<PathBuf> {
    let features = project.web_features();
    let host = root.join(features);
    ensure!(
        features.is_empty() || HOST_FILES.iter().all(|file| host.join(file).is_file()),
        "missing browser player, run tools/build-web {features}"
    );
    Ok(host)
}

// Check the bytes already in staging. The receipt stays in the engine's
// generated workspace and is never packaged with the game.
fn verify_release_host(host: &Path, staged: &Path, engine: &Value, features: &str) -> Result<()> {
    ensure!(
        host.join("rgine-host.lock").is_file(),
        "missing browser host receipt, run tools/build-web from the pinned checkout"
    );
    verify_host_contents(
        host,
        &HOST_FILES.map(|name| staged.join(name)),
        engine,
        features,
    )
}

pub(crate) fn verify_host_contents(
    host: &Path,
    staged: &[PathBuf],
    engine: &Value,
    features: &str,
) -> Result<()> {
    let commit = engine["lockedCommit"]
        .as_str()
        .context("missing release pin")?;
    let checkout = engine["sourceRoot"]
        .as_str()
        .context("missing engine checkout")?;
    let receipt =
        fs::read_to_string(host.join("rgine-host.lock")).context("missing runtime receipt")?;
    let mut lines = receipt.lines();
    ensure!(
        lines.next() == Some(commit),
        "runtime was not built from the clean pinned commit"
    );
    ensure!(
        lines.next() == Some(features),
        "runtime has the wrong modules"
    );
    let staged = staged
        .iter()
        .map(|path| path.canonicalize())
        .collect::<std::io::Result<Vec<_>>>()?;
    let hashes = std::process::Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(["hash-object", "--no-filters", "--"])
        .args(staged.iter())
        .output()
        .context("hash staged runtime")?;
    let output = std::str::from_utf8(&hashes.stdout)?;
    ensure!(
        hashes.status.success()
            && output.lines().count() == staged.len()
            && lines.eq(output.lines()),
        "runtime files differ from their build receipt"
    );
    Ok(())
}

struct ArchiveEntry {
    name: String,
    size: u32,
    compressed: u32,
    crc32: u32,
    local_offset: u32,
}

pub(crate) fn artifact_engine(engine: &Value) -> Value {
    json!({
        "pinned":engine.get("pinned").cloned().unwrap_or(Value::Bool(false)),
        "repository":engine.get("repository").cloned(),
        "commit":engine.get("commit").cloned(),
        "lockedRepository":engine.get("lockedRepository").cloned(),
        "lockedCommit":engine.get("lockedCommit").cloned(),
        "dirty":engine.get("dirty").cloned().unwrap_or(Value::Bool(false)),
        "dirtyDiffHash":engine.get("dirtyDiffHash").cloned(),
        "override":engine.get("override").cloned().unwrap_or(Value::Bool(false))
    })
}

/// Name the build by its player and complete index: content, engine, mode and
/// target. Two builds of one player can place the same code at other addresses.
pub(crate) fn seal_identity(index: &mut Value, player: &Path) -> Result<()> {
    let mut hash = blake3::Hasher::new();
    hash.update(&serde_json::to_vec(index)?);
    hash.update(&fs::read(player)?);
    let hash = hash.finalize().to_hex();
    index["buildId"] = json!(&hash[..16]);
    Ok(())
}

pub struct WebBuild<'a> {
    pub host: &'a Path,
    pub output: &'a Path,
    pub development: bool,
    pub itch: bool,
    pub harden: bool,
    pub encrypt_assets: bool,
    pub inspector: bool,
    pub version_label: bool,
    pub profile_name: Option<&'a str>,
}

impl WebBuild<'_> {
    pub fn run(
        &self,
        workspace: &Workspace,
        project: &rgine_runtime::Project,
        engine: Value,
        progress: &Progress,
    ) -> Result<Value> {
        let Self {
            host,
            output,
            development,
            itch,
            harden,
            encrypt_assets,
            inspector,
            version_label,
            profile_name,
        } = *self;
        ensure!(!entry_exists(output)?, "choose an unused build output path");
        if itch {
            ensure!(
                output.extension().and_then(|value| value.to_str()) == Some("zip"),
                "itch HTML5 export output must use the .zip extension"
            );
        }
        let host = select_host(host, project).with_context(|| {
            if inspector {
                "select the development player built by tools/build-web --inspector"
            } else {
                "select the browser player"
            }
        })?;
        let cook::Bundle {
            mut stream,
            manifest,
            mut sources,
            report,
            mut sprite_textures,
        } = cook::run_with_progress(workspace, project, rgine_runtime::CookTarget::Web, progress)?;
        let protection = if harden {
            let scripts: std::collections::BTreeSet<_> =
                project.scenes.values().map(|scene| &scene.script).collect();
            let mut before = 0;
            let mut after = 0;
            for (i, path) in scripts.iter().enumerate() {
                progress.step("compact-scripts", i as u64, scripts.len() as u64)?;
                let source = sources.get_mut(*path).context("missing cooked script")?;
                let compact = rgine_runtime::compact_script(std::str::from_utf8(source)?)
                    .with_context(|| format!("compact {path}"))?;
                before += source.len();
                after += compact.len();
                *source = compact.into_bytes().into();
            }
            let packaged = rgine_runtime::Project::read_cached(Some(project), |path| {
                sources
                    .get(path)
                    .cloned()
                    .context("missing packaged source")
            })?;
            stream = packaged.stream_plan()?;
            Some(json!({"scripts":"rhai-compact","scriptCount":scripts.len(),
                "originalScriptBytes":before,"packagedScriptBytes":after}))
        } else {
            None
        };
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let root = staging.path();
        progress.step("stage", 0, 0)?;
        for name in HOST_FILES {
            fs::copy(host.join(name), root.join(name)).with_context(|| {
                if inspector {
                    "build the inspector browser host with tools/build-web --inspector first"
                } else {
                    "build the browser host with tools/build-web first"
                }
            })?;
        }
        let glue = fs::read_to_string(root.join("rgine_render.js"))?;
        ensure!(
            glue.contains("inspector_hierarchy") == inspector,
            "inspector browser host mismatch; build it with tools/build-web --inspector, or use the ordinary host for an ordinary export"
        );
        if !development {
            verify_release_host(&host, root, &engine, project.web_features())?;
        }
        fs::write(root.join("index.html"), web_page(Some(project)))?;
        let player = include_str!("../../../web/player.js");
        if inspector {
            fs::write(root.join("player.js"), inspector_player(player)?)?;
            fs::write(
                root.join("inspector.js"),
                include_bytes!("../../../web/inspector.js"),
            )?;
        } else {
            fs::write(root.join("player.js"), player)?;
        }
        fs::write(
            root.join("stream.js"),
            include_bytes!("../../../web/stream.js"),
        )?;
        fs::write(
            root.join("decode.js"),
            include_bytes!("../../../web/decode.js"),
        )?;
        fs::write(
            root.join("loading.js"),
            include_bytes!("../../../web/loading.js"),
        )?;
        fs::write(
            root.join("controls.js"),
            include_bytes!("../../../web/controls.js"),
        )?;
        fs::write(
            root.join("ui-scale.js"),
            include_bytes!("../../../web/ui-scale.js"),
        )?;
        fs::write(
            root.join("errors.js"),
            include_bytes!("../../../web/errors.js"),
        )?;
        fs::write(
            root.join("sounds.js"),
            include_bytes!("../../../web/sounds.js"),
        )?;
        fs::write(
            root.join("saves.js"),
            include_bytes!("../../../web/saves.js"),
        )?;
        if manifest.input.is_some() {
            fs::write(
                root.join("input-settings.js"),
                include_bytes!("../../../web/input-settings.js"),
            )?;
        }
        let mut files = BTreeMap::new();
        // The loading bar compares what arrived with these.
        let mut sizes = BTreeMap::new();
        let mut media = encrypt_assets.then(Media::new).transpose()?;
        let documents: std::collections::BTreeSet<String> =
            serde_json::from_value(stream["documents"].clone())?;
        let media_paths: std::collections::BTreeSet<_> = manifest
            .assets
            .values()
            .map(|asset| asset.path.as_str())
            .collect();
        let mut size = 0;
        let total = sources.len() as u64;
        for (path, bytes) in sources {
            progress.step("stage", files.len() as u64, total)?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            sizes.insert(path.clone(), bytes.len());
            if let Some(media) = &mut media
                && media_paths.contains(path.as_str())
                && !documents.contains(&path)
            {
                let (address, added) = media.stage(root, &bytes, &hash)?;
                files.insert(path, address);
                size += added;
                continue;
            }
            let blob = root.join(&hash);
            if !blob.exists() {
                fs::write(blob, &bytes)?;
                size += bytes.len();
            }
            files.insert(path, hash);
        }
        for hash in sprite_textures.values_mut() {
            let path = root.join(hash.as_str());
            if media.is_some() || !path.exists() {
                let bytes = fs::read(
                    workspace
                        .0
                        .join(".rgine/cache")
                        .join(format!("{hash}.blob")),
                )?;
                ensure!(
                    blake3::hash(&bytes).to_hex().as_str() == hash,
                    "invalid cooked sprite texture digest"
                );
                if let Some(media) = &mut media {
                    let (address, added) = media.stage(root, &bytes, hash)?;
                    *hash = address;
                    size += added;
                } else {
                    fs::write(path, bytes)?;
                }
            }
        }
        let artifact_engine = artifact_engine(&engine);
        let mut index = json!({"revision":project.revision,"name":manifest.name,"files":files,"stream":stream,
        "sizes":sizes,"playerBytes":fs::metadata(root.join("rgine_render_bg.wasm"))?.len(),
        "assets":manifest.assets,"actions":manifest.actions,"engine":artifact_engine,"saveId":manifest.save_id,
        "localization":manifest.localization,
        "buildProfile":if development {"development"} else {"release"}});
        if let Some(settings) = &manifest.input {
            index["inputBindings"] = json!(settings.resolve(&manifest.actions)?);
        }
        if let Some(name) = profile_name {
            index["buildProfileName"] = json!(name);
        }
        if version_label {
            index["versionLabel"] = json!(concat!("RGine ", env!("RGINE_VERSION")));
        }
        if inspector {
            index["sceneInspector"] = json!(true);
            index["saveId"] = Value::Null;
        }
        if !sprite_textures.is_empty() {
            index["spriteTextures"] = json!(sprite_textures);
        }
        if let Some(protection) = &protection {
            index["protection"] = protection.clone();
        }
        if let Some(media) = &media {
            index["mediaEncryption"] = media.metadata();
            index["protection"]["sealedPayloadCount"] = json!(media.len());
        }
        crate::modules::describe(project, &mut index);
        seal_identity(&mut index, &root.join("rgine_render_bg.wasm"))?;
        fs::write(root.join("project.json"), serde_json::to_vec(&index)?)?;

        let entries = list_files(root)?;
        let uncompressed_size = package_size(&entries)?;
        let limit = project
            .manifest
            .budgets
            .get(&rgine_runtime::CookTarget::Web)
            .and_then(|budget| budget.max_uncompressed_bytes);
        if let Some(limit) = limit {
            ensure!(
                uncompressed_size <= limit,
                "web export size budget exceeded: package needs {uncompressed_size} uncompressed bytes, limit is {limit}"
            );
        }
        let artifact_count = entries.len();
        let target = if itch {
            validate_itch_files(&entries, uncompressed_size)?;
            write_itch_zip(entries, uncompressed_size, output, progress, &index)?;
            "itch-html5-zip"
        } else {
            progress.publish(&index)?;
            fs::rename(root, output)?;
            "web-static"
        };
        let mut result = json!({
            "revision":project.revision,
            "buildId":index["buildId"],
            "target":target,
            "path":output,
            "cookedBytes":size,
            "cook":report,
            "files":files.len(),
            "packageFiles":artifact_count,
            "uncompressedBytes":uncompressed_size,
            "engine":engine,
            "buildProfile":if development {"development"} else {"release"}
        });
        if let Some(limit) = limit {
            result["maxUncompressedBytes"] = json!(limit);
        }
        if let Some(protection) = index.get("protection") {
            result["protection"] = protection.clone();
        }
        if let Some(name) = profile_name {
            result["buildProfileName"] = json!(name);
        }
        if inspector {
            result["sceneInspector"] = json!(true);
        }
        Ok(result)
    }
}

/// The page of a web build, with the loading indicator of its project.
pub(crate) fn web_page(project: Option<&rgine_runtime::Project>) -> String {
    let loading = project.and_then(|project| project.manifest.loading.clone());
    let loading = loading.unwrap_or_default();
    let page = include_str!("../../../web/index.html");
    let default = r##"data-indicator="spinner" style="--color:#ffffff;--background:#101216""##;
    debug_assert!(page.contains(default), "web/index.html lost its indicator");
    page.replace(
        default,
        &format!(
            r#"data-indicator="{}" style="--color:{};--background:{}""#,
            loading.indicator.name(),
            loading.color,
            loading.background
        ),
    )
}

fn inspector_player(player: &str) -> Result<String> {
    let mut source = format!("import {{createInspector}} from './inspector.js';\n{player}");
    for (anchor, replacement) in [
        (
            "    status.hidden = true;\n\n    const held",
            "    status.hidden = true;\n    const inspector = createInspector(game, () => !!pending || reloading, clearInput);\n\n    const held",
        ),
        (
            "            const width = innerWidth;",
            "            const width = inspector.width();",
        ),
        (
            "            game.draw(canvas.width, canvas.height);",
            "            game.draw(canvas.width, canvas.height);\n            inspector.refresh(scene, now);",
        ),
    ] {
        let start = source
            .find(anchor)
            .context("missing inspector player insertion point")?;
        ensure!(
            !source[start + anchor.len()..].contains(anchor),
            "ambiguous inspector player insertion point"
        );
        source.replace_range(start..start + anchor.len(), replacement);
    }
    Ok(source)
}

pub(crate) fn entry_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn list_files(root: &Path) -> Result<Vec<(String, PathBuf, u64)>> {
    fn visit(root: &Path, directory: &Path, files: &mut Vec<(String, PathBuf, u64)>) -> Result<()> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            ensure!(
                !file_type.is_symlink(),
                "web export cannot contain symlinks"
            );
            if file_type.is_dir() {
                visit(root, &path, files)?;
            } else if file_type.is_file() {
                let relative = path.strip_prefix(root)?;
                let name = relative
                    .components()
                    .map(|component| {
                        component
                            .as_os_str()
                            .to_str()
                            .context("export path must be UTF-8")
                    })
                    .collect::<Result<Vec<_>>>()?
                    .join("/");
                files.push((name, path.clone(), entry.metadata()?.len()));
            } else {
                bail!("unsupported entry in web export: {}", path.display());
            }
        }
        Ok(())
    }

    let mut files = Vec::new();
    visit(root, root, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

pub(crate) fn package_size(files: &[(String, PathBuf, u64)]) -> Result<u64> {
    files.iter().try_fold(0u64, |total, (_, _, size)| {
        total
            .checked_add(*size)
            .context("web export package size overflow")
    })
}

fn validate_itch_files(files: &[(String, PathBuf, u64)], total: u64) -> Result<()> {
    ensure!(
        files.iter().any(|(name, _, _)| name == "index.html"),
        "itch HTML5 package must contain index.html at the archive root"
    );
    ensure!(
        files.len() <= ITCH_MAX_FILES,
        "itch HTML5 package has {} files; the limit is {ITCH_MAX_FILES}",
        files.len()
    );
    for (name, _, _) in files {
        ensure!(
            name.chars().count() <= ITCH_MAX_PATH_CHARS,
            "itch HTML5 path exceeds {ITCH_MAX_PATH_CHARS} characters: {name}"
        );
        ensure!(
            !name.starts_with('/')
                && !name
                    .split('/')
                    .any(|part| part.is_empty() || part == "." || part == ".."),
            "itch HTML5 archive path must be relative and normalized: {name}"
        );
    }
    ensure!(
        total <= ITCH_MAX_UNCOMPRESSED_BYTES,
        "itch HTML5 package expands to {total} bytes; the limit is {ITCH_MAX_UNCOMPRESSED_BYTES}"
    );
    Ok(())
}

fn write_itch_zip(
    files: Vec<(String, PathBuf, u64)>,
    expanded_size: u64,
    output: &Path,
    progress: &Progress,
    manifest: &Value,
) -> Result<()> {
    let mut archive = NamedTempFile::new_in(
        output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let mut entries = Vec::with_capacity(files.len());
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0;
    for (name, path, size) in files {
        ensure!(size <= u32::MAX as u64, "ZIP entry is too large: {name}");
        let name_bytes = name.as_bytes();
        ensure!(
            name_bytes.len() <= u16::MAX as usize,
            "ZIP path is too long: {name}"
        );
        let local_offset = archive.as_file_mut().stream_position()?;
        ensure!(
            local_offset <= u32::MAX as u64,
            "ZIP output requires ZIP64 support"
        );
        let size = size as u32;
        write_u32(archive.as_file_mut(), 0x0403_4b50)?;
        write_u16(archive.as_file_mut(), 20)?;
        write_u16(archive.as_file_mut(), 0x0800)?;
        write_u16(archive.as_file_mut(), 8)?; // Raw DEFLATE
        write_u16(archive.as_file_mut(), 0)?;
        write_u16(archive.as_file_mut(), 33)?;
        // Fill both fields after streaming the payload.
        let fields = archive.stream_position()?;
        write_u32(archive.as_file_mut(), 0)?;
        write_u32(archive.as_file_mut(), 0)?;
        write_u32(archive.as_file_mut(), size)?;
        write_u16(archive.as_file_mut(), name_bytes.len() as u16)?;
        write_u16(archive.as_file_mut(), 0)?;
        archive.write_all(name_bytes)?;
        let start = archive.stream_position()?;
        let mut source = flate2::CrcReader::new(File::open(path)?);
        let mut encoder = flate2::write::DeflateEncoder::new(
            archive.as_file_mut(),
            flate2::Compression::default(),
        );
        let mut read = 0;
        loop {
            progress.step("compress", done, expanded_size)?;
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            encoder.write_all(&buffer[..n])?;
            done += n as u64;
            read += n as u64;
        }
        encoder.finish()?;
        ensure!(
            read == u64::from(size),
            "file changed during export: {name}"
        );
        let end = archive.stream_position()?;
        let compressed = u32::try_from(end - start)?;
        let crc32 = source.crc().sum();
        archive.seek(SeekFrom::Start(fields))?;
        write_u32(archive.as_file_mut(), crc32)?;
        write_u32(archive.as_file_mut(), compressed)?;
        archive.seek(SeekFrom::Start(end))?;
        entries.push(ArchiveEntry {
            name,
            size,
            compressed,
            crc32,
            local_offset: local_offset as u32,
        });
    }

    let central_start = archive.as_file_mut().stream_position()?;
    for entry in &entries {
        let name = entry.name.as_bytes();
        write_u32(archive.as_file_mut(), 0x0201_4b50)?;
        write_u16(archive.as_file_mut(), 0x0314)?;
        write_u16(archive.as_file_mut(), 20)?;
        write_u16(archive.as_file_mut(), 0x0800)?;
        write_u16(archive.as_file_mut(), 8)?; // Raw DEFLATE
        write_u16(archive.as_file_mut(), 0)?;
        write_u16(archive.as_file_mut(), 33)?;
        write_u32(archive.as_file_mut(), entry.crc32)?;
        write_u32(archive.as_file_mut(), entry.compressed)?;
        write_u32(archive.as_file_mut(), entry.size)?;
        write_u16(archive.as_file_mut(), name.len() as u16)?;
        write_u16(archive.as_file_mut(), 0)?;
        write_u16(archive.as_file_mut(), 0)?;
        write_u16(archive.as_file_mut(), 0)?;
        write_u16(archive.as_file_mut(), 0)?;
        write_u32(archive.as_file_mut(), 0x81a4_0000)?;
        write_u32(archive.as_file_mut(), entry.local_offset)?;
        archive.write_all(name)?;
    }
    let central_end = archive.as_file_mut().stream_position()?;
    let central_size = central_end - central_start;
    ensure!(
        central_start <= u32::MAX as u64 && central_size <= u32::MAX as u64,
        "ZIP output requires ZIP64 support"
    );
    write_u32(archive.as_file_mut(), 0x0605_4b50)?;
    write_u16(archive.as_file_mut(), 0)?;
    write_u16(archive.as_file_mut(), 0)?;
    write_u16(archive.as_file_mut(), entries.len() as u16)?;
    write_u16(archive.as_file_mut(), entries.len() as u16)?;
    write_u32(archive.as_file_mut(), central_size as u32)?;
    write_u32(archive.as_file_mut(), central_start as u32)?;
    write_u16(archive.as_file_mut(), 0)?;
    archive.as_file_mut().sync_all()?;
    progress.publish(manifest)?;
    archive
        .persist_noclobber(output)
        .map_err(|error| error.error)
        .context("write itch HTML5 ZIP")?;
    Ok(())
}

fn write_u16(writer: &mut impl Write, value: u16) -> Result<()> {
    writer.write_all(&value.to_le_bytes())?;
    Ok(())
}

fn write_u32(writer: &mut impl Write, value: u32) -> Result<()> {
    writer.write_all(&value.to_le_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_test_archive(root: &Path, output: &Path) {
        let entries = list_files(root).unwrap();
        let size = package_size(&entries).unwrap();
        validate_itch_files(&entries, size).unwrap();
        write_itch_zip(entries, size, output, &Progress::default(), &Value::Null).unwrap();
    }

    #[test]
    fn release_receipt_must_match_the_selected_player() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path();
        let engine = json!({"lockedCommit": "fixture", "sourceRoot": root});
        for name in HOST_FILES {
            fs::write(root.join(name), name)?;
        }
        let hashes = std::process::Command::new("git")
            .current_dir(root)
            .args(["hash-object", "--no-filters", "--"])
            .args(HOST_FILES)
            .output()?;
        assert!(hashes.status.success());
        let hashes = String::from_utf8(hashes.stdout)?;
        for features in ["", "physics-2d", "physics-3d", "physics-2d,physics-3d"] {
            fs::write(
                root.join("rgine-host.lock"),
                format!("fixture\n{features}\n{hashes}"),
            )?;
            verify_release_host(root, root, &engine, features)?;
            let mismatch = if features.is_empty() {
                "physics-2d"
            } else {
                ""
            };
            let err = verify_release_host(root, root, &engine, mismatch).unwrap_err();
            assert!(err.to_string().contains("wrong modules"));
        }
        Ok(())
    }

    #[test]
    fn compressed_zip_entry_has_matching_header_and_payload() {
        use std::io::Read;
        let temp = tempdir().unwrap();
        let root = temp.path().join("web");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("index.html"), b"123456789").unwrap();
        let output = temp.path().join("game.zip");
        write_test_archive(&root, &output);
        let bytes = fs::read(output).unwrap();
        assert_eq!(&bytes[8..10], &8u16.to_le_bytes());
        assert_eq!(&bytes[14..18], &0xcbf4_3926u32.to_le_bytes());
        let size = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        let start = 30 + "index.html".len();
        let mut decoded = Vec::new();
        flate2::read::DeflateDecoder::new(&bytes[start..start + size])
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, b"123456789");
    }

    #[test]
    fn itch_preflight_enforces_root_entry_and_archive_limits() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        fs::write(root.join("index.html"), b"entry").unwrap();
        let mut files = list_files(root).unwrap();
        let size = package_size(&files).unwrap();
        assert_eq!(size, 5);
        validate_itch_files(&files, size).unwrap();
        files[0].0 = format!("{}.html", "x".repeat(236));
        assert!(validate_itch_files(&files, size).is_err());
    }

    #[test]
    fn itch_zip_contains_the_html_entry_at_archive_root() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("web");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("index.html"), b"<!doctype html>").unwrap();
        let output = temp.path().join("game.zip");
        write_test_archive(&root, &output);
        let bytes = fs::read(output).unwrap();
        assert!(
            bytes
                .windows(b"index.html".len())
                .any(|part| part == b"index.html")
        );
        assert!(
            bytes
                .windows(4)
                .any(|part| part == [0x50, 0x4b, 0x05, 0x06])
        );
    }
}
