"""Inject failures into the packaged Linux player and drive its error window."""
import json
import os
from pathlib import Path
import re
import shutil
import signal
import sqlite3
import subprocess
import time

from project import CLI, ProjectCase


class Player:
    """One packaged game on its own virtual display with recorded clipboard text."""

    def __init__(self, case, package, home):
        self.package, self.home = package, home
        self.tools = home / "tools"
        self.tools.mkdir(parents=True, exist_ok=True)
        for name in ("wl-copy", "zenity"):
            script = self.tools / name
            script.write_text(f'#!/bin/sh\n{{ printf "%s\\n" "$@"; [ {name} = zenity ] || cat; }} > "{home}/{name}.txt"\n')
            script.chmod(0o755)
        read, write = os.pipe()
        self.display = subprocess.Popen(
            ["Xvfb", "-displayfd", str(write), "-screen", "0", "1280x800x24", "-nolisten", "tcp"],
            pass_fds=[write], stderr=subprocess.DEVNULL)
        os.close(write)
        case.addCleanup(self.display.wait)
        case.addCleanup(self.display.terminate)
        with os.fdopen(read) as ready:
            number = ready.readline().strip()
        self.env = dict(os.environ, DISPLAY=f":{number}", XDG_DATA_HOME=str(home),
                        PATH=f"{self.tools}:{os.environ['PATH']}")
        self.env.pop("WAYLAND_DISPLAY", None)
        self.case, self.process = case, None

    def start(self, **env):
        self.seen = len(self.log())
        with open(self.home / "output.txt", "w") as output:
            self.process = subprocess.Popen([self.package / "bin/rgine-player"], env=self.env | env,
                                            stdout=output, stderr=output)
        self.case.addCleanup(self.process.kill)
        self.window = self.wait(lambda: subprocess.run(
            ["xdotool", "search", "--name", "Rgine failure probes"],
            env=self.env, text=True, capture_output=True).stdout.split(), "no window")[-1]
        # Without a window manager nothing else gives the game its focus.
        self.xdotool("windowfocus", self.window)
        time.sleep(1.5)

    def wait(self, check, reason):
        until = time.monotonic() + 15
        while time.monotonic() < until:
            if value := check():
                return value
            time.sleep(0.05)
        self.screenshot("timeout")
        self.case.fail(f"{reason}\n{(self.home / 'output.txt').read_text()[-3000:]}")

    def xdotool(self, *args):
        subprocess.run(["xdotool", *map(str, args)], env=self.env, check=True, capture_output=True)

    def key(self, *names):
        for name in names:
            self.xdotool("windowfocus", self.window, "key", name)
            time.sleep(0.1)

    def log(self):
        path = self.home / "rgine/logs/Rgine-failure-probes.log"
        return path.read_text() if path.exists() else ""

    def expect(self, pattern):
        """Wait for a new log line and continue the search after it."""
        found = self.wait(lambda: re.compile(pattern, re.M).search(self.log(), self.seen), f"no {pattern}")
        self.seen = found.end()
        time.sleep(0.5)  # The window ignores input that was already on its way.
        return found

    def saved(self):
        for path in (self.home / "rgine").glob("*.sqlite"):
            with sqlite3.connect(f"file:{path}?mode=ro", uri=True) as saves:
                for table, in saves.execute("select name from sqlite_master where type='table'").fetchall():
                    for row in saves.execute(f"select * from {table}"):
                        for value in row:
                            if '"value"' in str(value):
                                return json.loads(value)["value"]

    def screenshot(self, name):
        if folder := os.environ.get("RGINE_CAPTURE"):
            subprocess.run(["import", "-window", "root", Path(folder) / f"{name}.png"], env=self.env)

    def exit_code(self):
        return self.process.wait(timeout=15)


class Failures(ProjectCase):
    def package(self, profile):
        if not getattr(self, "exported", None):
            self.copy_project("fixtures/failures")
            self.exported = self.root / ".rgine/builds/linux"
            self.invoke("export", "--development", "--target", "linux", "--output", self.exported)
        package = self.root / f".rgine/builds/{profile}"
        shutil.copytree(self.exported, package)
        # A release export needs a clean pinned engine. The player reads only this field.
        path = package / "share/rgine/project.json"
        index = json.loads(path.read_text())
        index["buildProfile"] = profile
        path.write_text(json.dumps(index))
        (package / "share/rgine" / index["files"]["tone.wav"]).unlink()
        return package, index

    def drive(self, profile):
        release = profile == "release"
        package, index = self.package(profile)
        player = Player(self, package, self.root / f"home-{profile}")
        player.start()
        player.key("6")
        player.wait(lambda: player.saved() == 1, "no checkpoint")

        # One failure stops play. The log and the copied text name the cause.
        player.key("1")
        player.expect(r"^RG-SCRIPT: stage\.rhai:3:5: Runtime error: injected failure")
        player.expect(re.escape(f"Build: {index['buildId']} ({profile})"))
        first = int(player.expect(r"^Scene: stage, tick (\d+), seed 42")[1])
        player.screenshot(profile)
        player.key("7", "c")
        copied = player.wait(lambda: (player.home / "wl-copy.txt").exists()
                             and (player.home / "wl-copy.txt").read_text(), "nothing copied")
        self.assertIn("RG-SCRIPT: stage.rhai:3:5:", copied)
        self.assertIn(f"Project: {index['revision']}", copied)
        player.key("Return")
        time.sleep(0.5)

        # Play resumed, and the window kept its keys from the game.
        self.assertNotIn("printed line", player.log())
        player.key("7", "3")
        if not release:
            player.expect(r"stage\.rhai:24: printed line")
        player.expect(r"^RG-SCRIPT: stage\.rhai:\d+:\d+: Property not found: tikcs")
        self.assertGreater(int(player.expect(r"^Scene: stage, tick (\d+)")[1]), first)
        self.assertEqual("printed line" in player.log(), not release)
        player.key("Return", "4")
        player.expect(r"^RG-ASSET: loading tone\.wav")
        player.key("Return", "5")
        if release:
            player.expect(r"particles: The pool is full")
        else:
            player.expect(r"^RG-POOL: The particles pool is full")
            player.key("Return")

        # A failure on every tick returns in one window with a count.
        player.key("2")
        for count in range(1, 4):
            player.expect(r"^RG-SCRIPT: .+failure on every tick\nOccurrences: " + str(count) + "$")
            player.key("Return" if count < 3 else "r")
        # Restart loads the last valid save.
        time.sleep(1)
        player.key("6")
        player.wait(lambda: player.saved() == 2, "restart lost the save")
        player.key("1")
        player.expect(r"^RG-SCRIPT: stage\.rhai:3:5")
        player.key("q")
        self.assertEqual(player.exit_code(), 0 if release else 1)

        # A panic keeps its location. Continuing is not offered, so Enter restarts.
        player.start(RGINE_PANIC_TICK="30")
        player.expect(r"^RG-PANIC: .+player\.rs:\d+:\d+: panic requested")
        player.expect(r"^Stack:$")
        player.screenshot(f"{profile}-panic")
        player.key("Return")
        time.sleep(1)
        player.key("6")
        player.wait(lambda: player.saved() == 3, "restart after a panic failed")
        # A window beyond the GPU limit cannot show the error, so the system does.
        player.xdotool("windowsize", player.window, 20000, 600)
        player.expect(r"^RG-PANIC: .+\.rs:\d+:\d+: ")
        self.assertEqual(player.exit_code(), 1)
        self.assertIn("RG-PANIC", (player.home / "zenity.txt").read_text())

        # A killed process cannot show a window. The next launch offers its log.
        player.start()
        player.process.send_signal(signal.SIGKILL)
        player.exit_code()
        player.start()
        (player.home / "wl-copy.txt").unlink()
        player.screenshot(f"{profile}-crash")
        player.key("c")
        copied = player.wait(lambda: (player.home / "wl-copy.txt").exists()
                             and (player.home / "wl-copy.txt").read_text(), "no crash log")
        self.assertIn("Started Rgine failure probes", copied)
        player.key("Return", "6")
        player.wait(lambda: player.saved() == 4, "play did not continue after the crash notice")
        player.key("1")
        player.expect(r"^RG-SCRIPT")
        player.key("q")
        self.assertEqual(player.exit_code(), 0 if release else 1)

    def test_m2_24_linux_error_lookup(self):
        """Explain copied text from a stripped player with the archive of its build."""
        self.copy_project("fixtures/failures")
        package, archives = self.root / ".rgine/builds/linux", self.root / "kept"
        report = self.invoke(
            "export", "--development", "--target", "linux",
            "--symbols", archives, "--output", package)
        archive = archives / report["buildId"]
        self.assertEqual(report["symbols"], str(archive))

        # Nothing in the package gives the names or the authored lines away.
        packaged = {path.name for path in package.rglob("*") if path.is_file()}
        self.assertFalse(packaged & {"archive.json", "symbols"}, packaged)
        sections = subprocess.run(["readelf", "-SW", package / "bin/rgine-player"],
                                  text=True, capture_output=True, check=True).stdout
        self.assertNotRegex(sections, r"\.symtab|\.debug_(info|line|str)")
        self.assertTrue((archive / "rgine-player").is_file(), "build the player with tools/build-linux")

        def explain(text, folder=archives, ok=True):
            result = subprocess.run([CLI, "--project", self.root, "explain-error", "--symbols", folder],
                                    input=text, text=True, capture_output=True)
            self.assertEqual(result.returncode == 0, ok, result.stderr)
            return json.loads(result.stdout) if ok else result.stderr

        player = Player(self, package, self.root / "home")
        player.start()
        player.key("1")
        player.expect(r"^RG-SCRIPT: stage\.rhai:3:5: Runtime error: injected failure")
        player.key("c")
        copied = player.wait(lambda: (player.home / "wl-copy.txt").exists()
                             and (player.home / "wl-copy.txt").read_text(), "nothing copied")
        script = explain(copied)["script"]
        self.assertEqual((script["path"], script["line"], script["column"], script["function"]),
                         ("stage.rhai", 3, 5, "broken_rule"))
        self.assertEqual((script["callers"][0]["line"], script["callers"][0]["function"]), (11, "update"))
        player.key("q")
        self.assertEqual(player.exit_code(), 1)

        player.start(RGINE_PANIC_TICK="30")
        player.expect(r"^RG-PANIC: .+player\.rs:\d+:\d+: panic requested")
        panic = player.log()
        panic = panic[panic.rindex("RG-PANIC"):]
        player.key("q")
        self.assertEqual(player.exit_code(), 1)
        self.assertNotIn("rgine_render::", panic)
        calls = [call for frame in explain(panic)["stack"] for call in frame]
        self.assertTrue(any((call.get("file") or "").endswith("player.rs") and call["line"] for call in calls), calls)
        self.assertTrue(any("rgine_" in (call["function"] or "") for call in calls), calls)

        # Another build, a renamed archive and text without a build are refused.
        other = panic.replace(report["buildId"], "0123456789abcdef")
        self.assertIn("no archive for build 0123456789abcdef", explain(other, ok=False))
        self.assertIn("belongs to build", explain(other, folder=archive, ok=False))
        self.assertIn("no build ID", explain("RG-SCRIPT: x", ok=False))

    def test_m2_21_linux_development_errors(self):
        self.drive("development")

    def test_m2_22_linux_release_errors(self):
        self.drive("release")
