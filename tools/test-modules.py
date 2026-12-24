"""Build fixtures/modules with its Rust code and check replays, saves, failures and packages.

The program behind `rgine test` is always checked. --web and --desktop add the
players. The builds stay in target/test-modules, so a second run is short.
"""
import argparse
import json
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "fixtures/modules"
GAME = ROOT / "target/test-modules/game"
OUTPUT = ROOT / "target/test-modules/packages"
SUFFIX = ".exe" if sys.platform == "win32" else ""
CLI = ROOT / f"target/debug/rgine{SUFFIX}"
DESKTOP = {"darwin": "macos", "linux": "linux", "win32": "windows"}.get(sys.platform)
SAVED = {"interface": "v1", "version": 1, "state": {"count": 7}}


def rgine(*args, reject=None):
    result = subprocess.run([CLI, "--project", GAME, *args], cwd=ROOT, text=True,
                            capture_output=True, timeout=1800)
    if reject:
        assert result.returncode and reject in result.stderr, (args, reject, result.stderr[-2000:])
        return None
    assert result.returncode == 0, (args, result.stderr[-4000:])
    return json.loads(result.stdout)


def write(name, text):
    """Keep the time of an unchanged file, so that Cargo has nothing to do."""
    path = GAME / name
    if not path.is_file() or path.read_text(encoding="utf8") != text:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf8")


def release(version, manifest=lambda text: text):
    """Turn the copy into one version of the game."""
    for file in SOURCE.rglob("*"):
        name = file.relative_to(SOURCE)
        if not file.is_file() or ".rgine" in name.parts or name.name == "rgine.modules.lock":
            continue
        if file.suffix == ".rgm":
            (GAME / name).write_bytes(file.read_bytes())
            continue
        text = file.read_text(encoding="utf8")
        if name.name == "game.toml":
            if version == 2:
                text = text.replace("state_version = 1", "state_version = 2", 1)
            text = manifest(text)
        if version == 2 and name.as_posix() == "modules/counter/src/lib.rs":
            text = (SOURCE / "versions/counter-2.rs").read_text(encoding="utf8")
        write(name, text)


def replay(step, reject=None):
    """Play one tick and return its snapshot."""
    step = dict(step, expect={"/tick": 1})
    write("replay.json", json.dumps(dict(seed=3, steps=[step])))
    report = rgine("test", "--scenario", "replay", reject=reject)
    return report and report["snapshot"]


def restore(record, actions=("save",)):
    return dict(input=dict(saved={"modules": {"counter": record}}, actions=list(actions)))


class Server:
    """An MCP session, which keeps one game running across failures."""

    def __init__(self):
        self.process = subprocess.Popen([CLI, "--project", GAME, "mcp"], cwd=ROOT, text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def __call__(self, tool, reject=None, **arguments):
        request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=tool, arguments=arguments))
        print(json.dumps(request), file=self.process.stdin, flush=True)
        result = json.loads(self.process.stdout.readline())["result"]
        if reject:
            assert result.get("isError") and reject in result["content"][0]["text"], result
            return None
        assert not result.get("isError"), result
        return result["structuredContent"]

    def close(self):
        self.process.stdin.close()
        assert self.process.wait(timeout=30) == 0


def check_build_errors():
    receipt = GAME / ".rgine/modules/program/rgine-modules.json"
    receipt.unlink(missing_ok=True)
    rgine("validate", reject="Run `rgine modules build`")
    release(1, lambda text: text.replace('["checkpoint"]', '["network"]'))
    missing = "module counter needs the capability network, which the target {} does not provide"
    for target in ("web", "windows", "macos", "linux", "android", "ios"):
        rgine("modules", "build", "--target", target, reject=missing.format(target))
    release(1)
    write("modules/counter/Cargo.toml", (SOURCE / "modules/counter/Cargo.toml").read_text().replace('"1"', '"2"'))
    rgine("modules", "build", reject="uses rgine-module-api 2, this engine provides version 1")
    release(1)


def check_first_release():
    assert [module["id"] for module in rgine("modules", "build")["modules"]] == ["counter", "probe"]
    rgine("validate")
    scenario = json.loads((SOURCE / "replay.json").read_text())
    assert sum(step.get("ticks", 1) for step in scenario["steps"]) == 120
    first = rgine("test", "--scenario", "replay")
    assert first == rgine("test", "--scenario", "replay"), "the replay is not repeatable"
    assert len(first["modules"]) == 2 and all(module["source"] for module in first["modules"])
    for target in ("web", "windows", "macos", "linux", "android", "ios"):
        cooked = rgine("test", "--scenario", "replay", "--target", target)
        for field in ("tick", "state", "modules", "moduleDigest", "checkpoint"):
            assert cooked["snapshot"].get(field) == first["snapshot"].get(field), (target, field)

    costs = rgine("profile", "--scenario", "replay", "--warmup", "0", "--frames", "120")
    assert costs["modules"].keys() == {"counter", "probe"}, costs["modules"]
    assert costs["modules"]["counter"]["peakCommands"] == 1
    assert costs["modules"]["probe"]["peakStateBytes"] > 50 and costs["moduleUpdateUs"]["samples"] > 0

    # A fresh session continues from the save.
    saved = replay(restore(SAVED, ["increment", "save"]))
    assert saved["checkpoint"]["modules"]["counter"] == SAVED | {"state": {"count": 8}}, saved
    replay(restore(SAVED | {"version": 2}), reject="the save has state version 2 (v1) of module counter")
    replay(restore(SAVED | {"interface": "v2"}), reject="reads up to version 1 (v1)")
    write("replay.json", (SOURCE / "replay.json").read_text())


def check_failures():
    server = Server()
    declared = server("project_inspect", view="capabilities")["content"]["nativeModules"]
    assert [module["id"] for module in declared["declared"]] == ["counter", "probe"]
    server("preview_start", seed=5)
    server("preview_input", actions=["increment"])
    server("preview_input", actions=["travel"])
    good = server("preview_step", ticks=3)
    for action, reason in (("fail", "module probe failed in step: rule: injected failure"),
                           ("invalid", "the state must be an object")):
        server("preview_input", actions=[action], reject=reason)
        assert server("preview_snapshot") == good, "a rejected tick changed the game"
    good = server("preview_step", ticks=1)
    server("preview_input", actions=["panic"], reject="module probe panicked in step")
    assert server("preview_snapshot") == good, "a panic changed the game"
    server("preview_step", ticks=1, reject="the session ended when a module panicked")
    server("preview_start", seed=5)
    server("preview_step", ticks=1)

    # A change is reported until the program has it.
    source = (GAME / "modules/counter/src/lib.rs").read_text(encoding="utf8")
    write("modules/counter/src/lib.rs", source + "\n// changed\n")
    server("preview_reload", reject="native modules changed")
    server("preview_start", reject="the source of module counter changed after this program was built")
    server.close()
    rgine("validate", reject="changed after the last build")
    release(1)
    rgine("validate")


def check_second_release():
    release(2)
    rgine("modules", "build")
    snapshots = [replay(restore(SAVED, ["increment", "save"])) for _ in range(2)]
    assert snapshots[0] == snapshots[1], "the migration is not repeatable"
    expected = {"interface": "v1", "version": 2, "state": {"total": 8, "saves": 2, "count": 8}}
    assert snapshots[0]["checkpoint"]["modules"]["counter"] == expected, snapshots[0]
    replay(restore(SAVED | {"state": {"wrong": 1}}), reject="module counter failed in migrate: bad-save")


def export(target, name, **options):
    release(options.get("version", 1), options.get("manifest", lambda text: text))
    rgine("modules", "build", "--target", target)
    folder = OUTPUT / name
    report = rgine("export", "--development", "--target", target, "--output", folder,
                   "--symbols", OUTPUT / "symbols")
    return folder, report


def check_package(folder, report, program, index):
    """Only the declared modules and what the game registers may ship."""
    package = json.loads(index.read_text())
    assert [module["id"] for module in package["modules"]] == ["counter", "probe"]
    assert all(module.keys() == {"id", "interface", "stateVersion"} for module in package["modules"])
    names = {file.name for file in folder.rglob("*") if file.is_file()}
    assert not names & {"Cargo.toml", "lib.rs", "rgine-modules.json", "rgine.modules.lock"}, names
    assert not [name for name in package["files"] if name.startswith(("modules/", "versions/"))]
    for file in (path for path in folder.rglob("*") if path.is_file()):
        data = file.read_bytes()
        assert str(ROOT).encode() not in data, f"{file} contains a path of this computer"
        assert b"modules/counter/Cargo.toml" not in data, file
    code = program.read_bytes()
    assert b"injected failure" in code, "the package lacks a declared module"
    assert b"undeclared-idle-module" not in code, "the package contains an undeclared module"
    notices = next(folder.rglob("NOTICES.txt")).read_text(encoding="utf8")
    assert "\nlibm " in notices and "wasm-bindgen" in notices or program.suffix != ".wasm"
    archive = json.loads((Path(report["symbols"]) / "archive.json").read_text())
    sources = archive["modules"]["modules"]
    assert archive["modules"] == report["nativeModules"] and all(len(m["source"]) == 64 for m in sources)
    size = report["uncompressedBytes"]
    print(f"{report['target']}: {size} bytes, build {report['buildId']}, modules {package['modules']}", flush=True)


def check_web():
    folders = {}
    for version in (2, 1):
        folder, report = export("web", f"web-{version}", version=version)
        folders[version] = folder
        check_package(folder, report, folder / "rgine_render_bg.wasm", folder / "project.json")
    subprocess.run([sys.executable, "tools/test-parity.py", GAME, "--package", folders[1]], cwd=ROOT, check=True)
    subprocess.run(["node", "tools/test-modules.mjs", folders[1], folders[2]], cwd=ROOT, check=True, timeout=300)
    check_preview()


def check_preview():
    """A live preview names the build command after a change in Rust code."""
    preview = subprocess.Popen([CLI, "--project", GAME, "preview"], cwd=ROOT, text=True,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        address = preview.stdout.readline().strip()

        def fetch(path):
            with urllib.request.urlopen(address + path, timeout=30) as response:
                return json.load(response)

        revision = fetch("project.json")["revision"]
        source = (GAME / "modules/probe/src/lib.rs").read_text(encoding="utf8")
        write("modules/probe/src/lib.rs", source + "\n// changed\n")
        assert "Run `rgine modules build --target web`" in fetch("changes")["error"]
        release(1)
        assert fetch("changes")["revision"] == revision
    finally:
        preview.terminate()
        preview.wait()


def check_desktop():
    def launch(folder, report, keys="KeyL", data=OUTPUT / "saves", reject=None):
        command = [folder / report["entrypoint"], "--probe-ticks", "2", "--data-dir", data, "--held-keys", keys]
        result = subprocess.run(command, text=True, capture_output=True, timeout=60)
        if reject:
            assert result.returncode and reject in result.stderr, result.stderr
            return None
        assert result.returncode == 0, result.stderr
        return json.loads(result.stdout)["snapshot"]

    def saved():
        database, = (OUTPUT / "saves").rglob("*.sqlite")
        with sqlite3.connect(database) as slots:
            payload, = slots.execute("SELECT payload FROM slots WHERE name='checkpoint'").fetchone()
        return json.loads(payload)["modules"]["counter"]

    name = "Game.app" if DESKTOP == "macos" else DESKTOP
    lab = lambda text: text.replace('entry = "room"', 'entry = "lab"')
    failing = export(DESKTOP, f"lab-{name}", manifest=lab)
    first = export(DESKTOP, f"first-{name}")
    folder, report = first
    index = next(folder.rglob("project.json"))
    check_package(folder, report, folder / report["entrypoint"], index)
    second = export(DESKTOP, f"second-{name}", version=2)

    assert launch(*first, "KeyI,KeyK")["modules"]["counter"] == {"count": 1}
    assert launch(*first, "KeyI,KeyK")["modules"]["counter"] == {"count": 2}, "the save was not restored"
    old = saved()
    assert old == SAVED | {"state": {"count": 2}}, old
    for key, reason in (("KeyF", "module probe failed in step"), ("KeyV", "the state must be an object"),
                        ("KeyP", "module probe panicked in step")):
        launch(*failing, key, OUTPUT / "failures", reason)
    assert launch(*second, "KeyK")["modules"]["counter"] == {"total": 2, "saves": 2, "count": 2}
    new = saved()
    assert new["version"] == 2
    launch(*first, "KeyI,KeyK", reject="the save has state version 2")
    assert saved() == new, "a rejected save was replaced"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--web", action="store_true")
    parser.add_argument("--desktop", action="store_true")
    args = parser.parse_args()
    assert not args.desktop or DESKTOP, "no desktop player for this system"
    GAME.mkdir(parents=True, exist_ok=True)
    # The folder holds only what this script writes.
    shutil.rmtree(OUTPUT, ignore_errors=True)
    release(1)
    check_build_errors()
    if args.web:
        rgine("modules", "build")
        check_web()
        release(1)
    if args.desktop:
        check_desktop()
        release(1)
    check_first_release()
    check_failures()
    check_second_release()
    release(1)
    print("native modules passed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    main()
