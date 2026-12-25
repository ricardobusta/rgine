"""Build the art and the ten puzzles of Cargo Cove."""
import math

from cargo_rooms import puzzles
from pixels import CREAM, GOLD, NIGHT, Sheet, base, fox, mix, tilemap, write_scene

T = 24
COLUMNS = 20
# Day at the harbour, the ice dock and the night market.
LOOKS = [
    dict(sea="2f86b8", deep="2874a6", foam="bdeef0", floor="d6a068", seam="a8713f", light="eec08a", wall="4c5a6a", top="74889a", post="6a3f3a", pad="e8533f"),
    dict(sea="3f8fc0", deep="3580b2", foam="f4ffff", floor="c4dcec", seam="93b4cf", light="ecf8ff", wall="456a9c", top="7fa6d4", post="4a668c", pad="d0487a"),
    dict(sea="26305e", deep="202850", foam="7d8fd0", floor="8a6a7c", seam="5f4560", light="ac8a92", wall="2f2148", top="4d3870", post="2f2040", pad="ffb03a"),
]


def tiles(sheet, t, look):
    rng = sheet.rng
    at = lambda i: sheet.area(i % COLUMNS * T, (t * 2 + i // COLUMNS) * T, T, T)
    for i in range(4):  # 0..3 sea
        at(i)
        sheet.rect(0, 0, T, T, look["sea"])
        for k in range(3):
            x, y = rng.randrange(1, 14), 3 + k * 8 + rng.randrange(3)
            sheet.rect(x, y, 7, 1, look["deep"])
            sheet.rect(x + 2, y + 1, 7, 1, mix(look["sea"], look["foam"], .35))
    for i in range(4):  # 4..7 floor planks
        at(4 + i)
        sheet.rect(0, 0, T, T, look["floor"])
        for y in range(0, T, 8):
            sheet.rect(0, y, T, 1, look["light"])
            sheet.rect(0, y + 7, T, 1, look["seam"])
            x = (i * 7 + y * 3) % T
            sheet.rect(x, y, 1, 7, look["seam"])
            sheet.dot((x + 2) % T, y + 3, look["seam"])
            sheet.dot((x - 2) % T, y + 3, look["seam"])
        if i == 3 and t == 1:
            sheet.poly([(4, 18), (12, 5), (15, 5), (7, 18)], look["light"])
    for i in range(2):  # 8, 9 pad
        at(8 + i)
        sheet.rect(0, 0, T, T, look["floor"])
        sheet.rect(2, 2, 20, 20, look["seam"])
        sheet.rect(3, 3, 18, 18, look["light"])
        for k in range(4):
            sheet.rect(5 + k, 5 + k, 2, 2, look["pad"])
            sheet.rect(17 - k, 5 + k, 2, 2, look["pad"])
            sheet.rect(5 + k, 17 - k, 2, 2, look["pad"])
            sheet.rect(17 - k, 17 - k, 2, 2, look["pad"])
        sheet.rect(10, 10, 4, 4, look["pad"])
    for i in range(4):  # 10..13 obstacles: barrels, sacks or ice, a net, a container
        at(10 + i)
        sheet.rect(0, 0, T, T, look["wall"])
        sheet.rect(0, 0, T, 18, look["top"])
        sheet.rect(0, 17, T, 2, look["post"])
        sheet.rect(0, 23, T, 1, NIGHT)
        sheet.rect(0, 0, T, 1, mix(look["top"], "ffffff", .4))
        if i == 0:
            for x, y in ((7, 9), (16, 9)):
                sheet.oval(x, y, 4, 6, NIGHT)
                sheet.oval(x, y, 3, 5, ["b0563a", "88b8dc", "7a4aa0"][t])
                sheet.rect(x - 3, y - 3, 7, 1, CREAM)
                sheet.rect(x - 3, y + 3, 7, 1, CREAM)
        elif i == 1:
            for x, y in ((6, 11), (15, 12), (11, 6)):
                sheet.oval(x, y, 5, 4, NIGHT)
                sheet.oval(x, y - 1, 4, 3, ["e8d0a0", "ffffff", "c8a0b8"][t])
        elif i == 2:
            sheet.rect(3, 3, 18, 13, NIGHT)
            for x in range(4, 20, 3):
                sheet.rect(x, 4, 2, 11, ["3f9a8a", "7ab0e0", "d06a4a"][t])
            sheet.rect(4, 9, 16, 1, CREAM)
        else:
            sheet.speckle(2, 3, 20, 13, [look["wall"], mix(look["top"], "ffffff", .25)], 10, (3, 1))
    for mask in range(16):  # 20.. shore around the quay: open sea above, below, left, right
        at(20 + mask)
        sheet.rect(0, 0, T, T, look["sea"])
        sheet.rect(2, 9, 8, 1, look["deep"])
        wave = lambda k: 3 + int(1.6 * math.sin(k * .8))
        for k in range(T):
            if mask & 1:  # quay above: its posts stand in the water
                sheet.rect(k, 0, 1, 7, look["post"] if k % 12 < 4 else mix(look["post"], look["sea"], .55))
                sheet.rect(k, 7 + wave(k) - 2, 1, 1, look["foam"])
            if mask & 2:
                sheet.rect(k, T - wave(k), 1, 1, look["foam"])
            if mask & 4:
                sheet.rect(wave(k), k, 1, 1, look["foam"])
            if mask & 8:
                sheet.rect(T - 1 - wave(k), k, 1, 1, look["foam"])
    at(14)  # a gap that a crate can fill
    sheet.rect(0, 0, T, T, look["deep"])
    sheet.rect(0, 0, T, 5, look["post"])
    sheet.rect(0, 5, T, 1, look["foam"])
    for x, y in ((3, 11), (12, 15), (6, 19)):
        sheet.rect(x, y, 7, 1, look["foam"])
    at(15)  # the filled gap
    sheet.rect(0, 0, T, T, look["deep"])
    sheet.rect(2, 2, 20, 20, "7a4a34")
    for y in (3, 8, 13, 18):
        sheet.rect(3, y, 18, 4, "a86c42")
        sheet.rect(3, y, 18, 1, "c98f5c")


def crate(sheet, i, lit):
    sheet.area(i * T, 144, T, T)
    frame, wood, glow = ("ffcf5a", "f0a040", "fff4c0") if lit else ("a5623a", "d99a58", "f2c080")
    sheet.rect(1, 1, 22, 22, NIGHT)
    sheet.rect(2, 2, 20, 20, frame)
    sheet.rect(5, 5, 14, 12, wood)
    for k in range(12):
        sheet.rect(5 + k, 5 + k, 3, 1, frame)
    sheet.rect(2, 2, 20, 1, glow)
    sheet.rect(2, 2, 1, 16, glow)
    sheet.rect(2, 18, 20, 4, mix(frame, NIGHT, .35))
    for x, y in ((3, 4), (19, 4), (3, 15), (19, 15)):
        sheet.dot(x, y, NIGHT)


def art():
    sheet = Sheet(480, 232, 71)
    for t, look in enumerate(LOOKS):
        tiles(sheet, t, look)
    crate(sheet, 0, False)
    crate(sheet, 1, True)
    for i in range(4):  # fox: stand and step, right and left
        fox(sheet.area(48 + i * 16, 144, 16, 16), 0, 0, i % 2, i > 1)
    for i in range(2):  # gull
        sheet.area(112 + i * 16, 144, 16, 16)
        sheet.poly([(1, 5 + i * 5), (8, 9), (15, 5 + i * 5), (15, 7 + i * 5), (8, 12), (1, 7 + i * 5)], "ffffff")
        sheet.rect(6, 8, 4, 4, "e8eef8")
        sheet.dot(8, 12, "ff9a3a")
    for i in range(3):  # boats, 48 x 48
        sheet.area(144 + i * 48, 144, 48, 48)
        hull = ["d8503f", "4a7ad0", "8a52b0"][i]
        sheet.poly([(3, 32), (45, 32), (39, 43), (9, 43)], NIGHT)
        sheet.poly([(5, 33), (43, 33), (38, 41), (10, 41)], hull)
        sheet.rect(5, 33, 38, 2, CREAM)
        sheet.rect(23, 5, 2, 28, "5a3a3a")
        sheet.poly([(26, 6), (26, 29), (42, 29)], "fff4e0")
        sheet.poly([(21, 11), (21, 29), (8, 29)], "ffe0b0")
        sheet.rect(25, 3, 7, 4, GOLD)
        for x in range(4, 44, 6):
            sheet.rect(x, 44, 4, 1, "d8f4f8")
    sheet.area(288, 144, 48, 48)  # island with a lighthouse
    sheet.oval(24, 40, 22, 6, "f0d8a0")
    sheet.oval(24, 38, 18, 6, "6ab858")
    sheet.poly([(18, 37), (20, 12), (28, 12), (30, 37)], "f8f0f0")
    sheet.rect(19, 19, 10, 5, "d8503f")
    sheet.rect(18, 29, 12, 5, "d8503f")
    sheet.rect(18, 7, 12, 6, NIGHT)
    sheet.rect(20, 8, 8, 4, "fff0a0")
    sheet.poly([(17, 7), (31, 7), (24, 1)], "d8503f")
    sheet.oval(9, 34, 5, 5, "2f8a58")
    sheet.oval(38, 35, 5, 4, "2f8a58")
    sheet.save("push")


def build():
    art()
    levels, rows = [], []
    for n, p in enumerate(puzzles()):
        theme = 0 if n < 4 else 1 if n < 7 else 2
        first = 1 + theme * 2 * COLUMNS
        wide, tall = max(map(len, p["rows"])), len(p["rows"])
        mark = lambda c, r: p["rows"][r][c] if 0 <= r < tall and 0 <= c < len(p["rows"][r]) else " "
        land = lambda c, r: mark(c, r) not in " ~"
        # Open sea surrounds the quay on screens of any shape.
        side, above = (48 - wide) // 2, (48 - tall) // 2
        for y in range(48):
            row = []
            for x in range(48):
                c, r = x - side, y - above
                seed = (x * 7 + y * 13 + x * y) % 11
                if (c, r) in p["pads"]:
                    row.append(first + 8)
                elif (c, r) in p["gaps"]:
                    row.append(first + 14)
                elif (c, r) in p["cells"]:
                    row.append(first + 4 + seed % 4)
                elif land(c, r):
                    row.append(first + 10 + (seed if seed < 3 else 3))
                else:
                    shore = land(c, r - 1) + 2 * land(c, r + 1) + 4 * land(c - 1, r) + 8 * land(c + 1, r)
                    row.append(first + (20 + shore if shore else [0, 1, 2, 3][seed % 4]))
            rows.append(row)
        order = lambda cells: [list(c) for c in sorted(cells)]
        levels.append({"name": p["name"], "wide": wide, "tall": tall, "at": [side, n * 48 + above], "fill": first + 15,
                       "floor": [sum(1 << c for c, r in p["cells"] if r == y) for y in range(tall)],
                       "pads": order(p["pads"]), "gaps": order(p["gaps"]), "boxes": order(p["boxes"]),
                       "start": list(p["start"]), "par": len(p["moves"])})
    scene = base("push", "cargo", "Cargo Cove", "Push every crate onto a mark", "Move • Undo",
                 sounds=["light-sound", "crate-slide", "splash"], levels=levels)
    scene["atlas"] = "push-art"
    scene["tilemap"] = {"tile_size": [T, T], "cell_size": [T, T], "chunk_size": 16, "layers": [tilemap(T, T, 48, rows)]}
    write_scene("push", scene)
    print("cargo", [d["par"] for d in levels])


if __name__ == "__main__":
    build()
