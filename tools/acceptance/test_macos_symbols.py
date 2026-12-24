"""Look up real errors from stripped macOS players without driving a window."""
import json
import os
import re
import subprocess
import sys

from project import CLI, ProjectCase


class MacSymbols(ProjectCase):
    def test_m2_11_native_hardened_scripts(self):
        self.assertEqual(sys.platform, "darwin", "run this case in the native-macos lane")
        self.copy_project("fixtures/failures")
        script_path = self.root / "stage.rhai"
        source = script_path.read_text()
        plain = self.root / ".rgine/builds/plain.app"
        compact = self.root / ".rgine/builds/compact.app"
        archives = self.root / "kept"

        def packaged_script(output):
            resources = output / "Contents/Resources"
            index = json.loads((resources / "project.json").read_text())
            return index, (resources / index["files"]["stage.rhai"]).read_bytes()

        self.invoke("export", "--development", "--target", "macos", "--output", plain)
        plain_index, plain_script = packaged_script(plain)
        self.assertEqual(plain_script.decode(), source)
        self.assertNotIn("protection", plain_index)

        script_path.write_text(source.replace(
            'state = #{ticks:0, saved:0, stuck:false};',
            'state = #{ticks:0, saved:0, stuck:false}; broken_rule();'))
        report = self.invoke("export", "--development", "--target", "macos",
                             "--harden", "--symbols", archives, "--output", compact)
        index, compact_script = packaged_script(compact)
        self.assertEqual(index["protection"], report["protection"])
        self.assertEqual(index["protection"]["scripts"], "rhai-compact")
        self.assertLess(len(compact_script), len(source))
        self.assertNotIn(b"Each action injects one failure", compact_script)
        archive = archives / report["buildId"]
        self.assertEqual(report["symbols"], str(archive))
        self.assertFalse(str(archive).startswith(str(compact)))
        self.assertEqual((archive / "scripts/stage.rhai").read_text(), script_path.read_text())
        self.assertTrue(json.loads((archive / "archive.json").read_text())["scripts"]["stage.rhai"])

        home = self.root / "compact-home"
        home.mkdir()
        player = compact / "Contents/MacOS/rgine-player"
        try:
            subprocess.run([player], cwd=self.root, capture_output=True, text=True,
                           env=dict(os.environ, HOME=str(home)), timeout=12)
        except subprocess.TimeoutExpired:
            pass  # The error window stays open until a person dismisses it.
        log = home / "Library/Application Support/Rgine/logs/Rgine-failure-probes.log"
        text = log.read_text() if log.exists() else ""
        self.assertIn("RG-SCRIPT: stage.rhai:", text)
        explained = subprocess.run([CLI, "--project", self.root, "explain-error",
                                    "--symbols", archives], input=text, text=True,
                                   capture_output=True, timeout=30, check=True)
        script = json.loads(explained.stdout)["script"]
        self.assertEqual((script["path"], script["line"], script["function"]),
                         ("stage.rhai", 3, "broken_rule"))

    def test_m2_24_macos_error_lookup(self):
        self.assertEqual(sys.platform, "darwin", "run this case in the native-macos lane")
        self.copy_project("fixtures/failures")
        source = (self.root / "stage.rhai").read_text()
        archives = self.root / "kept"

        def package(name):
            output = self.root / f".rgine/builds/{name}.app"
            report = self.invoke("export", "--development", "--target", "macos",
                                 "--symbols", archives, "--output", output)
            archive = archives / report["buildId"]
            self.assertEqual(report["path"], str(output))
            self.assertEqual(report["symbols"], str(archive))
            self.assertTrue((archive / "rgine-player").is_file(),
                            "build the player with tools/build-macos")
            self.assertTrue((archive / "scripts/stage.rhai").is_file())

            # Exercise the release error wording using a development export;
            # the CLI requires a clean pinned engine for a release export.
            index_path = output / "Contents/Resources/project.json"
            index = json.loads(index_path.read_text())
            index["buildProfile"] = "release"
            index_path.write_text(json.dumps(index))

            player = output / "Contents/MacOS/rgine-player"
            packaged = {path.name for path in output.rglob("*") if path.is_file()}
            self.assertFalse(packaged & {"archive.json", "stage.rhai", "rgine-player.dSYM"})
            sections = subprocess.run(["otool", "-l", player], text=True,
                                      capture_output=True, check=True).stdout
            self.assertNotIn("__DWARF", sections)
            names = subprocess.run(["nm", "-a", player], text=True, capture_output=True)
            self.assertNotIn("rgine_symbol_anchor", names.stdout)
            self.assertNotIn("rgine_render::", names.stdout)
            return report, archive, player

        def explain(text, folder=archives, ok=True):
            result = subprocess.run([CLI, "--project", self.root, "explain-error",
                                     "--symbols", folder], input=text, text=True,
                                    capture_output=True, timeout=30)
            self.assertEqual(result.returncode == 0, ok, result.stderr)
            return json.loads(result.stdout) if ok else result.stderr

        def logged(player, name, pattern, **extra):
            home = self.root / name
            home.mkdir()
            log = home / "Library/Application Support/Rgine/logs/Rgine-failure-probes.log"
            try:
                subprocess.run([player], cwd=self.root, capture_output=True, text=True,
                               env=dict(os.environ, HOME=str(home), **extra), timeout=12)
            except subprocess.TimeoutExpired:
                pass  # The error window stays open until a person dismisses it.
            text = log.read_text() if log.exists() else ""
            match = re.search(pattern, text, re.M | re.S)
            self.assertIsNotNone(match, f"no {pattern} in player log: {text[-2000:]}")
            return text[match.start():]

        # A failure on entry supplies a real error report without macOS key
        # injection or Accessibility permission. It keeps the source line.
        self.assertIn('state = #{ticks:0, saved:0, stuck:false};', source)
        script_path = self.root / "stage.rhai"
        script_path.write_text(source.replace(
            'state = #{ticks:0, saved:0, stuck:false};',
            'state = #{ticks:0, saved:0, stuck:false}; broken_rule();'))
        script_report, _, script_player = package("script")
        script_error = logged(script_player, "script-home", r"RG-SCRIPT: stage\.rhai:.*injected failure")
        self.assertIn(f"Build: {script_report['buildId']} (release)", script_error)
        script = explain(script_error)["script"]
        self.assertEqual((script["path"], script["line"], script["column"], script["function"]),
                         ("stage.rhai", 3, 5, "broken_rule"))
        self.assertEqual((script["callers"][0]["line"], script["callers"][0]["function"]),
                         (8, "update"))

        script_path.write_text(source)
        panic_report, archive, panic_player = package("panic")
        panic = logged(panic_player, "panic-home", r"RG-PANIC:.*?Stack:\n",
                       RGINE_PANIC_TICK="0")
        self.assertIn(f"Build: {panic_report['buildId']} (release)", panic)
        self.assertNotIn("rgine_render::", panic)
        calls = [call for frame in explain(panic)["stack"] for call in frame]
        self.assertTrue(any((call.get("file") or "").endswith("player.rs") and call.get("line")
                            for call in calls), calls)
        self.assertTrue(any("rgine_" in (call.get("function") or "") for call in calls), calls)

        other = panic.replace(panic_report["buildId"], "0123456789abcdef")
        self.assertIn("no archive for build 0123456789abcdef", explain(other, ok=False))
        self.assertIn("belongs to build", explain(other, folder=archive, ok=False))
        self.assertIn("no build ID", explain("RG-SCRIPT: x", ok=False))
