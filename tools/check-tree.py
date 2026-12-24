"""Inspect the complete Git index or a prospective first commit, without staging here."""
import argparse
from pathlib import Path, PurePosixPath
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PRIVATE = ROOT / "references" / "private-terms.txt"


def index_files(staged):
    def git(*args):
        return subprocess.check_output(["git", *options, *args], cwd=ROOT)

    options = []
    with tempfile.TemporaryDirectory() as tmp:
        if not staged:
            # Use only the repository's ignore rules, even before git init.
            git("init", "--quiet", "--bare", tmp)
            options = ["--git-dir=" + tmp, "--work-tree=" + str(ROOT),
                       "-c", "core.excludesFile="]
            candidates = git("ls-files", "-z", "--others", "--exclude-standard")
            for name in candidates.split(b"\0"):
                if name:
                    path = ROOT / name.decode()
                    if path.is_symlink() or not path.is_file():
                        raise SystemExit(f"Review non-file candidate {name!r}")
                    yield name.decode(), path.read_bytes()
            return
        if git("rev-parse", "--show-prefix").strip():
            raise SystemExit("Expected a standalone engine repository")
        # Read blobs by object ID so unstaged corrections cannot hide staged data.
        for entry in git("ls-files", "--stage", "-z").split(b"\0"):
            if entry:
                info, name = entry.split(b"\t", 1)
                mode, oid, stage = info.split()
                if stage != b"0" or mode not in (b"100644", b"100755"):
                    raise SystemExit(f"Review unresolved or non-file entry {name!r}")
                yield name.decode(), git("cat-file", "blob", oid.decode())


def archive_files(path):
    with zipfile.ZipFile(path) as archive:
        for info in archive.infolist():
            yield info.filename, archive.read(info)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--staged", action="store_true", help="check the entire current index")
    mode.add_argument("--zip", type=Path, help="check decompressed export entries")
    args = parser.parse_args()
    # Private names must never be recorded in the public checker or its output.
    terms = []
    if PRIVATE.is_file():
        terms = [line.strip().lower().encode() for line in PRIVATE.read_text(encoding="utf8").splitlines()
                 if line.strip() and not line.startswith("#")]
    files = archive_files(args.zip) if args.zip else index_files(args.staged)
    count = 0
    failed = False
    for name, data in files:
        count += 1
        parts = PurePosixPath(name.replace("\\", "/").lower()).parts
        forbidden = {"references", ".rgine", ".toolchain", "target", "__pycache__", ".ds_store",
                     ".git", ".codex", ".."}
        if forbidden.intersection(parts) or any(p.endswith("-rgine") for p in parts):
            print(f"Unexpected local or generated entry at position {count}")
            failed = True
        if ((".claude" in parts and parts[-1] == "settings.local.json") or
                (".claude" in parts and {"projects", "transcripts"}.intersection(parts)) or
                "transcript" in parts[-1]):
            print(f"Unexpected session artifact at position {count}")
            failed = True
        if terms:
            content = data.lower()
            if any(t in name.lower().encode() or t in content for t in terms):
                print(f"Private term in entry {count}, inspect locally before distribution")
                failed = True
    if failed or not count:
        raise SystemExit("Distribution check failed")
    print(f"Checked {count} files against directory rules and {len(terms)} local terms.")


if __name__ == "__main__":
    main()
