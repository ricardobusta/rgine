"""Compare authored and cooked gameplay using the release CLI on this host."""
import json
from pathlib import Path
import subprocess
import tomllib

CLI = Path("target/release/rgine")


def run(project, name, *options):
    return json.loads(subprocess.check_output([
        CLI, "--project", project, "test", "--scenario", name, *options
    ]))


def gameplay(report):
    snapshot = report["snapshot"].copy()
    del snapshot["appliedRevision"]
    # Derived media sizes may differ. Ownership and retirement must agree.
    assets = snapshot["assets"]
    assert not assets["pendingBytes"]
    snapshot["assets"] = {"live": assets["live"], "owners": assets["owners"]}
    return report["assertions"], snapshot


for folder in ["arcade", "sunwake", "verdant-walk"]:
    root = Path("samples") / folder
    routes = tomllib.loads((root / "game.toml").read_text())["tests"]
    for name in routes:
        source = run(root, name)
        expected = gameplay(source)
        for target in ["web", "macos", "windows", "linux", "ios", "android"]:
            result = run(root, name, "--target", target)
            assert result["cook"]["target"] == target
            assert result["cook"]["revision"] == source["snapshot"]["appliedRevision"]
            assert gameplay(result) == expected, (folder, name, target)
            stats = result["bundleStreaming"]
            assert stats["stagingBytes"] == 0 and not stats["pending"]
            assert 0 < stats["readFiles"] < result["bundleReads"]["count"]
            assert 0 < stats["readBytes"] < result["bundleReads"]["bytes"]
            assert stats["peakStagingBytes"] > 0
            assert stats["decodedBytes"] > 0 and stats["decodeBatches"] > 0
            if target == "web":
                print(folder, name, result["assertions"], stats, flush=True)
        print(folder, name, "matched on six cooked profiles", flush=True)
