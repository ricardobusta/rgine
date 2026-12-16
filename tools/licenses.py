"""Check every Cargo dependency. Optionally collect notices for the browser runtime."""
from pathlib import Path
import json
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = ("MIT", "Apache-2.0", "ISC", "Zlib", "BSD-2-Clause", "BSD-3-Clause",
           "CC0-1.0", "MIT-0", "0BSD", "Unicode-3.0")


def choose(expr):
    # Accept known simple disjunctions only. Review new compound expressions.
    if expr == "(MIT OR Apache-2.0) AND Unicode-3.0":
        return "MIT AND Unicode-3.0"
    choices = (expr or "").replace("/", " OR ").split(" OR ")
    return next((lic for lic in ALLOWED if lic in choices), None)


def inventory(platform=None, all_features=True):
    executable = "cargo" if sys.platform == "win32" else "tools/cargo"
    command = [executable, "metadata", "--locked", "--format-version", "1"]
    metadata = json.loads(subprocess.check_output(command, cwd=ROOT))
    packages = {p["id"]: p for p in metadata["packages"]}
    tree = [executable, "tree", "--locked", "--workspace", "--prefix", "none"]
    if all_features:
        tree.append("--all-features")
    tree.extend(["-p", "rgine-render", "--target", platform] if platform else ["--target", "all"])
    active = set()
    for line in subprocess.check_output(tree, cwd=ROOT, text=True).splitlines():
        match = re.match(r"^([A-Za-z0-9_.+-]+) v([^ ]+)", line.strip())
        if match:
            active.add(tuple(match.groups()))
    for key, p in packages.items():
        if (p["name"], p["version"]) not in active:
            continue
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
    notices = [(ROOT / "LICENSE").read_text()]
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
        if not files and "Apache-2.0" in p["license"].split(" OR "):
            files = [apache]
            policy = "Apache-2.0"
        if not files and policy != "CC0-1.0":
            raise SystemExit(f"Missing notice text for {name} {version}")
        notices.append(f"{name} {version} — {policy}\nhttps://crates.io/crates/{name}/{version}")
        notices.extend(f.read_text(encoding="utf8") for f in files)
    return "\n\n".join(notices)


if __name__ == "__main__":
    inventory()
    if len(sys.argv) == 2:
        Path(sys.argv[1]).write_text(
            inventory("wasm32-unknown-unknown", all_features=False), encoding="utf8"
        )
