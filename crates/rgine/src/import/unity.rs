use super::{Finding, Mapping, Node};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const PARSER: &str = include_str!("../../../../tools/unity_prefab.py");

#[derive(Deserialize)]
struct Parsed {
    nodes: Vec<Node>,
    findings: Vec<Finding>,
    guid: Option<String>,
}

pub fn read(source: &str, metadata: Option<&str>) -> Result<(Mapping, Option<String>)> {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.toolchain/python");
    let python = std::env::var_os("RGINE_IMPORT_PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into());
    let mut child = Command::new(python)
        .args(["-I", "-B", "-c", PARSER])
        .arg(packages)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Unity text import requires Python 3 and PyYAML")?;
    let request = serde_json::to_vec(&json!({"source":source,"metadata":metadata}))?;
    let write = child
        .stdin
        .take()
        .context("missing Unity parser input")?
        .write_all(&request);
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "Unity text import failed (requires Python 3 and PyYAML): {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    write?;
    let parsed: Parsed = serde_json::from_slice(&output.stdout)?;
    Ok((
        Mapping {
            nodes: parsed.nodes,
            findings: parsed.findings,
        },
        parsed.guid,
    ))
}
