"""Check portable cooking, cache invalidation and regeneration using isolated sources."""

import io
import json
from pathlib import Path
import shutil
import struct
import subprocess
from tempfile import TemporaryDirectory
import wave
import zipfile
import zlib


def command(root, *args, error=None):
    run = subprocess.run(["target/debug/rgine", "--project", str(root), *args],
                         capture_output=True, text=True)
    if error is not None:
        assert run.returncode and error in run.stderr, run
        return
    assert run.returncode == 0, run.stderr
    return json.loads(run.stdout)


def png_chunk(name, data):
    return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))


def fixture(root):
    root.mkdir()
    (root / "game.toml").write_text("""version = 1
name = "Media contracts"
description = "Portable media cook fixture"
entry = "stage"
actions = ["play"]
[tests]
cue = "cue.json"
[scenes]
stage = "stage.json"
[assets]
sheet = { path = "sheet.png", dependencies = ["palette"] }
palette = { path = "palette.txt" }
tone = { path = "tone.wav" }
unused = { path = "unused.wav" }
[cook.web]
png_compression = "balanced"
png_max_edge = 4
wav_mono = true
wav_max_hz = 8000
wav_bits = 8
[cook.android]
png_compression = "balanced"
png_max_edge = 4
wav_mono = true
wav_max_hz = 8000
wav_bits = 8
""")
    (root / "stage.json").write_text(json.dumps(dict(
        version=1, id="stage", script="stage.rhai", streamed=["tone"], atlas="sheet")))
    (root / "stage.rhai").write_text(
        'fn update(s,e){ let cue = if "play" in e.input.actions { "tone" } else { () };'
        ' #{ state:#{}, sprites:[[4,0,4,4,0,0]], sound:cue } }')
    (root / "cue.json").write_text(json.dumps(dict(seed=1, steps=[
        dict(expect={"/assets/live":2}),
        dict(input=dict(actions=["play"]),expect={"/assets/live":3,"/sound":"tone"}),
        dict(expect={"/assets/live":2,"/sound":None}),
    ])))
    (root / "palette.txt").write_text("first palette")
    (root / "unused.wav").write_bytes(b"unused assets must never reach a converter")
    header = struct.pack(">2I5B", 8, 4, 8, 6, 0, 0, 0)
    pixels = (b"\x00" + b"\x19\x80\x40\xff" * 8) * 4
    (root / "sheet.png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header) +
        png_chunk(b"IDAT", zlib.compress(pixels)) + png_chunk(b"IEND", b""))
    with wave.open(str(root / "tone.wav"), "wb") as stream:
        stream.setparams((2, 2, 16000, 0, "NONE", "NONE"))
        stream.writeframes(struct.pack("<12h", 512, 0, 512, 0, -512, 0, -512, 0, 0, 0, 0, 0))


def cook(root, target="web", expected=(0, 2)):
    report = command(root, "cook", "--target", target)
    assert (report["hits"], report["misses"]) == expected, report
    path = Path(report["index"])
    assert path.parent == (root / ".rgine/cache").resolve()
    index = json.loads(path.read_bytes())
    assert index["target"] == report["target"] == target
    assert "unused.wav" not in index["files"]
    blobs = {name: (path.parent / (digest + ".blob")).read_bytes()
             for name, digest in index["files"].items()}
    assert b"[cook" not in blobs["game.toml"]
    assert "cue.json" not in blobs
    assert report["bootstrapBytes"] == sum(len(data) for name,data in blobs.items() if name != "tone.wav")
    return report, index, blobs


def test(root):
    fixture(root)
    originals = {p.name: p.read_bytes() for p in root.iterdir()}
    report, index, files = cook(root)
    assert "/.rgine/" in (root / ".gitignore").read_text().splitlines()
    assert struct.unpack(">II", files["sheet.png"][16:24]) == (4, 2)
    with wave.open(io.BytesIO(files["tone.wav"])) as sound:
        assert sound.getparams()[:4] == (1, 1, 8000, 3)
        assert sound.readframes(3) == bytes([129, 127, 128])
    # Reading the cooked project must still allow the original sprite coordinates.
    player = root.parent / "player"
    player.mkdir()
    for name, data in files.items():
        (player / name).write_bytes(data)
    command(player, "validate")
    assert cook(root, expected=(2, 0))[1] == index
    replay = command(root, "test", "--scenario", "cue", "--target", "web")
    assert replay["assertions"] == 5 and replay["cook"]["bundle"] == report["bundle"]
    assert replay["bundleReads"] == {"bytes":sum(map(len,files.values())), "count":len(files)}
    stream = replay["bundleStreaming"]
    assert stream["readBatches"] == 2 and stream["readFiles"] == 3
    assert stream["readBytes"] == sum(len(files[name]) for name in ["tone.wav","palette.txt","sheet.png"])
    assert stream["decodeBatches"] == stream["decodedFiles"] == 1
    assert stream["decodedBytes"] == 4 * 2 * 4
    assert stream["peakStagingBytes"] == len(files["sheet.png"]) + len(files["palette.txt"]) + 32
    assert stream["stagingBytes"] == 0 and not stream["pending"]
    assert stream["readMicros"] >= 0 and stream["decodeMicros"] >= 0
    android, other, same_files = cook(root, "android")
    assert android["bundle"] != report["bundle"] and other != index and files == same_files
    for target in ["windows", "linux", "macos", "ios"]:
        _, _, native = cook(root, target, (0, 0))
        for name in ["sheet.png", "tone.wav"]:
            assert native[name] == originals[name]
    # A corrupt blob and a corrupt lookup record must both self-heal.
    cache = root / ".rgine/cache"
    (cache / (index["files"]["sheet.png"] + ".blob")).write_bytes(b"broken")
    assert cook(root, expected=(1, 1))[2] == files
    (cache / (index["variants"]["tone.wav"]["key"] + ".key")).write_bytes(b"bad")
    assert cook(root, expected=(1, 1))[2] == files
    manifest = root / "game.toml"
    manifest.write_bytes(originals["game.toml"].replace(b"wav_bits = 8", b"wav_bits = 16", 1))
    _, updated, changed = cook(root, expected=(1, 1))
    assert updated["variants"]["sheet.png"] == index["variants"]["sheet.png"]
    assert changed["tone.wav"] != files["tone.wav"]
    manifest.write_bytes(originals["game.toml"])
    (root / "palette.txt").write_text("new palette")
    _, updated, _ = cook(root, expected=(1, 1))
    assert updated["variants"]["sheet.png"]["key"] != index["variants"]["sheet.png"]["key"]
    (root / "palette.txt").write_bytes(originals["palette.txt"])
    (root / "tone.wav").write_bytes(originals["tone.wav"][:-1] + b"\x7f")
    assert cook(root, expected=(1, 1))[2]["tone.wav"] != files["tone.wav"]
    (root / "tone.wav").write_bytes(b"invalid wave")
    command(root, "cook", error="tone.wav")
    (root / "tone.wav").write_bytes(originals["tone.wav"])
    for bad, message in [(b"wav_bits = 12", "wav_bits"), (b"png_max_edge = 0", "png_max_edge"),
                         (b"wav_max_hz = 1", "wav_max_hz"), (b"unknown = true", "unknown field")]:
        manifest.write_bytes(originals["game.toml"].replace(b"wav_bits = 8", bad, 1))
        command(root, "validate", error=message)
    manifest.write_bytes(originals["game.toml"])
    # A fresh copy contains authored files alone. Neither absolute paths nor cache history matter.
    clean = root.parent / "clean"
    clean.mkdir()
    for name, data in originals.items():
        assert (root / name).read_bytes() == data
        (clean / name).write_bytes(data)
    assert cook(clean)[1:] == (index, files)
    if Path("target/web-host/rgine_render_bg.wasm").exists():
        packages = []
        for path in [root, clean]:
            if path == clean:
                shutil.rmtree(clean / ".rgine")
            result = command(path, "export", "--development", "--itch")
            assert result["cook"]["bundle"] == report["bundle"]
            packages.append(Path(result["path"]).read_bytes())
        assert packages[0] == packages[1]
        with zipfile.ZipFile(io.BytesIO(packages[0])) as package:
            names = json.loads(package.read("project.json"))["files"]
            assert names == index["files"]
            assert all(package.read(names[name]) == data for name, data in files.items())
            assert all(variant["source"] not in package.namelist()
                       for variant in index["variants"].values() if variant["settings"]["type"] != "copy")
        print("Cold and warm exports match byte for byte.")
    print("Cook targets, WAV conversion, atlas coordinates, cache recovery and invalidation passed.")


with TemporaryDirectory() as folder:
    test(Path(folder) / "project")
