"""Discover, build and launch local Rgine artifacts."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import mimetypes
import os
from pathlib import Path
import platform
import shutil
import struct
import subprocess
from urllib.parse import unquote, urlsplit
from uuid import uuid4
from zipfile import BadZipFile, ZipFile


ENGINE = Path(__file__).resolve().parents[1]
MAX_INDEX = 8 * 1024 * 1024
WEB_FILES = {"index.html", "project.json", "player.js", "rgine_render_bg.wasm"}
TARGET_LABELS = {
    "web-static": "Web", "itch-html5-zip": "itch.io ZIP", "macos": "macOS",
    "linux": "Linux", "windows": "Windows", "android": "Android", "ios": "iOS Simulator",
}
NATIVE_LAYOUTS = {
    "ios": ("Resources/project.json", "rgine-player"),
    "macos": ("Contents/Resources/project.json", "Contents/MacOS/rgine-player"),
    "linux": ("share/rgine/project.json", "bin/rgine-player"),
    "windows": ("share/rgine/project.json", "bin/rgine-player.exe"),
}


def default_cli():
    executable = "rgine.exe" if os.name == "nt" else "rgine"
    debug = ENGINE / "target/debug" / executable
    release = ENGINE / "target/release" / executable
    return release if not debug.is_file() and release.is_file() else debug


def invoke(cli, project, *args, override=False):
    command = [str(cli), "--project", str(project)]
    if override:
        command.append("--allow-engine-override")
    result = subprocess.run([*command, *args], text=True, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.strip() or f"Rgine exited with status {result.returncode}")
    return json.loads(result.stdout)


def plain_file(path):
    return path.is_file() and path.resolve() == path


def flat_name(name):
    return bool(name and not name.startswith(".") and "/" not in name and "\\" not in name)


def read_index(stream):
    data = stream.read(MAX_INDEX + 1)
    if len(data) > MAX_INDEX:
        raise ValueError("build manifest exceeds 8 MiB")
    index = json.loads(data)
    if (not isinstance(index, dict) or not isinstance(index.get("files"), dict)
            or not isinstance(index.get("revision"), str)
            or index.get("buildProfile") not in {"release", "development"}):
        raise ValueError("invalid Rgine build manifest")
    return index


def inspect_artifact(path):
    if path.is_file() and path.suffix.lower() == ".zip":
        with ZipFile(path) as archive:
            names = archive.namelist()
            if not (len(names) == len(set(names)) <= 1000 and all(map(flat_name, names))
                    and WEB_FILES.issubset(names)):
                return None
            with archive.open("project.json") as stream:
                return "itch-html5-zip", read_index(stream), None
    if not path.is_dir():
        return None
    if all(plain_file(path / name) for name in WEB_FILES):
        with (path / "project.json").open("rb") as stream:
            return "web-static", read_index(stream), None
    for target, (manifest, executable) in NATIVE_LAYOUTS.items():
        index_path, entrypoint = path / manifest, path / executable
        if not (plain_file(index_path) and plain_file(entrypoint)):
            continue
        with index_path.open("rb") as stream:
            index = read_index(stream)
        if index.get("target") == target:
            return target, index, entrypoint
    return None


def mac_architectures(executable):
    with executable.open("rb") as stream:
        magic = stream.read(4)
        simple = {b"\xcf\xfa\xed\xfe": "<", b"\xfe\xed\xfa\xcf": ">"}
        fat = {b"\xca\xfe\xba\xbe": (">", 20), b"\xbe\xba\xfe\xca": ("<", 20),
               b"\xca\xfe\xba\xbf": (">", 32), b"\xbf\xba\xfe\xca": ("<", 32)}
        if magic in simple:
            return {struct.unpack(simple[magic] + "I", stream.read(4))[0]}
        if magic not in fat:
            return set()
        order, record = fat[magic]
        count = struct.unpack(order + "I", stream.read(4))[0]
        if not 1 <= count <= 64:
            return set()
        return {struct.unpack_from(order + "I", stream.read(record))[0] for _ in range(count)}


def compatibility(target, index, entrypoint):
    if target in {"web-static", "itch-html5-zip"}:
        return True, ""
    if target == "ios":
        return False, "Install with xcrun simctl on macOS"
    current = {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}.get(platform.system())
    if target != current:
        return False, "Different operating system"
    machine = platform.machine().lower()
    machine = {"amd64": "x86_64", "arm64": "aarch64"}.get(machine, machine)
    if target == "macos":
        cpu = {"x86_64": 0x01000007, "aarch64": 0x0100000C}.get(machine)
        try:
            supported = cpu in mac_architectures(entrypoint)
        except (OSError, struct.error):
            supported = False
    else:
        supported = index.get("targetArch") == machine
    if not supported:
        return False, "Unsupported executable architecture"
    if os.name != "nt" and not os.access(entrypoint, os.X_OK):
        return False, "Executable permission is missing"
    return True, ""


def discover(project, revision):
    root = project / ".rgine/builds"
    if not root.is_dir() or root.resolve() != root:
        return []
    artifacts = []

    def visit(path, grouped=False):
        if path.name.startswith(".") or path.is_symlink():
            return
        try:
            artifact = inspect_artifact(path)
        except (OSError, ValueError, BadZipFile, KeyError, RuntimeError):
            return
        if artifact is None:
            if not grouped and path.is_dir():
                for child in path.iterdir():
                    visit(child, grouped=True)
            return
        target, index, entrypoint = artifact
        compatible, reason = compatibility(target, index, entrypoint)
        artifacts.append({
            "id": path.relative_to(root).as_posix(), "path": str(path), "target": target,
            "profile": index.get("buildProfileName"), "mode": index["buildProfile"],
            "inspector": index.get("sceneInspector") is True,
            "revision": index["revision"], "current": index["revision"] == revision,
            "compatible": compatible, "reason": reason,
            "entrypoint": str(entrypoint) if entrypoint else None,
            "modified": path.stat().st_mtime_ns,
        })

    for child in root.iterdir():
        visit(child)
    return sorted(artifacts, key=lambda item: (-item["modified"], item["id"]))


def catalog(cli, project, override=False):
    report = invoke(cli, project, "build-profiles", override=override)
    report["artifacts"] = discover(project, report["revision"])
    return report


def build_project(cli, project, profile, target, mode, harden, encrypt, override, inspector=False):
    if profile:
        options = ("--target", target) if target else ()
        return invoke(cli, project, "build", "--profile", profile, *options, override=override)
    extension = {"macos": ".app", "ios": ".app", "itch-html5-zip": ".zip"}.get(target, "")
    output = project / ".rgine/builds" / f"custom-{target}-{uuid4().hex[:12]}{extension}"
    web = target in {"web-static", "itch-html5-zip"}
    options = ["export", "--target", "web" if web else target, "--output", str(output)]
    if mode == "development":
        options.append("--development")
    if target == "itch-html5-zip":
        options.append("--itch")
    if harden:
        options.append("--harden")
    if encrypt:
        options.append("--encrypt-assets")
    if inspector:
        options.append("--inspector")
    return invoke(cli, project, *options, override=override)


@contextmanager
def web_payload(artifact, name):
    path = Path(artifact["path"])
    if not flat_name(name) or path.resolve() != path:
        raise FileNotFoundError(name)
    if artifact["target"] == "itch-html5-zip":
        with ZipFile(path) as archive:
            info = archive.getinfo(name)
            with archive.open(info) as stream:
                yield stream, info.file_size
    else:
        payload = path / name
        if not plain_file(payload):
            raise FileNotFoundError(name)
        with payload.open("rb") as stream:
            yield stream, os.fstat(stream.fileno()).st_size


def web_server(artifact):
    if artifact["target"] not in {"web-static", "itch-html5-zip"}:
        raise ValueError("select a web build")

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def send_payload(self, body):
            if self.headers.get("Host") != f"127.0.0.1:{self.server.server_port}":
                self.send_error(403)
                return
            name = unquote(urlsplit(self.path).path).removeprefix("/") or "index.html"
            try:
                with web_payload(artifact, name) as (stream, size):
                    mime = ("application/wasm" if name.endswith(".wasm")
                            else mimetypes.guess_type(name)[0] or "application/octet-stream")
                    self.send_response(200)
                    self.send_header("Content-Type", mime)
                    self.send_header("Content-Length", str(size))
                    self.send_header("X-Content-Type-Options", "nosniff")
                    self.end_headers()
                    if body:
                        shutil.copyfileobj(stream, self.wfile)
            except (FileNotFoundError, KeyError, BadZipFile):
                self.send_error(404)
            except ConnectionError:
                pass

        def do_GET(self):
            self.send_payload(True)

        def do_HEAD(self):
            self.send_payload(False)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    return server, f"http://127.0.0.1:{server.server_port}/"


def launch_native(artifact):
    if not artifact["compatible"] or not artifact["entrypoint"]:
        raise ValueError(artifact["reason"] or "select a native build")
    path = Path(artifact["entrypoint"])
    if not plain_file(path):
        raise ValueError("the built executable is missing")
    return subprocess.Popen([path], cwd=artifact["path"])
