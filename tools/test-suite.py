#!/usr/bin/env python3
"""Run Rgine checks from a checkout, with isolated outputs and a JSON result per lane."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import traceback
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PYTHON = sys.executable
CLI = "target/debug/rgine"
# Matches `patience` in browser-host.mjs: software rendering needs longer limits.
PATIENCE = 10 if os.environ.get("RGINE_SOFTWARE_GPU") == "1" else 1
WEB = {
    "fixtures/animation": ["animation"],
    "fixtures/lod": ["lod"],
    "fixtures/contracts": ["web", "iframe", "spatial"],
    "fixtures/materials": ["materials"],
    "fixtures/memory": ["preload"],
    "fixtures/physics": ["physics"],
    "fixtures/outline": ["outline"],
    "fixtures/players": ["players"],
    "fixtures/signal-vault": ["signal-vault"],
    "samples/gallery": ["sunwake", "target-run", "save-recovery",
                        "orchard", "verdant", "decode", "arcade", "stream", "loading"],
}


def run(*args, capture=False, timeout=1800):
    command = list(map(str, args))
    if os.name == "nt" and command[0] in {"tools/cargo", "tools/build-web", "tools/build-windows", "tools/check"}:
        command.insert(0, "bash")
    print("+", " ".join(command), flush=True)
    result = subprocess.run(command, check=True, text=True, timeout=timeout,
                            stdout=subprocess.PIPE if capture else None)
    return result.stdout


def quick():
    run("tools/check")


def native():
    run("tools/cargo", "build", "--release", "--locked", "-p", "rgine")
    run(PYTHON, "tools/test-native-stream.py")
    if sys.platform == "darwin":
        run("tools/cargo", "test", "--locked", "-p", "rgine-runtime",
            "--features", "audio-device", "audio::tests")
    # The player modules are optional, so the workspace tests skip them.
    run("tools/cargo", "test", "--locked", "-p", "rgine-render",
        "--features", "desktop-player", "--lib", "native_")
    if sys.platform != "win32":
        # Pixel checks that ordinary test runs skip for lack of an adapter.
        run("tools/cargo", "test", "--locked", "-p", "rgine-render", "--lib", "--", "--ignored")
    desktop = {"darwin": "macos", "linux": "linux", "win32": "windows"}.get(sys.platform)
    if desktop:
        run("tools/cargo", "clippy", "--locked", "-p", "rgine-render",
            "--features", "desktop-player", "--bin", "rgine-player", "--", "-D", "warnings")
        run(f"tools/build-{desktop}")
        run(PYTHON, "tools/test-next.py", "--lane", f"native-{desktop}")
        run(PYTHON, "tools/test-modules.py", "--desktop", timeout=3600)


def web():
    run("node", "tools/test-pointer-queue.mjs")
    run("node", "tools/test-sounds.mjs")
    run("tools/cargo", "build", "--locked", "-p", "rgine")
    for features in ("", "physics-2d", "physics-3d", "physics-2d,physics-3d"):
        run("tools/build-web", features)
        host = Path("target/web-host") / features
        notices = (host / "NOTICES.txt").read_text(encoding="utf8")
        for dimension in ("2d", "3d"):
            for package in ("parry", "rapier"):
                assert (f"\n{package}{dimension} " in notices) == (dimension in features), (features, package)
    run(PYTHON, "tools/test-cook.py")
    run(PYTHON, "tools/test-jobs.py", "--host", "target/web-host")
    with tempfile.TemporaryDirectory(dir="target", prefix="browser-") as temporary:
        root = Path(temporary)
        projects = {path.parent.as_posix() for area in ("fixtures", "samples")
                    for path in Path(area).glob("*/game.toml")}
        required = WEB.keys() | json.loads(Path("tools/replay-baseline.json").read_text()).keys()
        assert required <= projects, f"missing browser projects: {required - projects}"
        projects.remove("fixtures/modules")  # Needs players of its own, see below.
        for project in sorted(projects):
            folder = root / project
            folder.parent.mkdir(exist_ok=True)
            archive = root / (project + ".zip")
            export = [CLI, "--project", project, "export", "--development", "--itch", "--output"]
            run(*export, archive, capture=True)
            run(PYTHON, "tools/test-itch-package.py", archive)
            run(PYTHON, "tools/check-tree.py", "--zip", archive)
            if project == "samples/gallery":
                repeat = root / "second.zip"
                run(*export, repeat, capture=True)
                assert archive.read_bytes() == repeat.read_bytes(), "repeat export changed"
            with zipfile.ZipFile(archive) as package:
                assert len(set(package.namelist())) == len(package.namelist()), "duplicate ZIP entries"
                leaked = {"rgine-host.lock", "rgine.lock", "preview.js"} & {
                    Path(name).name for name in package.namelist()
                }
                assert not leaked, f"{project} includes development files: {sorted(leaked)}"
                package.extractall(folder)
            if project == "fixtures/contracts":
                static = root / "static"
                run(CLI, "--project", project, "export", "--development", "--output", static, capture=True)
                files = lambda path: {p.name: p.read_bytes() for p in path.iterdir()}
                assert files(static) == files(folder), "static and zipped game differ"
            run(PYTHON, "tools/test-parity.py", project, "--package", folder, timeout=1800 * PATIENCE)
            for test in WEB.get(project, []):
                run("node", f"tools/test-{test}.mjs", folder, timeout=240 * PATIENCE)
        run("tools/build-web", "--inspector", "physics-2d,physics-3d")
        inspected = root / "inspected"
        run(CLI, "--project", "fixtures/physics", "export", "--development", "--inspector",
            "--output", inspected, capture=True)
        run("node", "tools/test-inspector.mjs", inspected, timeout=240 * PATIENCE)
    run(PYTHON, "tools/test-modules.py", "--web", timeout=3600)
    run("node", "tools/test-preview.mjs", timeout=240 * PATIENCE)
    run("node", "tools/test-errors.mjs", timeout=240 * PATIENCE)
    run("node", "tools/test-instance-grid.mjs", "fixtures/instance-grid", timeout=240 * PATIENCE)
    run("node", "tools/test-views.mjs", "fixtures/views", timeout=240 * PATIENCE)
    run("node", "tools/test-hud-pointer.mjs", timeout=240 * PATIENCE)
    run("node", "tools/test-motion.mjs", timeout=240 * PATIENCE)


def migration():
    run(PYTHON, "tools/test-migration.py")


LANES = {"quick": quick, "native": native, "migration": migration, "web": web}


def main():
    if not __debug__ or os.environ.get("PYTHONOPTIMIZE"):
        raise SystemExit("Run with Python assertions enabled")
    os.chdir(ROOT)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lane", choices=["all", *LANES], nargs="?", default="quick")
    args = parser.parse_args()
    report = Path(f"target/test-results/{args.lane}.json")
    report.parent.mkdir(parents=True, exist_ok=True)
    results = {"platform": platform.platform(), "lanes": {}}
    failures = []
    for name, execute in LANES.items():
        if args.lane not in ("all", name):
            continue
        entry = results["lanes"][name] = {"status": "running"}
        report.write_text(json.dumps(results, indent=2) + "\n")
        started = time.monotonic()
        try:
            execute()
            if name != "quick":
                run(PYTHON, "tools/test-next.py", "--lane", name)
            entry["status"] = "passed"
        except Exception as error:
            failures.append(name)
            entry.update(status="failed", error=f"{type(error).__name__}: {error}")
            traceback.print_exc()
        finally:
            entry["seconds"] = round(time.monotonic() - started, 2)
            report.write_text(json.dumps(results, indent=2) + "\n")
    print(report.read_text())
    if failures:
        raise SystemExit("Failed lanes: " + ", ".join(failures))


if __name__ == "__main__":
    main()
