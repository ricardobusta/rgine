"""Check every Cargo dependency. Optionally collect notices for the browser runtime."""
from pathlib import Path
import json
import os
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = ("MIT", "Apache-2.0", "ISC", "Zlib", "BSD-2-Clause", "BSD-3-Clause",
           "CC0-1.0", "MIT-0", "0BSD", "Unicode-3.0")


def alternatives(expr):
    # Older manifests separate alternatives with a slash.
    return [lic.strip() for lic in (expr or "").replace("/", " OR ").split(" OR ")]


def choose(expr):
    # Accept known simple disjunctions only. Review new compound expressions.
    if expr == "(MIT OR Apache-2.0) AND Unicode-3.0":
        return "MIT AND Unicode-3.0"
    if expr in ("Apache-2.0 AND ISC", "Apache-2.0 AND MIT"):
        return expr
    choices = alternatives(expr)
    return next((lic for lic in ALLOWED if lic in choices), None)


def inventory(platform=None, features=""):
    executable = "cargo" if sys.platform == "win32" else "tools/cargo"
    # The player of a game with native modules has a workspace of its own.
    game = os.environ.get("RGINE_GAME_MODULES") if platform else None
    workspace = ["--manifest-path", str(Path(game) / "Cargo.toml")] if game else []
    command = [executable, "metadata", "--locked", "--all-features", "--format-version", "1",
               *workspace]
    metadata = json.loads(subprocess.check_output(command, cwd=ROOT))
    packages = {p["id"]: p for p in metadata["packages"]}
    tree = [executable, "tree", "--locked", "--prefix", "none", *workspace]
    if platform:
        tree.extend(["-p", "rgine-game-player" if game else "rgine-render", "--target", platform,
                     "--edges", "normal", "--features", features])
    else:
        tree.extend(["--workspace", "--all-features", "--target", "all"])
    active = set()
    for line in subprocess.check_output(tree, cwd=ROOT, text=True).splitlines():
        match = re.match(r"^([A-Za-z0-9_.+-]+) v([^ ]+)", line.strip())
        if match:
            active.add(tuple(match.groups()))
    for key, p in packages.items():
        if (p["name"], p["version"]) not in active:
            continue
        if game and not p["source"]:
            continue  # The owner of the game licenses its own crates.
        policy = choose(p["license"])
        if not policy:
            raise SystemExit(f'License review required for {p["name"]} {p["version"]}: {p["license"]}')
        p["selected"] = policy
    print(f'License metadata checked for {len(active)} active packages ({platform or "all targets"}).')
    if not platform:
        return
    # Only normal dependencies reachable from the player belong in the browser inventory.
    seen = {k for k in packages if (packages[k]["name"], packages[k]["version"]) in active}
    apache = next(Path(p["manifest_path"]).parent / "LICENSE-APACHE"
                  for p in packages.values() if p["name"] == "serde")
    mit = (ROOT / "LICENSE").read_text()
    notices = [mit]
    notices.append("Noto Sans Regular and Noto Sans Symbols — SIL Open Font License 1.1\n"
                   "Copyright 2022 The Noto Project Authors\n"
                   "https://github.com/notofonts/notofonts.github.io\n"
                   "https://github.com/notofonts/symbols")
    if platform != "wasm32-unknown-unknown":
        # Games in Arabic or Japanese carry these, whole or in part.
        notices.append("Noto Sans Arabic — SIL Open Font License 1.1\n"
                       "Copyright 2022 The Noto Project Authors\n"
                       "https://github.com/notofonts/arabic")
        notices.append("Noto Sans JP — SIL Open Font License 1.1\n"
                       "Copyright 2014-2021 Adobe (http://www.adobe.com/)\n"
                       "https://github.com/notofonts/noto-cjk")
    notices.append((ROOT / "assets/fonts/OFL.txt").read_text(encoding="utf8"))
    rhai = ROOT / "vendor/rhai"
    notices.append("Rhai 1.27.0 (MIT OR Apache-2.0)")
    notices.extend((rhai / name).read_text(encoding="utf8")
                   for name in ("LICENSE-MIT.txt", "LICENSE-APACHE.txt"))
    for key in sorted(seen, key=lambda k: (packages[k]["name"], packages[k]["version"])):
        p = packages[key]
        if not p["source"]:
            continue
        name, version = p["name"], p["version"]
        directory = Path(p["manifest_path"]).parent
        files = sorted(f for f in directory.iterdir() if f.is_file()
                       and f.name.lower().startswith(("license", "licence", "notice", "copyright")))
        policy = p["selected"]
        if not files and "Apache-2.0" in alternatives(p["license"]):
            files = [apache]
            policy = "Apache-2.0"
        # These projects declare MIT in their registry manifests, but omit the
        # license file from the archives.
        repository = (p["repository"] or "").split("github.com/")[-1]
        holders = f"Copyright (c) {', '.join(p['authors']) or 'the objc2 authors'}"
        if repository == "DioxusLabs/taffy":
            holders = "Copyright (c) 2018 Visly Inc.\nCopyright (c) 2026 Taffy Authors"
        legacy_mit = (repository.startswith("SSheldon/")
                      or repository in ("madsmtm/objc2", "DioxusLabs/taffy"))
        if not files and policy != "CC0-1.0" and not (legacy_mit and policy == "MIT"):
            raise SystemExit(f"Missing notice text for {name} {version}")
        notices.append(f"{name} {version} — {policy}\nhttps://crates.io/crates/{name}/{version}")
        if not files and legacy_mit:
            notices.append(mit.replace("Copyright (c) 2026 Rgine contributors", holders))
        notices.extend(f.read_text(encoding="utf8") for f in files)
        if name == "gilrs":
            notices.append("SDL_GameControllerDB — Zlib\nhttps://github.com/mdqinc/SDL_GameControllerDB")
            notices.append((directory / "SDL_GameControllerDB/LICENSE").read_text(encoding="utf8"))
    return "\n\n".join(notices)


if __name__ == "__main__":
    inventory()
    if len(sys.argv) >= 2:
        Path(sys.argv[1]).write_text(
            inventory(sys.argv[3] if len(sys.argv) > 3 else "wasm32-unknown-unknown",
                      features=sys.argv[2] if len(sys.argv) > 2 else ""), encoding="utf8"
        )
