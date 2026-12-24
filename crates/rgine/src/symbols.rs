//! Keep what a release package leaves out, and use it to explain an error.
//! Each archive is a folder named by its build ID. It never enters a package.
use crate::workspace::Workspace;
use addr2line::Loader;
use anyhow::{Context, Result, anyhow, bail, ensure};
use object::{Object, ObjectSymbol};
use rgine_runtime::{Project, ScriptPlace, compact_script, script_line_map};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const FORMAT: u32 = 1;
const INDEX: &str = "archive.json";
const ANCHOR: &str = "rgine_symbol_anchor";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Archive {
    format: u32,
    build_id: String,
    revision: String,
    target: String,
    engine: Value,
    /// Each script with its line map when the package holds a compact copy.
    scripts: BTreeMap<String, Option<Vec<ScriptPlace>>>,
    player: Option<String>,
    /// The game's own Rust sources, for games with native modules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modules: Option<Value>,
}

fn build_id(id: &str) -> Result<&str> {
    ensure!(
        id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid build ID"
    );
    Ok(id)
}

/// Write the archive for a finished export and return its folder.
pub(crate) fn write(
    project: &Project,
    folder: &Path,
    report: &Value,
    compacted: bool,
    player: Option<&Path>,
) -> Result<PathBuf> {
    let text = |key: &str| report[key].as_str().context("incomplete export report");
    let id = build_id(text("buildId")?)?;
    fs::create_dir_all(folder)?;
    let staging = tempfile::tempdir_in(folder)?;
    let mut scripts = BTreeMap::new();
    for path in project.scenes.values().map(|scene| &scene.script) {
        let source = std::str::from_utf8(&project.sources[path])?;
        let copy = staging.path().join("scripts").join(path);
        fs::create_dir_all(copy.parent().context("invalid script path")?)?;
        fs::write(copy, source)?;
        let map = compacted
            .then(|| script_line_map(source, &compact_script(source)?))
            .transpose()
            .with_context(|| format!("map {path}"))?;
        scripts.insert(path.clone(), map);
    }
    let player = player
        .map(|file| -> Result<String> {
            let name = file.file_name().and_then(|name| name.to_str());
            let name = name.context("invalid symbol file name")?;
            fs::copy(file, staging.path().join(name)).context("copy player symbols")?;
            Ok(name.to_owned())
        })
        .transpose()?;
    let archive = Archive {
        format: FORMAT,
        build_id: id.into(),
        revision: text("revision")?.into(),
        target: text("target")?.into(),
        engine: crate::export::artifact_engine(&report["engine"]),
        scripts,
        player,
        modules: report.get("nativeModules").cloned(),
    };
    fs::write(
        staging.path().join(INDEX),
        serde_json::to_vec_pretty(&archive)?,
    )?;
    let output = folder.join(id);
    if output.join(INDEX).is_file() {
        // Exporting the same build again describes the same package.
        fs::remove_dir_all(&output)?;
    }
    fs::rename(staging.keep(), &output)
        .with_context(|| format!("publish symbols to {}", output.display()))?;
    Ok(output)
}

/// Explain copied error text with the archive that has the same build ID.
pub fn explain(workspace: &Workspace, folder: Option<&Path>, text: &str) -> Result<Value> {
    ensure!(text.len() <= 1024 * 1024, "error text exceeds 1 MiB");
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.trim_start().strip_prefix(name))
            .map(str::trim)
    };
    let id = field("Build: ")
        .and_then(|line| line.split_whitespace().next())
        .context("the text has no build ID. Copy it from the error window or the log")?;
    let id = build_id(id).context("the text comes from a build without an ID")?;
    let default = workspace.0.join("symbols");
    let folder = folder.unwrap_or(&default);
    let root = if folder.join(INDEX).is_file() {
        folder.to_owned()
    } else {
        folder.join(id)
    };
    let index = fs::read(root.join(INDEX))
        .with_context(|| format!("no archive for build {id} in {}", folder.display()))?;
    let archive: Archive = serde_json::from_slice(&index)?;
    ensure!(archive.format == FORMAT, "unsupported archive format");
    ensure!(
        archive.build_id == id,
        "the archive belongs to build {}, but the text comes from build {id}",
        archive.build_id
    );
    let first = text
        .lines()
        .find(|line| line.trim_start().starts_with("RG-"))
        .context("the text has no error code")?;
    let (code, message) = first
        .trim()
        .split_once(": ")
        .context("invalid error line")?;
    let mut result = json!({"buildId":id, "target":archive.target, "revision":archive.revision,
        "engine":archive.engine, "code":code, "message":message});
    if let Some(script) = script_error(&root, &archive, message)? {
        result["script"] = script;
    }
    let stack = addresses(text);
    if !stack.is_empty() {
        match archive
            .player
            .as_ref()
            .map(|name| Symbols::open(&root.join(name)))
        {
            Some(Ok(symbols)) => {
                let frames: Vec<_> = stack.iter().map(|frame| symbols.resolve(frame)).collect();
                result["stack"] = json!(frames);
            }
            Some(Err(error)) => result["stackError"] = json!(format!("{error:#}")),
            None => result["stackError"] = json!("the archive has no player symbols"),
        }
    }
    Ok(result)
}

/// `LINE:COLUMN` at the start of `text`.
fn position(text: &str) -> Option<(usize, usize)> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let line = digits(text);
    let rest = text[line..].strip_prefix(':')?;
    Some((
        text[..line].parse().ok()?,
        rest[..digits(rest)].parse().ok()?,
    ))
}

fn script_error(root: &Path, archive: &Archive, message: &str) -> Result<Option<Value>> {
    // Prefer the longest path, because one script path can end with another.
    let found = archive.scripts.iter().filter_map(|(path, map)| {
        let at = message.find(&format!("{path}:"))?;
        let place = position(&message[at + path.len() + 1..])?;
        Some((path, map, place))
    });
    let Some((path, map, place)) = found.max_by_key(|(path, ..)| path.len()) else {
        return Ok(None);
    };
    let source = fs::read_to_string(root.join("scripts").join(path))?;
    let locate = |place| describe(&source, map.as_deref(), place);
    let mut result = locate(place)?;
    result["path"] = json!(path);
    let mut calls = Vec::new();
    for part in message.split(", in ").skip(1) {
        let Some((name, place)) = part.split_once(" called at ") else {
            continue;
        };
        if let Some(place) = position(place) {
            let mut call = locate(place)?;
            call["calls"] = json!(name);
            calls.push(call);
        }
    }
    if !calls.is_empty() {
        result["callers"] = json!(calls);
    }
    Ok(Some(result))
}

fn describe(source: &str, map: Option<&[ScriptPlace]>, place: (usize, usize)) -> Result<Value> {
    let (line, column) = match map {
        None => place,
        // An error can point inside a token, so use the token that holds it.
        Some(map) => map
            .iter()
            .filter(|[line, column, ..]| (*line, *column) <= place)
            .max_by_key(|[line, column, ..]| (*line, *column))
            .map(|[.., line, column]| (*line, *column))
            .context("the error position is outside the script")?,
    };
    let text = source
        .lines()
        .nth(line - 1)
        .context("the error line is outside the script")?;
    // Script functions cannot nest, so the last definition above holds the line.
    let function = source.lines().take(line).filter_map(|line| {
        let line = line.trim_start();
        let line = line.strip_prefix("private ").unwrap_or(line);
        line.strip_prefix("fn ")?.split('(').next()
    });
    Ok(
        json!({"line":line, "column":column, "function":function.last().map(str::trim),
        "source":text.trim()}),
    )
}

#[derive(Debug, PartialEq)]
enum Frame {
    /// Distance from the anchor function in a native player.
    Native(i64),
    /// Byte offset in the WebAssembly module.
    Web(u64),
}

fn addresses(text: &str) -> Vec<Frame> {
    let hex = |text: &str| {
        let end = text
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(text.len());
        u64::from_str_radix(&text[..end], 16).ok()
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if let Some(distance) = line.strip_prefix("engine+0x") {
                return Some(Frame::Native(hex(distance)?.try_into().ok()?));
            }
            if let Some(distance) = line.strip_prefix("engine-0x") {
                return Some(Frame::Native(-i64::try_from(hex(distance)?).ok()?));
            }
            let (_, offset) = line.split_once("wasm-function[")?.1.split_once("]:0x")?;
            Some(Frame::Web(hex(offset)?))
        })
        .take(256)
        .collect()
}

struct Symbols {
    loader: Loader,
    /// Address of the anchor, or of the code section in a WebAssembly module.
    base: u64,
}

impl Symbols {
    fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.extension().is_none_or(|extension| extension != "pdb"),
            "open the .pdb file in the archive with a Windows debugger to read this stack"
        );
        let bytes = fs::read(path)?;
        let base = if bytes.starts_with(b"\0asm") {
            code_start(&bytes)?
        } else {
            let file = object::File::parse(&*bytes)?;
            file.symbols()
                .find(|symbol| {
                    symbol
                        .name()
                        .is_ok_and(|name| name.trim_start_matches('_') == ANCHOR)
                })
                .context("the player symbols lack the address anchor")?
                .address()
        };
        let loader = Loader::new(path).map_err(|error| anyhow!("read player symbols: {error}"))?;
        Ok(Self { loader, base })
    }

    fn resolve(&self, frame: &Frame) -> Value {
        // A return address follows its call, which can end the line or function.
        let address = match frame {
            Frame::Native(distance) => self.base.wrapping_add_signed(*distance - 1),
            Frame::Web(offset) => offset.saturating_sub(self.base),
        };
        let mut calls = Vec::new();
        if let Ok(mut frames) = self.loader.find_frames(address) {
            while let Ok(Some(frame)) = frames.next() {
                let name = frame.function.as_ref();
                let name = name.and_then(|name| name.demangle().ok().map(|name| name.into_owned()));
                let at = frame.location;
                calls.push(json!({"function":name,
                    "file":at.as_ref().and_then(|at| at.file),
                    "line":at.as_ref().and_then(|at| at.line)}));
            }
        }
        // Line tables name functions without their module. The symbol table has
        // the full name of the outer function, which holds the inlined ones.
        if let Some(name) = self.loader.find_symbol(address) {
            let name = without_hashes(&addr2line::demangle_auto(name.into(), None));
            match calls.last_mut() {
                Some(call) => call["function"] = json!(name),
                None => calls.push(json!({"function":name})),
            }
        }
        json!(calls)
    }
}

/// Drop crate hashes such as `std[5ccbcb928378ab90]`, which WebAssembly names keep.
fn without_hashes(name: &str) -> String {
    let mut parts = name.split('[');
    let mut clean = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match part.split_once(']') {
            Some((hash, rest)) if u64::from_str_radix(hash, 16).is_ok() && hash.len() > 8 => {
                clean.push_str(rest);
            }
            _ => {
                clean.push('[');
                clean.push_str(part);
            }
        }
    }
    clean
}

/// Browsers count from the start of the module, debug data from its code.
fn code_start(bytes: &[u8]) -> Result<u64> {
    let mut at = 8;
    while at < bytes.len() {
        let kind = bytes[at];
        at += 1;
        let mut size = 0usize;
        for shift in (0..35).step_by(7) {
            let byte = *bytes.get(at).context("truncated WebAssembly module")?;
            at += 1;
            size |= usize::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                break;
            }
        }
        if kind == 10 {
            return Ok(at as u64);
        }
        at = at.saturating_add(size);
    }
    bail!("the WebAssembly module has no code")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_positions_return_to_the_authored_line() -> Result<()> {
        let source = "// Rules\nfn helper(n) {\n    // Long comment.\n    throw `bad ${n + 1}`;\n}\n\nfn update(s, e) {\n    helper( 7 );\n    #{state: s}\n}\n";
        let compact = compact_script(source)?;
        let map = script_line_map(source, &compact)?;
        let find = |text: &str| -> Result<Value> {
            let column = compact.find(text).context("missing text")? + 1;
            describe(source, Some(&map), (1, column))
        };
        let thrown = find("throw")?;
        assert_eq!(thrown["line"], 4);
        assert_eq!(thrown["function"], "helper");
        assert_eq!(thrown["source"], "throw `bad ${n + 1}`;");
        let called = find("helper(7")?;
        assert_eq!([&called["line"], &called["column"]], [&json!(8), &json!(5)]);
        assert_eq!(called["function"], "update");
        Ok(())
    }

    #[test]
    fn names_lose_only_crate_hashes() {
        assert_eq!(
            without_hashes("std[5ccbcb928378ab90]::f::<[u8; 4]>"),
            "std::f::<[u8; 4]>"
        );
    }

    #[test]
    fn stack_lines_become_addresses() {
        let text = "Stack:\n  engine+0x1f\n  engine-0x20\n    at x (http://a/b.wasm:wasm-function[12]:0xabc)\nother";
        assert_eq!(
            addresses(text),
            [Frame::Native(31), Frame::Native(-32), Frame::Web(2748)]
        );
    }
}
