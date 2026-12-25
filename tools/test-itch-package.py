#!/usr/bin/env python3
"""Validate an Rgine browser package against the itch.io HTML5 ZIP contract."""

import os
import sys
import zipfile

MAX_FILES = 1000
MAX_PATH_CHARS = 240
MAX_UNCOMPRESSED = 500 * 1024 * 1024
REQUIRED = {
    "index.html",
    "player.js",
    "errors.js",
    "sounds.js",
    "stream.js",
    "decode.js",
    "loading.js",
    "controls.js",
    "ui-scale.js",
    "saves.js",
    "rgine_render.js",
    "rgine_render_bg.wasm",
    "project.json",
    "NOTICES.txt",
}


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: test-itch-package.py <package.zip>")
    package = sys.argv[1]
    with zipfile.ZipFile(package) as archive:
        bad_file = archive.testzip()
        if bad_file:
            raise SystemExit(f"CRC check failed for {bad_file}")
        entries = [entry for entry in archive.infolist() if not entry.is_dir()]
        names = {entry.filename for entry in entries}
        missing = REQUIRED - names
        if missing:
            raise SystemExit(f"missing required package files: {', '.join(sorted(missing))}")
        if len(entries) > MAX_FILES:
            raise SystemExit(f"package has {len(entries)} files; maximum is {MAX_FILES}")
        total = 0
        for entry in entries:
            path = entry.filename
            if len(path) > MAX_PATH_CHARS:
                raise SystemExit(f"path exceeds {MAX_PATH_CHARS} characters: {path}")
            if path.startswith(("/", "\\")) or any(part in ("", ".", "..") for part in path.split("/")):
                raise SystemExit(f"path is not relative and normalized: {path}")
            if "\\" in path or os.path.isabs(path):
                raise SystemExit(f"path is not portable: {path}")
            if entry.external_attr >> 28 == 0xA:
                raise SystemExit(f"symlink is not allowed in package: {path}")
            total += entry.file_size
        if total > MAX_UNCOMPRESSED:
            raise SystemExit(f"package expands to {total} bytes; maximum is {MAX_UNCOMPRESSED}")
    print(f"itch HTML5 ZIP passed: {len(entries)} files, {total} expanded bytes")


if __name__ == "__main__":
    main()
