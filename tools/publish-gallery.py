#!/usr/bin/env python3
"""Build the Rgine Gallery as a static site for GitHub Pages.

The site goes to the ignored target/pages/site, with the home page from the
repository root. Only --publish replaces the versioned build in play/. This tool never commits or pushes.
"""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target/pages"
GAME = "samples/gallery"
# Pages rejects larger files in a push and larger sites in a deployment.
MAX_FILE = 100 * 1024 * 1024
MAX_SITE = 1024 * 1024 * 1024

def run(*args):
    print("+", " ".join(map(str, args)), flush=True)
    subprocess.run(list(map(str, args)), cwd=ROOT, check=True)


def output(*args):
    return subprocess.check_output(list(map(str, args)), cwd=ROOT)


def web_features(project):
    """Name the player that build-web must produce for the scenes of a project."""
    manifest = tomllib.loads((project / "game.toml").read_text(encoding="utf8"))
    dimensions = set()
    for path in manifest["scenes"].values():
        scene = json.loads((project / path).read_text(encoding="utf8"))
        if scene.get("physics"):
            dimensions.add(scene["physics"]["dimension"])
    return ",".join(f"physics-{dimension}" for dimension in sorted(dimensions))


def check_limits(site):
    sizes = {path: path.stat().st_size for path in site.rglob("*") if path.is_file()}
    large = [path.name for path, size in sizes.items() if size >= MAX_FILE]
    if large or sum(sizes.values()) >= MAX_SITE:
        raise SystemExit(f"The site exceeds the GitHub Pages limits: {large or sum(sizes.values())}")
    return len(sizes), sum(sizes.values())


def build():
    if output("git", "status", "--porcelain=v1", "--untracked-files=all"):
        raise SystemExit("Commit or set aside the changes in this checkout first, "
                         "so the version label names the exact source")
    # Pin a copy of the committed sample. The engine cannot commit a lock on itself.
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    with tarfile.open(fileobj=io.BytesIO(output("git", "archive", "HEAD", GAME))) as archive:
        archive.extractall(WORK, filter="data")
    project = WORK / GAME
    run("tools/cargo", "build", "--locked", "-p", "rgine")
    features = web_features(project)
    run("tools/build-web", *([features] if features else []))
    cli = [ROOT / "target/debug/rgine", "--project", project]
    run(*cli, "link")
    site = WORK / "site"
    # Keep the symbols of earlier builds: players can still report their errors.
    run(*cli, "export", "--version-label", "--output", site / "play",
        "--symbols", ROOT / "target/pages-symbols")
    # The empty .nojekyll makes Pages serve the repository files as they are.
    for name in ("index.html", ".nojekyll"):
        shutil.copyfile(ROOT / name, site / name)
    shutil.copytree(ROOT / "site", site / "site")
    return site


def publish(site):
    shutil.rmtree(ROOT / "play", ignore_errors=True)
    shutil.copytree(site / "play", ROOT / "play")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--publish", action="store_true",
                        help="replace the versioned build in play/")
    args = parser.parse_args()
    os.chdir(ROOT)
    site = build()
    files, size = check_limits(site)
    label = json.loads((site / "play/project.json").read_text(encoding="utf8"))["versionLabel"]
    print(f"{label}: {files} files, {size / 1e6:.1f} MB in {site.relative_to(ROOT)}")
    if args.publish:
        publish(site)
        print("Updated play/. Review it, then commit and push to publish.")


if __name__ == "__main__":
    main()
