"""Public CLI and MCP contracts for validation, measurements and failed command batches."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

CLI = "target/debug/rgine"


class Cli(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name) / "project"
        shutil.copytree("fixtures/physics", self.root, ignore=shutil.ignore_patterns(".rgine", ".codex", "rgine.lock"))

    def cli(self, *args, reject=None):
        result = subprocess.run([CLI, "--project", self.root, *args], text=True, capture_output=True, timeout=30)
        self.assertNotIn("panicked", result.stderr)
        if reject:
            self.assertGreater(result.returncode, 0, args)
            self.assertIn(reject, result.stderr)
            return
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_validation_rejects_malformed_scenarios_without_rewriting_sources(self):
        path = self.root / "crossing.json"
        for steps, reason in [
            ([], "at least one assertion"),
            ([{"ticks": 0, "expect": {"/tick": 0}}], "invalid replay length"),
            ([{"ticks": 1000000}, {"expect": {"/tick": 1}}], "invalid replay length"),
            ([{"expect": {"tick": 1}}], "JSON pointer"),
            ([{"input": {"movement": [2, 0]}, "expect": {"/tick": 1}}], "movement"),
            ([{"input": {"actions": ["unknown"]}, "expect": {"/tick": 1}}], "undeclared action"),
        ]:
            with self.subTest(steps=steps):
                path.write_text(json.dumps(dict(seed=2, steps=steps)))
                before = path.read_bytes()
                self.cli("validate", reject=reason)
                self.assertEqual(path.read_bytes(), before)

    def test_invalid_physics_and_missing_expected_values(self):
        path = self.root / "drop.json"
        source = json.loads(path.read_text())
        ball = source["physics"]["bodies"]["ball"]["desc"]
        for patch, reason in [
            ({"rotation": [0,0,0,0]}, "invalid 3D rotation"),
            ({"friction": 1.1}, "invalid 3D body material"),
            ({"shape": {"kind": "box", "half_extents": [1,-1,1]}}, "invalid 3D box"),
            ({"shape": {"kind": "capsule_y", "half_height": -1, "radius": 1}}, "invalid 3D capsule"),
        ]:
            with self.subTest(patch=patch):
                source["physics"]["bodies"]["ball"]["desc"] = ball | patch
                path.write_text(json.dumps(source))
                self.cli("validate", reject=reason)
        source["physics"]["bodies"]["ball"]["desc"] = ball
        path.write_text(json.dumps(source))
        (self.root / "crossing.json").write_text(json.dumps({
            "seed": 2, "steps": [{"expect": {"/state/absent": None}}]}))
        self.cli("test", "--scenario", "crossing", reject="missing /state/absent")

    def test_profile_coverage_and_incompatible_comparisons(self):
        before = self.root / ".rgine/profiles/base.json"
        after = before.with_name("after.json")
        args = ["profile", "--scenario", "crossing", "--warmup", "3", "--frames"]
        for count in ("0", "100001"):
            self.cli(*args, count, reject="frame count")
        report = self.cli(*args, "90", "--output", before)
        self.assertEqual(report, json.loads(before.read_text()))
        stats = report["cpuUpdateUs"]
        self.assertEqual(stats["samples"], 90)
        self.assertTrue(0 <= stats["median"] <= stats["p95"] <= stats["max"])
        self.assertFalse(report["gpuTimestampSupported"])
        for field in ("gpuMs", "gpuTimestampCoverage", "cpuRenderSubmitUs"):
            self.assertIsNone(report[field])
        compare = ["profile", "compare", before, after]
        changed = report | {"revision": "other", "peakResidentBytes": report["peakResidentBytes"] + 20}
        after.write_text(json.dumps(changed))
        delta = self.cli(*compare)["delta"]
        self.assertEqual(delta["peakResidentBytes"], 20)
        self.assertEqual(delta["cpuUpdateUs"]["p95"], 0)
        for field in ("seed", "scenario", "backend", "adapter", "resolution", "os", "arch", "build", "frames", "warmup"):
            with self.subTest(field=field):
                after.write_text(json.dumps(changed | {field: "different"}))
                self.cli(*compare, reject=f"incompatible profiles: {field}")

    def test_mcp_retries_preserve_events_and_match_the_cli(self):
        with subprocess.Popen([CLI, "--project", self.root, "mcp"], text=True,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
            def tool(name, **args):
                req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=args))
                print(json.dumps(req), file=server.stdin, flush=True)
                result = json.loads(server.stdout.readline())["result"]
                if name == "preview_input":
                    self.assertTrue(result["isError"])
                    self.assertIn("unsupported physics command", result["content"][0]["text"])
                    return
                self.assertFalse(result.get("isError"), result)
                return result["structuredContent"]
            try:
                caps = tool("project_inspect", view="capabilities")["content"]["physics"]
                self.assertEqual(caps["buildWeb"], "tools/build-web physics-2d,physics-3d")
                self.assertEqual(tool("project_inspect", view="schemas")["content"], self.cli("schemas"))
                self.assertEqual(tool("preview_start", seed=12)["physics"]["tick"], 0)
                for _ in range(10):
                    frame = tool("preview_step", ticks=1)
                    if frame["physics"]["events"]:
                        break
                self.assertEqual(frame["physics"]["events"][0]["kind"], "sensor_entered")
                tool("preview_input", actions=["invalid"])
                self.assertEqual(frame, tool("preview_snapshot"))
                self.assertEqual(frame["physics"], tool("preview_reload")["physics"])
                self.assertEqual(tool("preview_step", ticks=1)["state"]["entries"], 1)
                self.assertTrue(tool("preview_step", ticks=75)["state"]["landed"])
                self.assertEqual(tool("test_run", scenario="crossing")["snapshot"],
                                 self.cli("test", "--scenario", "crossing")["snapshot"])
            finally:
                server.stdin.close()
                server.wait(timeout=10)


if __name__ == "__main__":
    unittest.main(verbosity=2)
