"""Run the shared workloads in every engine and write one JSON report.

Usage: run.py [--render] [--rounds N] [--output FILE]

Build the programs first (see README.md). Each program runs twice, with few and
with many frames. The difference of processor time divided by the extra frames
is the cost of one frame, without startup. The runs of the engines alternate, so
that a busy moment of the computer does not hit only one of them.
"""
from pathlib import Path
import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# Scene, objects, warmup and frames of the short and long run. The boxes of
# `physics` fall and settle during the measured frames.
WORK = [
    ("empty", 0, 120, 600),
    ("moving", 256, 120, 600),
    ("native", 256, 120, 600),
    ("moving", 640, 120, 600),
    ("moving", 4096, 120, 600),
    ("physics", 512, 10, 290),
    ("physics", 2000, 10, 290),
    ("crowd", 8192, 120, 600),
]


BUILT = set()


def rgine(folder, scene, count, warmup, frames, render):
    # Compiled modules stay for the next run.
    native = scene == "native"
    project = (HERE / "rgine/.build" if native else Path(folder)) / f"{scene}-{count}"
    subprocess.run([sys.executable, HERE / "rgine/generate.py", scene, str(count), "100000", project], check=True)
    program = [ROOT / "target/release/rgine", "--allow-engine-override", "--project", project]
    if native and project not in BUILT:
        subprocess.run([*program, "modules", "build", "--release"], check=True, stdout=2)
        BUILT.add(project)
    command = [*program, "profile", "--scenario", "work",
               "--warmup", str(warmup), "--frames", str(frames)]
    return command + ["--render"] * render


def other(name):
    def command(_, scene, count, warmup, frames, render):
        program = HERE / name / "target/release" / f"bench-{name}"
        return [program, scene, str(count), str(warmup), str(frames)] + ["--render"] * render
    return command


ENGINES = {"rgine": rgine, "bevy": other("bevy"), "fyrox": other("fyrox")}


def run(command):
    """Output, wall and processor seconds, and peak memory in MiB."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter()
        process = subprocess.Popen([str(part) for part in command], stdout=out, stderr=err)
        _, status, usage = os.wait4(process.pid, 0)
        wall = time.perf_counter() - start
        process.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        text, errors = out.read().decode(), err.read().decode()
    if process.returncode:
        return {"error": (errors or text).strip().splitlines()[-1]}
    # macOS counts bytes, Linux counts KiB.
    memory = usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 2**10)
    return {"text": text, "wall": wall, "cpu": usage.ru_utime + usage.ru_stime, "memory": memory}


def details(engine, text):
    if engine == "rgine":
        report = json.loads(text)
        found = {"updateUs": report["cpuUpdateUs"]["median"]}
        if report["renderAvailable"]:
            found["submitUs"] = report["cpuRenderSubmitUs"]["median"]
            found["gpuMs"] = (report["gpuMs"] or {}).get("median")
            found["adapter"] = report["adapter"]
        return found
    report = json.loads(next(line for line in text.splitlines() if line.startswith("{")))
    return {"frameUs": report["frameUs"]["median"], "gpuMs": report.get("gpuMs")}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--render", action="store_true")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--output", type=Path)
    options = parser.parse_args()
    samples = {}
    with tempfile.TemporaryDirectory() as folder:
        for _ in range(options.rounds):
            for scene, count, warmup, frames in WORK:
                for engine, command in ENGINES.items():
                    only = scene in ("crowd", "native")
                    if only and engine != "rgine" or scene == "crowd" and not options.render:
                        continue
                    key = (scene, count, engine)
                    if "error" in samples.get(key, [{}])[-1]:
                        continue
                    short = run(command(folder, scene, count, warmup, 1, options.render))
                    long = run(command(folder, scene, count, warmup, frames + 1, options.render))
                    if "error" in long or "error" in short:
                        samples[key] = [{"error": long.get("error") or short["error"]}]
                        continue
                    samples.setdefault(key, []).append({
                        "cpuMsPerFrame": (long["cpu"] - short["cpu"]) * 1000 / frames,
                        "wallMsPerFrame": (long["wall"] - short["wall"]) * 1000 / frames,
                        "peakMiB": long["memory"],
                        **details(engine, long["text"]),
                    })
    results = []
    for (scene, count, engine), rounds in samples.items():
        entry = {"scene": scene, "count": count, "engine": engine}
        for field in rounds[0]:
            values = [one[field] for one in rounds]
            numeric = all(isinstance(value, (int, float)) for value in values)
            entry[field] = round(statistics.median(values), 4) if numeric else values[0]
        if "cpuMsPerFrame" in entry:
            entry["cpuSpread"] = [round(pick(one["cpuMsPerFrame"] for one in rounds), 4) for pick in (min, max)]
        results.append(entry)
        print(json.dumps(entry), flush=True)
    report = {"system": platform.platform(), "processors": os.cpu_count(), "render": options.render,
              "rounds": options.rounds, "load": os.getloadavg(), "results": results}
    if options.output:
        options.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
