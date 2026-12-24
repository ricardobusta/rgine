"""Discover every engine-owned route. Compare authored and cooked gameplay."""
import argparse
import json
from pathlib import Path
import subprocess
import tomllib

TARGETS = ("web", "macos", "windows", "linux", "ios", "android")
# These fixtures deliberately exercise worker decoding, even if content changes.
MEDIA = {
    "samples/gallery": {"tour", "crossing", "resume", "walk", "round", "finish", "traffic", "evening",
                        "jump", "push", "aim", "command", "drive", "quest", "leap", "kart", "grove"},
    "fixtures/instance-grid": {"field", "controls"},
    "fixtures/views": {"two_views"},
}


def gameplay(report):
    snapshot = report["snapshot"].copy()
    del snapshot["appliedRevision"]
    # Derived media sizes may differ. Ownership and retirement must agree.
    assets = snapshot["assets"]
    assert not assets["pendingBytes"], assets
    snapshot["assets"] = {"live": assets["live"], "owners": assets["owners"]}
    return report["assertions"], snapshot


def discover():
    minimum = json.loads(Path("tools/replay-baseline.json").read_text())
    roots = {p.parent.as_posix(): p for area in ("fixtures", "samples")
             for p in sorted(Path(area).glob("*/game.toml"))}
    assert not minimum.keys() - roots.keys(), f"missing projects: {minimum.keys() - roots.keys()}"
    for folder, manifest in roots.items():
        game = tomllib.loads(manifest.read_text(encoding="utf8"))
        if "modules" in game:
            continue  # tools/test-modules.py builds the program that can run it.
        tests = game.get("tests", {})
        required = minimum.get(folder, {})
        assert tests and required.keys() <= tests.keys(), (folder, "missing routes", required.keys() - tests.keys())
        for name, path in tests.items():
            scenario = json.loads((manifest.parent / path).read_text(encoding="utf8"))
            count = sum(len(step.get("expect", {})) for step in scenario["steps"])
            assert count >= required.get(name, 1), (folder, name, "lost assertions", count)
            yield folder, name, count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quick", action="store_true", help="use debug CLI and authored inputs only")
    parser.add_argument("--project", help="limit to one project, e.g. samples/gallery")
    args = parser.parse_args()
    cli = Path("target") / ("debug" if args.quick else "release") / "rgine"
    validated = set()
    routes = assertions = cooked = 0
    for folder, name, count in discover():
        if args.project and folder != Path(args.project).as_posix():
            continue
        if folder not in validated:
            result = json.loads(subprocess.check_output([cli, "--project", folder, "validate"], timeout=180))
            manifest = tomllib.loads((Path(folder) / "game.toml").read_text(encoding="utf8"))
            assert set(result["scenarios"]) == set(manifest["tests"]), folder
            validated.add(folder)
        print(f"{folder} / {name} ({count} assertions)", flush=True)

        def run(*options):
            return json.loads(subprocess.check_output([
                cli, "--project", folder, "test", "--scenario", name, *options
            ], timeout=180))

        source = run()
        assert source["scenario"] == name and source["assertions"] == count
        routes += 1
        assertions += count
        expected = gameplay(source)
        if args.quick:
            continue
        assert source == run(), (folder, name, "non-repeatable authored replay")
        for target in TARGETS:
            result = run("--target", target)
            assert result["cook"]["target"] == target
            assert result["cook"]["revision"] == source["snapshot"]["appliedRevision"]
            assert gameplay(result) == expected, (folder, name, target)
            stats = result["bundleStreaming"]
            assert stats["stagingBytes"] == 0 and not stats["pending"], stats
            assert 0 <= stats["readFiles"] < result["bundleReads"]["count"], stats
            assert 0 <= stats["readBytes"] < result["bundleReads"]["bytes"], stats
            if name in MEDIA.get(folder, ()):
                assert stats["readFiles"] > 0 and stats["readBytes"] > 0, stats
                assert stats["peakStagingBytes"] > 0, stats
                assert stats["decodedBytes"] > 0 and stats["decodeBatches"] > 0, stats
            cooked += 1
    assert routes, "no matching routes"
    print(f"Passed {routes} authored routes with {assertions} assertions and {cooked} cooked comparisons")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    main()
