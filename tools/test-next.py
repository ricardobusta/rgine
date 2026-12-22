"""Run work-in-progress acceptance tests without masking failures or allowing empty selections."""
import argparse
import os
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
CASES = ROOT / "tools/acceptance"
LANES = ("pending", "quick", "native", "native-macos", "native-linux", "native-windows", "native-ios", "native-ios-sim", "native-android", "migration", "web", "gpu", "model-tools")


def flatten(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from flatten(item)
        else:
            yield item


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", nargs="?", help="one exact name from --list")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--list", action="store_true")
    group.add_argument("--lane", choices=LANES)
    group.add_argument("--all", action="store_true", help="include unfinished cases and return nonzero on any failure")
    args = parser.parse_args()
    if args.case and (args.lane or args.list or args.all):
        parser.error("use one selector at a time")
    os.chdir(ROOT)
    loader = unittest.TestLoader()
    suite = loader.discover(str(CASES))
    if loader.errors:
        raise SystemExit("\n".join(loader.errors))
    tests = {}
    for test in flatten(suite):
        name = test.id().split(".")[-1].removeprefix("test_")
        if name in tests:
            raise SystemExit(f"duplicate case {name}")
        tests[name] = test
    assignments = {}
    for line in (CASES / "cases.txt").read_text().splitlines():
        if line and not line.startswith("#"):
            lane, name = line.split()
            if lane not in LANES or name in assignments:
                raise SystemExit(f"invalid assignment {line}")
            assignments[name] = lane
    if tests.keys() != assignments.keys() or assignments.get("harness") != "quick":
        raise SystemExit(f"review case inventory and control: {tests.keys() ^ assignments.keys()}")
    if args.list:
        for name in sorted(tests):
            print(f"{assignments[name]:10} {name}")
        return
    if args.case:
        if args.case not in tests:
            parser.error("unknown case, see --list")
        names = [args.case]
    elif args.all:
        names = list(tests)
    else:
        lane = args.lane or "pending"
        names = [name for name in tests if assignments[name] == lane]
        if not names and lane in ("native", "migration", "web"):
            print(f"No additional acceptance cases assigned to {lane}")
            return
    if not names:
        parser.error("empty selection")
    names = ["harness", *(name for name in names if name != "harness")]
    build = ["tools/cargo", "build", "--locked", "-p", "rgine"]
    subprocess.run((["bash"] if os.name == "nt" else []) + build, check=True)
    outcome = unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite(tests[name] for name in names))
    if not outcome.wasSuccessful() or outcome.skipped or outcome.expectedFailures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
