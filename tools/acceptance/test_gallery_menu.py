"""Check the authored gallery filter against the real session and menu state."""
import json
import subprocess
import unittest

from project import CLI, ROOT


class GalleryMenu(unittest.TestCase):
    def test_gallery_tag_filters(self):
        scenario = ROOT / "samples/gallery/game/menu/tests/filters.json"
        assertions = sum(len(step.get("expect", {})) for step in json.loads(scenario.read_text())["steps"])
        proc = subprocess.run(
            [CLI, "--project", ROOT / "samples/gallery", "test", "--scenario", "filters"],
            cwd=ROOT, text=True, capture_output=True, timeout=180,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(json.loads(proc.stdout)["assertions"], assertions)
