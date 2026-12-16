use crate::{cook, jobs::Progress, workspace::Workspace};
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

// Check the bytes already in staging. The receipt stays in the engine's
// generated workspace and is never packaged with the game.
fn verify_release_host(host: &Path, staged: &Path, engine: &Value) -> Result<()> {
    let commit = engine["lockedCommit"]
        .as_str()
        .context("missing release pin")?;
    let checkout = engine["sourceRoot"]
        .as_str()
        .context("missing engine checkout")?;
    let receipt = fs::read_to_string(host.join("rgine-host.lock"))
        .context("missing browser host receipt, run tools/build-web from the pinned checkout")?;
    let mut lines = receipt.lines();
    ensure!(
        lines.next() == Some(commit),
        "browser host was not built from the clean pinned commit, run tools/build-web"
    );
    let staged = staged.canonicalize()?;
    let hashes = std::process::Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(["hash-object", "--no-filters", "--"])
        .args(HOST_FILES.map(|name| staged.join(name)))
        .output()
        .context("hash staged browser host")?;
    let output = std::str::from_utf8(&hashes.stdout)?;
    ensure!(
        hashes.status.success()
            && output.lines().count() == HOST_FILES.len()
            && lines.eq(output.lines()),
        "browser host files differ from their build receipt, run tools/build-web"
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

fn artifact_engine(engine: &Value) -> Value {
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

pub struct WebBuild<'a> {
    pub host: &'a Path,
    pub output: &'a Path,
    pub development: bool,
    pub itch: bool,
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
        } = *self;
        ensure!(!entry_exists(output)?, "choose an unused build output path");
        if itch {
            ensure!(
                output.extension().and_then(|value| value.to_str()) == Some("zip"),
                "itch HTML5 export output must use the .zip extension"
            );
        }
        let cook::Bundle {
            stream,
            manifest,
            sources,
            report,
        } = cook::run_with_progress(workspace, project, rgine_runtime::CookTarget::Web, progress)?;
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let root = staging.path();
        progress.step("stage", 0, 0)?;
        for name in HOST_FILES {
            fs::copy(host.join(name), root.join(name))
                .context("build the browser host with tools/build-web first")?;
        }
        if !development {
            verify_release_host(host, root, &engine)?;
        }
        fs::write(
            root.join("index.html"),
            include_bytes!("../../../web/index.html"),
        )?;
        fs::write(
            root.join("player.js"),
            include_bytes!("../../../web/player.js"),
        )?;
        fs::write(
            root.join("stream.js"),
            include_bytes!("../../../web/stream.js"),
        )?;
        fs::write(
            root.join("decode.js"),
            include_bytes!("../../../web/decode.js"),
        )?;
        fs::write(
            root.join("controls.js"),
            include_bytes!("../../../web/controls.js"),
        )?;
        fs::write(
            root.join("saves.js"),
            include_bytes!("../../../web/saves.js"),
        )?;
        let mut files = BTreeMap::new();
        let mut size = 0;
        let total = sources.len() as u64;
        for (path, bytes) in sources {
            progress.step("stage", files.len() as u64, total)?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            let blob = root.join(&hash);
            if !blob.exists() {
                fs::write(blob, &bytes)?;
                size += bytes.len();
            }
            files.insert(path, hash);
        }
        let artifact_engine = artifact_engine(&engine);
        let index = json!({"revision":project.revision,"name":manifest.name,"files":files,"stream":stream,
        "assets":manifest.assets,"actions":manifest.actions,"engine":artifact_engine,"saveId":manifest.save_id,
        "localization":manifest.localization,
        "buildProfile":if development {"development"} else {"release"}});
        fs::write(root.join("project.json"), serde_json::to_vec(&index)?)?;

        let (target, artifact_count, uncompressed_size) = if itch {
            let (count, size) = write_itch_zip(root, output, progress, &index)?;
            ("itch-html5-zip", count, size)
        } else {
            let entries = list_files(root)?;
            let count = entries.len();
            let size = entries.iter().map(|(_, _, bytes)| *bytes).sum();
            progress.publish(&index)?;
            fs::rename(root, output)?;
            ("web-static", count, size)
        };
        Ok(json!({
            "revision":project.revision,
            "target":target,
            "path":output,
            "cookedBytes":size,
            "cook":report,
            "files":files.len(),
            "packageFiles":artifact_count,
            "uncompressedBytes":uncompressed_size,
            "engine":engine,
            "buildProfile":if development {"development"} else {"release"}
        }))
    }
}

fn entry_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn list_files(root: &Path) -> Result<Vec<(String, PathBuf, u64)>> {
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

fn validate_itch_files(files: &[(String, PathBuf, u64)]) -> Result<u64> {
    ensure!(
        files.iter().any(|(name, _, _)| name == "index.html"),
        "itch HTML5 package must contain index.html at the archive root"
    );
    ensure!(
        files.len() <= ITCH_MAX_FILES,
        "itch HTML5 package has {} files; the limit is {ITCH_MAX_FILES}",
        files.len()
    );
    let mut total = 0u64;
    for (name, _, size) in files {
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
        total = total
            .checked_add(*size)
            .context("itch HTML5 package size overflow")?;
    }
    ensure!(
        total <= ITCH_MAX_UNCOMPRESSED_BYTES,
        "itch HTML5 package expands to {total} bytes; the limit is {ITCH_MAX_UNCOMPRESSED_BYTES}"
    );
    Ok(total)
}

fn write_itch_zip(
    root: &Path,
    output: &Path,
    progress: &Progress,
    manifest: &Value,
) -> Result<(usize, u64)> {
    let files = list_files(root)?;
    let expanded_size = validate_itch_files(&files)?;
    let count = files.len();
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
    Ok((count, expanded_size))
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

    #[test]
    fn compressed_zip_entry_has_matching_header_and_payload() {
        use std::io::Read;
        let temp = tempdir().unwrap();
        let root = temp.path().join("web");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("index.html"), b"123456789").unwrap();
        let output = temp.path().join("game.zip");
        write_itch_zip(&root, &output, &Progress::default(), &Value::Null).unwrap();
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
        assert_eq!(validate_itch_files(&files).unwrap(), 5);
        files[0].0 = format!("{}.html", "x".repeat(236));
        assert!(validate_itch_files(&files).is_err());
    }

    #[test]
    fn itch_zip_contains_the_html_entry_at_archive_root() {
        let temp = tempdir().unwrap();
        let root = temp.path().join("web");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("index.html"), b"<!doctype html>").unwrap();
        let output = temp.path().join("game.zip");
        write_itch_zip(&root, &output, &Progress::default(), &Value::Null).unwrap();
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
