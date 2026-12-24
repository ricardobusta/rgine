"""Compare each authored MCP checkpoint with the actual packaged Wasm player."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

# Matches `patience` in browser-host.mjs. Machines without a GPU also run replays slowly.
PATIENCE = 10 if os.environ.get("RGINE_SOFTWARE_GPU") == "1" else 1

# A complete game plays for minutes by the same rules. The native replays run all
# of it, and this comparison of every single frame stops after so many steps.
STEPS = 100


def held_input(event):
    """What stays the same while a step repeats, as `Input::held` does."""
    def values(source):
        return {key:source[key] for key in ("held", "movement", "axes", "touch") if source.get(key)}
    held = values(event)
    players = {player:values(source) for player, source in event.get("players", {}).items()}
    if any(players.values()):
        held["players"] = players
    return held


def native_preview(cli, route):
    requests = []
    checkpoints = set()

    def request(method, params):
        requests.append(dict(jsonrpc="2.0", id=len(requests), method=method, params=params))

    def call(name, **args):
        request("tools/call", dict(name=name, arguments=args))

    request("initialize", dict(protocolVersion="2025-06-18"))
    call("preview_start", seed=route["seed"])
    checkpoints.add(len(requests) - 1)
    for step in route["steps"]:
        controls = step.get("input", {})
        call("preview_input", **controls)
        remaining = step.get("ticks", 1) - 1
        held = held_input(controls)
        if held:
            for _ in range(remaining):
                call("preview_input", **held)
        else:
            while remaining:
                ticks = min(remaining, 3600)
                call("preview_step", ticks=ticks)
                remaining -= ticks
        checkpoints.add(len(requests) - 1)
    lines = [json.dumps(req) for req in requests]
    lines.insert(1, json.dumps(dict(jsonrpc="2.0", method="notifications/initialized")))
    result = subprocess.run([*cli, "mcp"], input="\n".join(lines) + "\n", stdout=subprocess.PIPE,
                            text=True, check=True, timeout=90 * PATIENCE)
    responses = result.stdout.splitlines()
    assert len(responses) == len(requests), (len(responses), len(requests))
    frames = []
    for index, line in enumerate(responses):
        response = json.loads(line)
        assert response["id"] == index and "result" in response, response
        body = response["result"]
        assert not body.get("isError"), (requests[index], body)
        if index in checkpoints:
            frames.append(body["structuredContent"])
    return frames


def compare(expected, actual, location, path=""):
    label = location + path
    if type(expected) is not type(actual):
        raise AssertionError(f"{label}: expected {type(expected).__name__}, got {type(actual).__name__}")
    if isinstance(expected, dict):
        assert expected.keys() == actual.keys(), f"{label}: fields differ {expected.keys() ^ actual.keys()}"
        for key in expected:
            compare(expected[key], actual[key], location, f"{path}/{key}")
    elif isinstance(expected, list):
        assert len(expected) == len(actual), f"{label}: expected {len(expected)} items, got {len(actual)}"
        for index, (left, right) in enumerate(zip(expected, actual)):
            compare(left, right, location, f"{path}/{index}")
    elif expected != actual:
        raise AssertionError(f"{label}: expected {expected!r}, got {actual!r}")


def authored_view(frame):
    # Byte sizes and revisions can change during cooking. Compare these independently
    # to the native cooked result at the end of the route.
    assets = frame["assets"]
    return {**frame, "appliedRevision":None, "assets":{
        key:value for key, value in assets.items()
        if key not in {"peakBytes", "residentBytes", "retainedBytes"}
    }}


def assert_route(frame, step, location):
    for pointer, expected in step.get("expect", {}).items():
        value = frame
        for token in pointer.split("/")[1:]:
            key = token.replace("~1", "/").replace("~0", "~")
            try:
                value = value[int(key)] if isinstance(value, list) else value[key]
            except (KeyError, ValueError, IndexError, TypeError) as error:
                raise AssertionError(f"{location}: missing {pointer}") from error
        # Authored expectations are exact, including explicitly asserted poses.
        compare(expected, value, location + pointer)


def check(cli, folder, routes, sources):
    package = json.loads((folder / "project.json").read_bytes())
    leaked = set(sources) & package["files"].keys()
    assert not leaked, f"export includes replay sources: {leaked}"
    payload = {}
    for name, route in routes.items():
        # Send Rust input and snapshot JSON as strings to preserve 64-bit integers.
        steps = []
        for step in route["steps"][:STEPS]:
            event = step.get("input", {})
            steps.append(dict(input=json.dumps(event), held=json.dumps(held_input(event)), ticks=step.get("ticks", 1)))
        payload[name] = dict(seed=route["seed"], steps=steps)
    web = json.loads(subprocess.check_output(["node", "tools/replay-web.mjs", folder],
                                             input=json.dumps(payload).encode(), timeout=600 * PATIENCE))
    assert set(web) == {"Gl", "BrowserWebGpu"}
    for results in web.values():
        assert results.keys() == routes.keys()
    count = 0
    for name, route in routes.items():
        shown = route["steps"][:STEPS]
        authored = native_preview(cli, {**route, "steps":shown})
        cooked = json.loads(subprocess.check_output([*cli, "test", "--scenario", name, "--target", "web"],
                                                    timeout=180 * PATIENCE))
        assert cooked["assertions"] == sum(len(step.get("expect", {})) for step in route["steps"]) > 0
        assert cooked["cook"]["revision"] == package["revision"] == authored[0]["appliedRevision"]
        for backend, results in web.items():
            frames = [json.loads(snapshot) for snapshot in results[name]]
            assert len(frames) == len(authored) == 1 + len(shown)
            prefix = f"{cli[-1]} {name} {backend}"
            for index, (expected, frame) in enumerate(zip(authored, frames)):
                phase = "entry" if not index else f"step {index - 1}"
                location = f"{prefix} {phase} tick {expected['tick']}"
                assert frame["appliedRevision"] == cooked["snapshot"]["appliedRevision"], location
                if index:
                    assert_route(frame, shown[index - 1], location)
                compare(authored_view(expected), authored_view(frame), location)
                count += 1
            if len(shown) == len(route["steps"]):
                compare(cooked["snapshot"], frames[-1], f"{prefix} cooked final")
        print(name, len(authored), "snapshots per backend passed", flush=True)
    print(f"{cli[-1]}: {count} native MCP to Wasm snapshot comparisons")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("--package", type=Path, help="already extracted web package")
    parser.add_argument("--scenario", help="limit to one registered scenario")
    args = parser.parse_args()
    cli = ["target/debug/rgine", "--project", str(args.project)]
    manifest = tomllib.loads((args.project / "game.toml").read_text(encoding="utf8"))
    routes = {name:json.loads((args.project / path).read_bytes()) for name, path in manifest["tests"].items()
              if args.scenario is None or args.scenario == name}
    if not routes:
        parser.error("no matching scenarios")
    if args.package:
        check(cli, args.package, routes, manifest["tests"].values())
    else:
        with tempfile.TemporaryDirectory(dir="target") as temporary:
            folder = Path(temporary) / "game"
            subprocess.run([*cli, "export", "--development", "--output", folder],
                           check=True, stdout=subprocess.PIPE, timeout=180)
            check(cli, folder, routes, manifest["tests"].values())


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    main()
