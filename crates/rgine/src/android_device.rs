//! Read-only diagnostics for an Android app running on an authorized ADB target.
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(8);
const CAPTURE_LIMIT: u64 = 64 * 1024;

#[derive(Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    /// Android package ID of an app already running. Omit to list devices.
    #[arg(long)]
    package: Option<String>,
    /// ADB serial. Required when more than one device is authorized.
    #[arg(long, requires = "package")]
    serial: Option<String>,
    /// Number of recent process log lines to request.
    #[arg(long, requires = "package")]
    log_lines: Option<u16>,
}

struct Adb(OsString);

struct Output {
    text: String,
    truncated: bool,
}

impl Adb {
    fn run(&self, args: &[&str]) -> Result<Output> {
        let stdout = tempfile::tempfile()?;
        let stderr = tempfile::tempfile()?;
        let mut child = Command::new(&self.0)
            .args(args)
            .stdin(Stdio::null())
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?)
            .spawn()
            .context("start Android Platform Tools adb")?;
        let deadline = Instant::now() + TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                child.wait()?;
                bail!("adb {} timed out", args.join(" "));
            }
            thread::sleep(Duration::from_millis(10));
        };
        if !status.success() {
            let error = read_output(stderr)?;
            bail!(
                "adb {} failed ({status}): {}",
                args.join(" "),
                error.text.trim()
            );
        }
        read_output(stdout)
    }
}

fn read_output(mut file: std::fs::File) -> Result<Output> {
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(0))?;
    let mut data = Vec::new();
    file.take(CAPTURE_LIMIT + 1).read_to_end(&mut data)?;
    let truncated = data.len() as u64 > CAPTURE_LIMIT;
    data.truncate(CAPTURE_LIMIT as usize);
    Ok(Output {
        text: String::from_utf8_lossy(&data).into_owned(),
        truncated,
    })
}

fn package_ok(package: &str) -> bool {
    package.len() <= 255
        && package.contains('.')
        && package.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|c| c.is_ascii_alphabetic())
                && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

pub fn run(request: Request) -> Result<Value> {
    let adb = Adb(std::env::var_os("RGINE_ADB").unwrap_or_else(|| "adb".into()));
    inspect(request, |args| adb.run(args))
}

fn inspect(request: Request, mut call: impl FnMut(&[&str]) -> Result<Output>) -> Result<Value> {
    let Request {
        package,
        serial,
        log_lines,
    } = request;
    ensure!(
        package.is_some() || (serial.is_none() && log_lines.is_none()),
        "serial and logLines require a package"
    );
    ensure!(
        package.as_deref().is_none_or(package_ok),
        "invalid Android package ID"
    );
    let log_lines = log_lines.unwrap_or(80);
    ensure!(
        (1..=500).contains(&log_lines),
        "logLines must be in [1,500]"
    );
    let list = call(&["devices"])?;
    ensure!(!list.truncated, "ADB device list exceeds limit");
    let devices: Vec<_> = list
        .text
        .lines()
        .filter_map(|line| {
            let (serial, state) = line.split_once('\t')?;
            Some((serial.trim(), state.split_whitespace().next()?))
        })
        .collect();
    let Some(package) = package else {
        return Ok(json!({"devices":devices.iter().map(|(serial,state)|
            json!({"serial":serial,"state":state})).collect::<Vec<_>>() }));
    };
    let serial = if let Some(serial) = serial.as_deref() {
        ensure!(
            devices.contains(&(serial, "device")),
            "requested ADB device is absent or not authorized"
        );
        serial
    } else {
        let mut ready = devices.iter().filter(|(_, state)| *state == "device");
        let (serial, _) = ready.next().context("no authorized ADB device")?;
        ensure!(
            ready.next().is_none(),
            "multiple authorized ADB devices, specify serial"
        );
        serial
    };

    let mut selected = |args: &[&str]| {
        let mut command = vec!["-s", serial];
        command.extend_from_slice(args);
        call(&command)
    };
    let pid = |select: &mut dyn FnMut(&[&str]) -> Result<Output>| -> Result<u32> {
        let result = select(&["shell", "pidof", "-s", &package])
            .with_context(|| format!("find running process for {package}"))?;
        let pid = result
            .text
            .trim()
            .parse::<u32>()
            .context("invalid or missing app PID")?;
        ensure!(pid != 0 && !result.truncated, "invalid app PID");
        Ok(pid)
    };
    let process = pid(&mut selected)?;
    let process_arg = process.to_string();
    let lines_arg = log_lines.to_string();
    let started = Instant::now();
    let probes = [
        (
            "logs",
            &[
                "logcat",
                "-d",
                "-t",
                &lines_arg,
                "--pid",
                &process_arg,
                "-v",
                "threadtime",
            ][..],
        ),
        (
            "cpu",
            &[
                "shell",
                "top",
                "-b",
                "-n",
                "2",
                "-d",
                "1",
                "-p",
                &process_arg,
            ][..],
        ),
        (
            "memory",
            &["shell", "dumpsys", "-t", "5", "meminfo", &process_arg][..],
        ),
        (
            "platformUiFrames",
            &[
                "shell",
                "dumpsys",
                "-t",
                "5",
                "gfxinfo",
                &package,
                "framestats",
            ][..],
        ),
    ];
    let mut result = json!({"serial":serial,"package":package,"pid":process});
    for (label, args) in probes {
        result[label] = match selected(args) {
            Ok(data) => json!({"text":data.text,"truncated":data.truncated}),
            Err(error) => json!({"error":error.to_string()}),
        };
    }
    ensure!(
        pid(&mut selected)? == process,
        "app process changed during the sample"
    );
    result["sampleMs"] = json!(started.elapsed().as_millis());
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(serial: Option<&str>) -> Request {
        Request {
            package: Some("org.fixture.game".into()),
            serial: serial.map(str::to_owned),
            log_lines: Some(12),
        }
    }

    fn output(text: &str) -> Output {
        Output {
            text: text.into(),
            truncated: false,
        }
    }

    #[test]
    fn emulator_diagnostics_use_only_the_selected_app_and_device() -> Result<()> {
        let mut pid_queries = 0;
        let mut probes = Vec::new();
        let report = inspect(request(Some("emulator-5554")), |args| {
            if args == ["devices"] {
                return Ok(output(
                    "List of devices attached\nemulator-5554\tdevice\nother\tdevice\n",
                ));
            }
            assert_eq!(&args[..2], &["-s", "emulator-5554"]);
            match &args[2..] {
                ["shell", "pidof", "-s", "org.fixture.game"] => {
                    pid_queries += 1;
                    Ok(output("42\n"))
                }
                [
                    "logcat",
                    "-d",
                    "-t",
                    "12",
                    "--pid",
                    "42",
                    "-v",
                    "threadtime",
                ] => {
                    probes.push("log");
                    Ok(output("fixture log"))
                }
                ["shell", "top", "-b", "-n", "2", "-d", "1", "-p", "42"] => {
                    probes.push("cpu");
                    Ok(output("fixture CPU"))
                }
                ["shell", "dumpsys", "-t", "5", "meminfo", "42"] => {
                    probes.push("mem");
                    Ok(output("fixture memory"))
                }
                [
                    "shell",
                    "dumpsys",
                    "-t",
                    "5",
                    "gfxinfo",
                    "org.fixture.game",
                    "framestats",
                ] => {
                    probes.push("frames");
                    bail!("frame data unavailable")
                }
                unexpected => panic!("unexpected adb arguments: {unexpected:?}"),
            }
        })?;
        assert_eq!(pid_queries, 2);
        assert_eq!(probes, ["log", "cpu", "mem", "frames"]);
        assert_eq!(report["pid"], 42);
        assert_eq!(report["logs"]["text"], "fixture log");
        assert_eq!(
            report["platformUiFrames"]["error"],
            "frame data unavailable"
        );
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_devices_and_invalid_package_ids() {
        let ambiguous = inspect(request(None), |args| {
            assert_eq!(args, ["devices"]);
            Ok(output("emulator-5554\tdevice\nother\tdevice\n"))
        })
        .unwrap_err();
        assert!(ambiguous.to_string().contains("multiple authorized"));
        let invalid = Request {
            package: Some("org.fixture; echo".into()),
            ..request(None)
        };
        assert!(inspect(invalid, |_| panic!("invalid package reached adb")).is_err());
    }
}
