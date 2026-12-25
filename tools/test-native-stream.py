"""Discover every engine-owned route. Compare authored and cooked gameplay."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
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


def check(cli, folder, name, count, quick):
    """Replay one route and return how many cooked builds agree with it."""
    def run(*options):
        return json.loads(subprocess.check_output([
            cli, "--project", folder, "test", "--scenario", name, *options
        ], timeout=300))

    source = run()
    assert source["scenario"] == name and source["assertions"] == count
    if quick:
        return 0
    expected = gameplay(source)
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
    return len(TARGETS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quick", action="store_true", help="use debug CLI and authored inputs only")
    parser.add_argument("--project", help="limit to one project, e.g. samples/gallery")
    args = parser.parse_args()
    cli = Path("target") / ("debug" if args.quick else "release") / "rgine"
    routes = [route for route in discover()
              if not args.project or route[0] == Path(args.project).as_posix()]
    assert routes, "no matching routes"
    for folder in dict.fromkeys(folder for folder, _, _ in routes):
        result = json.loads(subprocess.check_output([cli, "--project", folder, "validate"], timeout=180))
        manifest = tomllib.loads((Path(folder) / "game.toml").read_text(encoding="utf8"))
        assert set(result["scenarios"]) == set(manifest["tests"]), folder
    cooked = 0
    # Each route is its own process. The complete games take a minute in a debug
    # build, so every core plays one.
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        jobs = [pool.submit(check, cli, *route, args.quick) for route in routes]
        try:
            for (folder, name, count), job in zip(routes, jobs):
                cooked += job.result()
                print(f"{folder} / {name} ({count} assertions)", flush=True)
        except BaseException:
            pool.shutdown(wait=False, cancel_futures=True)
            raise
    assertions = sum(count for _, _, count in routes)
    print(f"Passed {len(routes)} authored routes with {assertions} assertions and {cooked} cooked comparisons")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    main()
