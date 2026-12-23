"""Small isolated projects for black-box acceptance tests against the real CLI."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / "target/debug" / ("rgine.exe" if os.name == "nt" else "rgine")


class ProjectCase(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="rgine-accept-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name) / "game"
        self.root.mkdir()
        self.manifest = '''version = 1
name = "Acceptance"
description = "Isolated engine probe"
entry = "stage"
actions = ["begin", "retry"]
[scenes]
stage = "stage.json"
[tests]
probe = "probe.json"
'''
        self.scene = dict(version=1, id="stage", script="stage.rhai")
        self.script = "fn update(s,e) { #{state:s} }"
        self.steps = [dict(expect={"/tick": 1})]

    def write(self):
        (self.root / "game.toml").write_text(self.manifest, encoding="utf8")
        (self.root / "stage.json").write_text(json.dumps(self.scene))
        (self.root / "stage.rhai").write_text(self.script, encoding="utf8")
        (self.root / "probe.json").write_text(json.dumps(dict(seed=17, steps=self.steps)))

    def copy_project(self, path, entry=None):
        shutil.copytree(ROOT / path, self.root, dirs_exist_ok=True,
                        ignore=shutil.ignore_patterns(".rgine", ".codex", "rgine.lock"))
        if entry:
            # Start in one scene of a project that has several samples.
            manifest = self.root / "game.toml"
            text = manifest.read_text(encoding="utf8")
            self.assertEqual(text.count('\nentry = "menu"\n'), 1)
            manifest.write_text(text.replace('\nentry = "menu"\n', f'\nentry = "{entry}"\n'), encoding="utf8")

    def invoke(self, *args, reject=None):
        command = [CLI, "--project", self.root, *args]
        proc = subprocess.run(command, cwd=ROOT, text=True, capture_output=True, timeout=180)
        self.assertNotIn("panicked", proc.stderr)
        if reject is not None:
            self.assertGreater(proc.returncode, 0, args)
            self.assertIn(reject, proc.stderr)
            return
        self.assertEqual(proc.returncode, 0, proc.stderr)
        return json.loads(proc.stdout)

    def replay(self):
        self.write()
        count = sum(len(step.get("expect", {})) for step in self.steps)
        self.assertGreater(count, 0)
        report = self.invoke("test", "--scenario", "probe")
        self.assertEqual(report["assertions"], count)
        self.assertEqual(report["snapshot"]["seed"], 17)
        return report["snapshot"]
