"""Draw small RGBA pixel sheets and write scenes with the standard library."""
import json
import math
from pathlib import Path
import random
import struct
import zlib

ARCADE = Path(__file__).resolve().parents[1]
NIGHT = "202039"
CREAM = "fff2bc"
GOLD = "ffbc4a"


def rgb(code):
    return code if isinstance(code, tuple) else tuple(bytes.fromhex(code))


def mix(a, b, t):
    return tuple(round(p + (q - p) * t) for p, q in zip(rgb(a), rgb(b)))


class Sheet:
    """`area` moves the origin and clips, so that one drawing cannot touch another."""

    def __init__(self, width, height, seed=1):
        self.width, self.height = width, height
        self.pixels = bytearray(width * height * 4)
        self.rng = random.Random(seed)
        self.area(0, 0, width, height)

    def area(self, x, y, w, h):
        self.x, self.y, self.w, self.h = x, y, w, h
        return self

    def rect(self, x, y, w, h, color):
        a, b = max(x, 0), min(x + w, self.w)
        if a >= b:
            return
        data = (bytes(rgb(color)) + b"\xff") * (b - a)
        for row in range(max(y, 0), min(y + h, self.h)):
            at = 4 * ((self.y + row) * self.width + self.x + a)
            self.pixels[at:at + len(data)] = data

    def dot(self, x, y, color):
        if 0 <= x < self.w and 0 <= y < self.h:
            at = 4 * ((self.y + y) * self.width + self.x + x)
            self.pixels[at:at + 4] = bytes(rgb(color)) + b"\xff"

    def get(self, x, y):
        at = 4 * ((self.y + y) * self.width + self.x + x)
        return tuple(self.pixels[at:at + 4])

    def oval(self, x, y, w, h, color):
        for j in range(-h, h + 1):
            i = int(w * math.sqrt(1 - (j / (h + .35)) ** 2))
            self.rect(x - i, y + j, 2 * i + 1, 1, color)

    def poly(self, points, color):
        """Fill a polygon by its centre lines."""
        ys = [p[1] for p in points]
        for y in range(max(0, math.floor(min(ys))), min(self.h, math.ceil(max(ys)) + 1)):
            cuts = []
            for (x0, y0), (x1, y1) in zip(points, points[1:] + points[:1]):
                if (y0 <= y + .5) != (y1 <= y + .5):
                    cuts.append(x0 + (y + .5 - y0) * (x1 - x0) / (y1 - y0))
            cuts.sort()
            for a, b in zip(cuts[::2], cuts[1::2]):
                self.rect(round(a), y, max(1, round(b) - round(a)), 1, color)

    def speckle(self, x, y, w, h, colors, count, size=(1, 1)):
        for _ in range(count):
            self.rect(x + self.rng.randrange(w), y + self.rng.randrange(h), *size, self.rng.choice(colors))

    def bands(self, colors, height):
        """A dithered vertical gradient over the whole area."""
        last = len(colors) - 1
        for y in range(height):
            t = y / height * last
            i = min(last - 1, int(t))
            for x in range(self.w):
                level = ((x * 2 + (y & 1) * 3 + (y >> 1 & 1)) % 4 + .5) / 4
                self.dot(x, y, colors[i + (t - i > level)])

    def sprite(self, x, y, rows, palette, flip=False, turn=False):
        """Characters of `rows` pick colours. Unknown ones stay clear."""
        rows = [r for r in (rows.split("/") if "/" in rows else rows.split())]
        rows = rows[::-1] if turn else rows
        for j, row in enumerate(rows):
            for i, mark in enumerate(row[::-1] if flip else row):
                if mark in palette:
                    self.dot(x + i, y + j, palette[mark])

    def outline(self, x, y, w, h, color):
        """Surround whatever is drawn in a rectangle with one dark line."""
        clear = [(i, j) for j in range(y, y + h) for i in range(x, x + w) if not self.get(i, j)[3]]
        edge = [(i, j) for i, j in clear for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1))
                if x <= i + a < x + w and y <= j + b < y + h and self.get(i + a, j + b)[3]]
        for i, j in edge:
            self.dot(i, j, color)

    def save(self, name):
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
        stride = self.width * 4
        rows = b"".join(b"\0" + self.pixels[i:i + stride] for i in range(0, len(self.pixels), stride))
        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0)
        (ARCADE / "assets/textures" / (name + ".png")).write_bytes(
            b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


FOX = {"k": NIGHT, "o": "fa863b", "w": "fff0c7", "s": "a13e47", "r": "dc3c42", "y": GOLD, "b": "428bbd"}
HEAD = ("..k.........k... .kok.......kok.. .kookkkkkkkook.. .kooyyyyoooook.. .kooooooooosok.. .koookoookooosk. "
        ".kwookoookoowk.. ..kwwwkkwwwkk... ...kkwwwwkk..... ")
BODY = ("..krrrrrrrrkk... .korkbbbybkrsk.. .kokkbbbbbk.kk.. ..kkkbbbbbkk.... ")
FOX_FRAMES = [
    HEAD + BODY + "...kookkkook.... ...kssk.kssk.... ...kkk..kkk.....",
    HEAD + BODY + "....kookkokk.... ....kssk.kk..... ....kkk.........",
    HEAD + "..krrrrrrrrkkkk. .korkbbbybkrsook .kokkbbbbbk.kkk. ..kkkbbbbbkk.... ..kookk.kkook... ..kssk...kssk... ..kkk.....kkk...",
    HEAD + "kkkrrrrrrrrkkkk. kookbbbybkrsook. .kkkbbbbbbkkkk.. ...kbbbbbkk..... ...kookkook..... ..kssk.kssk..... ..kkk..kkk......",
]


def fox(sheet, x, y, frame, flip=False):
    """Frames: stand, step, jump, fall. The feet stand on row 15."""
    sheet.sprite(x, y, FOX_FRAMES[frame], FOX, not flip)


def tilemap(tile, cell, width, rows, chunk=16, phase="background", id="ground"):
    """One layer from rows of tile numbers, split into the chunks of the scene format."""
    chunks = []
    for r in range(0, len(rows), chunk):
        for c in range(0, width, chunk):
            tiles = [rows[y][x] if y < len(rows) and x < width else 0
                     for y in range(r, r + chunk) for x in range(c, c + chunk)]
            if any(tiles):
                chunks.append({"at": [c // chunk, r // chunk], "tiles": tiles})
    return {"id": id, "phase": phase, "chunks": chunks}


def write_scene(name, scene):
    """Lists of plain numbers stay on one line, so that maps are readable."""
    def dump(value, pad):
        inner = pad + " "
        if isinstance(value, dict) and value:
            return "{\n" + ",\n".join(f"{inner}{json.dumps(k)}: {dump(v, inner)}" for k, v in value.items()) + "\n" + pad + "}"
        if isinstance(value, (list, tuple)) and any(isinstance(v, (dict, list, tuple)) for v in value):
            if all(isinstance(v, (list, tuple)) and not any(isinstance(x, (dict, list, tuple)) for x in v) for v in value):
                return json.dumps(value)
            return "[\n" + ",\n".join(inner + dump(v, inner) for v in value) + "\n" + pad + "]"
        return json.dumps(value)
    (ARCADE / "scenes" / (name + ".json")).write_text(dump(scene, "") + "\n")


def base(name, script, title, goal, help, **more):
    return {"version": 1, "id": name, "script": f"game/pocket-arcade/scripts/{script}.rhai",
            "view_style": {"kind": "pixel", "width": 256, "height": 224, "lock": "expand"},
            "music": {"asset": "music-" + name, "gain": 0.17},
            "required": [f"ui-{name}", "pop", "clear", *more.pop("sounds", [])],
            "fixed_camera": True, **more.pop("scene", {}),
            "data": {"mode": name, "title": title, "goal": goal, "help": help, **more}}
