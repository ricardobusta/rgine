"""Paint the world of Foxglove: a village, a forest, a lake, a ruin and a tower."""
from collections import deque
import math
import random

from pixels import CREAM, FOX, GOLD, NIGHT, Sheet, base, fox, mix, tilemap, write_scene

T, COLUMNS = 16, 32
WIDE, DEEP = 80, 56
# s slime  r red slime  m bat  a seed thrower  k guard  K the king  b bush  H chest with a heart
# x y z the green, blue and red keys  X Y Z their gates  S shrine  o gem  G tower door  @ start
RUIN = """
###########ZZ###########
#______#________#______#
#_z__m_#__k__k__#_m__H_#
#______#________#______#
###__###________###__###
#__k___#___##___#___k__#
#______#_o_##_o_#______#
#_a__________________a_#
#______#_o_##_o_#______#
#______#___##___#______#
####__###______###__####
#______________________#
#__m__##___k____##__m__#
#__o__##________##__o__#
#____________S_________#
###########__###########
""".split()
rng = random.Random(5)
grid = [["T"] * WIDE for _ in range(DEEP)]


def put(c, r, mark):
    grid[r][c] = mark


def glade(cx, cy, rx, ry, mark=".", over="T"):
    """A clearing with an uneven edge."""
    phase = rng.random() * 6
    for r in range(DEEP):
        for c in range(WIDE):
            a = math.atan2(r - cy, c - cx)
            size = 1 + .13 * math.sin(3 * a + phase) + .08 * math.sin(5 * a + 2 * phase)
            if math.hypot((c - cx) / rx, (r - cy) / ry) < size and 1 < c < WIDE - 2 and 1 < r < DEEP - 2 and grid[r][c] in over:
                put(c, r, mark)


def road(*points, mark=",", over="T.", width=2):
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        steps = max(abs(x1 - x0), abs(y1 - y0)) * 2 or 1
        for i in range(steps + 1):
            x, y = round(x0 + (x1 - x0) * i / steps), round(y0 + (y1 - y0) * i / steps)
            for dx in range(width):
                for dy in range(width):
                    if grid[y + dy][x + dx] in over:
                        put(x + dx, y + dy, mark)


def world():
    glade(40, 46, 11, 6)                                  # village
    for spot in ((21, 45, 7, 5), (10, 36, 6, 5), (19, 25, 8, 5), (8, 21, 4, 3), (6, 48, 4, 3)):
        glade(*spot)                                      # forest
    glade(66, 37, 13, 13)                                 # shores of the lake
    glade(66, 36, 9.4, 8.4, "~", ".")
    glade(66, 36, 4, 3, ".", "~")
    glade(73, 40, 2, 2, ".", "~")
    glade(41, 8, 12, 5)                                   # court of the king
    road((40, 46), (30, 46), (21, 45), (14, 42), (10, 37), (12, 30), (19, 25))
    road((19, 25), (12, 22), (8, 21), over="T")
    road((14, 47), (8, 48), over="T")
    road((40, 46), (54, 45), (59, 47), (66, 47))
    road((66, 47), (75, 43), (76, 34), (72, 26), (62, 25), (56, 32), (56, 40), (59, 47), over="T.~")
    road((66, 47), (66, 38), mark="=", over="~")
    road((68, 36), (72, 40), mark="=", over="~", width=1)
    road((69, 36), (72, 36), (72, 40), mark="=", over="~", width=1)
    road((40, 45), (40, 31))
    for r, row in enumerate(RUIN):
        for c, mark in enumerate(row):
            put(29 + c, 15 + r, mark)
    road((40, 14), (40, 8))
    for c in (40, 41):
        put(c, 36, "Y")
    for r in (45, 46):
        put(52, r, "X")
        for c in (51, 53):
            put(c, r, ",")
    for r in range(38, 54):
        if grid[r][52] in ".,":
            put(52, r, "T")
    for c in range(30, 52):
        if grid[36][c] in ".,":
            put(c, 36, "T")
    for c, r in ((12, 47), (12, 48), (11, 47), (11, 48), (13, 22), (13, 23), (14, 22), (14, 23)):
        if grid[r][c] in ".,":
            put(c, r, "b")
    for c, r in ((34, 47), (45, 43)):                     # houses, three cells wide and two deep
        for x in range(3):
            for y in range(2):
                put(c + x, r + y, "W")
    things = {
        "@": [(40, 47)], "S": [(36, 44), (14, 34), (60, 44), (38, 13)], "x": [(19, 24)], "y": [(66, 35)], "G": [(41, 4)], "K": [(41, 8)],
        "s": [(26, 45), (22, 43), (19, 47), (17, 44), (9, 35), (12, 38), (7, 37), (16, 25), (22, 24), (20, 27), (24, 26), (57, 36), (75, 38)],
        "r": [(9, 33), (15, 22), (23, 22), (62, 26), (70, 26), (66, 48), (75, 31)],
        "m": [(11, 31), (8, 20), (5, 47), (57, 30), (73, 28)],
        "a": [(64, 34), (69, 38), (56, 34), (68, 24), (74, 45)],
        "H": [(5, 49), (6, 20), (74, 41)],
        "o": [(33, 48), (46, 43), (47, 49), (7, 47), (5, 46), (8, 50), (21, 41), (24, 48), (6, 34), (12, 35), (15, 27), (26, 23), (9, 22), (59, 42), (63, 24), (76, 37), (67, 34), (72, 41), (64, 49)],
        "b": [(32, 43), (33, 43), (45, 49), (46, 50), (18, 42), (25, 47), (17, 48), (6, 39), (13, 34), (8, 39), (13, 26), (25, 28), (21, 21), (61, 48), (57, 42), (71, 25), (74, 33), (33, 9), (49, 8), (47, 11)],
    }
    placed = {}
    for mark, spots in things.items():
        for c, r in spots:
            # Move to the nearest open cell of dry ground, so a changed edge never hides a thing.
            near = sorted(((x, y) for x in range(WIDE) for y in range(DEEP) if grid[y][x] in ".,_" and (x, y) not in placed),
                          key=lambda p: math.dist(p, (c, r)))[0]
            assert math.dist(near, (c, r)) < 4, (mark, c, r)
            placed[near] = mark
    for r in range(DEEP):
        for c in range(WIDE):
            if grid[r][c] not in ".,_#T~=bXYZW":
                placed[c, r] = grid[r][c]
                put(c, r, "_")
    for (c, r), mark in list(placed.items()):
        if mark == "b":
            put(c, r, "b")
            del placed[c, r]
    return placed


def check(placed):
    """Walk the world with the keys in order and count what each gate protects."""
    start = next(k for k, v in placed.items() if v == "@")
    opened, seen = set("b"), set()
    for key, gate in (("x", "X"), ("y", "Y"), ("z", "Z"), ("G", "")):
        seen, queue = {start}, deque([start])
        while queue:
            c, r = queue.popleft()
            for x, y in ((c + 1, r), (c - 1, r), (c, r + 1), (c, r - 1)):
                if (x, y) not in seen and (grid[y][x] in ".,_=" or grid[y][x] in opened):
                    seen.add((x, y))
                    queue.append((x, y))
        found = {v for k, v in placed.items() if k in seen}
        assert key in found, f"key {key} is out of reach"
        assert not gate or chr(ord(key) + 1) not in found and "G" not in found, f"gate {gate} can be bypassed"
        opened.add(gate)
    assert all(k in seen for k in placed), [k for k in placed if k not in seen]


def art():
    sheet = Sheet(512, 192, 11)
    at = lambda i: sheet.area(i % COLUMNS * T, i // COLUMNS * T, T, T)
    greens = ["599e50", "8ecb58", "acd85e"]

    def grass():
        sheet.rect(0, 0, T, T, "79b958")
        for _ in range(9):
            x, y = sheet.rng.randrange(15), sheet.rng.randrange(1, 15)
            tint = sheet.rng.choice(greens)
            sheet.rect(x, y, 2, 1, tint)
            sheet.dot(x + 1, y - 1, tint)
    for i in range(6):  # 0..5 grass, the last two with flowers
        at(i)
        grass()
        if i > 3:
            for x, y in ((3, 5), (11, 10), (6, 13)):
                sheet.rect(x - 1, y, 3, 1, ["ffe693", "ffc4d4"][i - 4])
                sheet.rect(x, y - 1, 1, 3, ["ffe693", "ffc4d4"][i - 4])
                sheet.dot(x, y, "df7248")
    for i in range(2):  # 6, 7 forest: solid crowns
        at(6 + i)
        sheet.rect(0, 0, T, T, "1f5a4c")
        for x, y in ((4, 5), (12, 4), (8, 11), (1, 13), (15, 12)):
            sheet.oval(x, y, 4, 3, "26705a")
            sheet.oval(x - 1, y - 1, 3, 2, "3a8f5a")
            sheet.rect(x - 2, y - 2, 2, 1, "7cc255" if (x + i) % 3 else "a5dc5e")
    for i in range(2):  # 8, 9 the southern edge of the forest: trunks
        at(8 + i)
        grass()
        sheet.oval(7, 13, 7, 2, "4c8a4a")
        for x in (4, 11) if i else (7,):
            sheet.rect(x - 2, 6, 5, 8, NIGHT)
            sheet.rect(x - 1, 6, 3, 8, "8a5040")
            sheet.rect(x - 1, 6, 1, 8, "b9734f")
        for x in range(1, 16, 5):
            sheet.oval(x, 2, 3, 5, "1f5a4c")
            sheet.oval(x, 1, 3, 4, "2c7a55")
    for i in range(2):  # 10, 11 crowns that hang over the cell to the north
        at(10 + i)
        for x, y, w in ((3, 12, 5), (12, 11, 5), (8, 9, 5)):
            sheet.oval(x, y + 1, w, 6, "193f44")
            sheet.oval(x, y + 2, w - 1, 6, "2c7a55")
            sheet.oval(x - 1, y, w - 2, 3, "52a84f")
            sheet.rect(x - 2, y - 2, 2, 1, "b5e268")
    at(12)  # bush
    grass()
    sheet.oval(7, 9, 7, 6, "1f4a3c")
    sheet.oval(7, 8, 6, 5, "3c9a58")
    sheet.oval(6, 7, 4, 3, "6cc45a")
    for x, y in ((4, 6), (10, 8), (7, 11), (11, 5)):
        sheet.dot(x, y, "ff7a9a")
    at(13)  # cut grass
    grass()
    for x in (3, 7, 11):
        sheet.rect(x, 9, 1, 3, "3c7a48")
        sheet.rect(x - 1, 8, 1, 2, "3c7a48")
    for i in range(3):  # 14..16 ruin floor
        at(14 + i)
        sheet.rect(0, 0, T, T, "8e8a94")
        for x, y in ((0, 0), (8, 0), (0, 8), (8, 8)):
            sheet.rect(x, y, 7, 7, mix("a8a4a8", "c0b8b0", sheet.rng.random()))
            sheet.rect(x, y, 7, 1, "d0c8c0")
        if i == 1:
            sheet.poly([(2, 3), (6, 7), (5, 12), (4, 12), (5, 8), (1, 4)], "6a6674")
        if i == 2:
            sheet.speckle(0, 0, 16, 16, ["79b958", "5f9a52"], 14, (2, 1))
    at(17)  # wall seen from above
    sheet.rect(0, 0, T, T, "5a5468")
    sheet.rect(1, 1, 14, 14, "6f687e")
    sheet.speckle(1, 1, 14, 14, ["7f788e", "5a5468"], 10, (2, 1))
    at(18)  # wall front
    sheet.rect(0, 0, T, T, "4a4458")
    for row in range(4):
        for x in range(-4 + row % 2 * 4, 16, 8):
            sheet.rect(x, row * 4, 7, 3, ["b0a49c", "a0948e", "c0b4a8"][(x + row) % 3])
    sheet.rect(0, 0, T, 2, "d8ccbc")
    sheet.rect(0, 14, T, 2, "4a4458")
    for i, tint in enumerate(("4ab85a", "4a90e8", "e85a44")):  # 19..21 gates
        at(19 + i)
        sheet.rect(0, 0, T, T, NIGHT)
        for x in (1, 6, 11):
            sheet.rect(x, 1, 4, 14, mix(tint, NIGHT, .25))
            sheet.rect(x, 1, 1, 14, mix(tint, "ffffff", .4))
        sheet.rect(0, 4, T, 2, "d8ccbc")
        sheet.rect(0, 11, T, 2, "d8ccbc")
        sheet.oval(7, 8, 2, 2, GOLD)
    for i in range(2):  # 22, 23 bridge across, and up and down
        at(22 + i)
        for k in range(0, 16, 4):
            a = (k, 0, 4, 16) if i == 0 else (0, k, 16, 4)
            b = (k, 1, 3, 14) if i == 0 else (1, k, 14, 3)
            sheet.rect(*a, "7a4a40")
            sheet.rect(*b, "d8965a")
            sheet.rect(b[0], b[1], 1 if i == 0 else 14, 14 if i == 0 else 1, "f0bc78")
    at(24)  # below a house or a thing: plain ground
    grass()
    for mask in range(16):  # 32.. path, 64.. water. Bits: grass above, below, left, right
        at(32 + mask)
        grass()
        inset = lambda k: 1 + (k * 7 % 5 == 0) + (k * 3 % 7 == 0)
        for y in range(T):
            for x in range(T):
                if not (mask & 1 and y < inset(x) or mask & 2 and y >= T - inset(x) or mask & 4 and x < inset(y) or mask & 8 and x >= T - inset(y)):
                    sheet.dot(x, y, "e7b876")
        for _ in range(5):
            x, y = sheet.rng.randrange(3, 12), sheet.rng.randrange(3, 13)
            sheet.rect(x, y, 2, 1, sheet.rng.choice(["f3d087", "c99763"]))
        at(64 + mask)
        sheet.rect(0, 0, T, T, "3f98c8")
        for x, y in ((2, 4), (9, 8), (4, 13)):
            sheet.rect(x, y, 5, 1, "6cc0dc")
        for k in range(T):
            for bit, cells in ((1, [(k, j) for j in range(5)]), (2, [(k, 15 - j) for j in range(3)]), (4, [(j, k) for j in range(3)]), (8, [(15 - j, k) for j in range(3)])):
                if mask & bit:
                    for j, cell in enumerate(cells):
                        sheet.dot(*cell, ["79b958", "a8794f", "7d573f", "2f7aa8", "a8e4ec"][j] if bit == 1 else ["79b958", "e8d49a", "8ad4e4"][j])
    sprites(sheet)
    sheet.save("quest")


def sprites(sheet):
    cell = lambda i, y=96: sheet.area(i * 16, y, 16, 16)
    for i in range(2):  # 0..7 fox: down, up, right, left
        fox(cell(i), 0, 0, i)
        fox(cell(2 + i), 0, 0, i)
        for y in range(3, 9):  # from behind there is no face
            for x in range(3, 13):
                if sheet.get(x, y)[3] and sheet.get(x, y)[:3] != tuple(bytes.fromhex(NIGHT)) or 4 < x < 11 and 4 < y < 8:
                    sheet.dot(x, y, FOX["o"] if (x + y) % 5 else FOX["s"])
        fox(cell(4 + i), 0, 0, 0 if i == 0 else 2)
        fox(cell(6 + i), 0, 0, 0 if i == 0 else 2, True)

    def slime(i, dark, body, shine, squash):
        cell(i)
        sheet.oval(7, 10 + squash, 7, 5 - squash, dark)
        sheet.oval(7, 9 + squash, 6, 4 - squash, body)
        sheet.rect(3, 7 + squash, 4, 1, shine)
        for x in (4, 9):
            sheet.rect(x, 9 + squash, 2, 3, NIGHT)
            sheet.dot(x, 9 + squash, "ffffff")
    for i in range(2):
        slime(8 + i, "2f6a4a", "6ad05a", "d8ffb0", i)
        slime(10 + i, "8a2f3a", "ff7a5a", "ffe0b0", i)
        cell(12 + i)  # bat
        for side in (-1, 1):
            sheet.poly([(8, 8), (8 + side * 8, 3 + i * 7), (8 + side * 6, 10 + i * 3), (8 + side * 3, 9 + i)], "4a3a80")
        sheet.oval(7, 8, 3, 3, "7a5ac0")
        sheet.dot(6, 7, "ffe45a")
        sheet.dot(9, 7, "ffe45a")
        cell(14 + i)  # seed thrower, a snapping flower
        sheet.rect(7, 9, 2, 6, "2f7a48")
        sheet.oval(3, 13, 3, 1, "4ab05a")
        sheet.oval(12, 13, 3, 1, "4ab05a")
        for k in range(6):
            sheet.oval(round(7 + 5 * math.cos(k * math.pi / 3 + i * .5)), round(6 + 4 * math.sin(k * math.pi / 3 + i * .5)), 2, 2, "f06aa8")
        sheet.oval(7, 6, 3, 3, "ffd060")
        sheet.oval(7, 6, 1, 1 + i, NIGHT)
        cell(16 + i)  # guard of stone
        sheet.rect(2, 2, 12, 11, NIGHT)
        sheet.rect(3, 3, 10, 9, "8a94a8")
        sheet.rect(3, 3, 10, 2, "c0c8d8")
        sheet.rect(4, 6, 8, 3, NIGHT)
        sheet.rect(5, 7, 2, 1, "ff5a4a")
        sheet.rect(9, 7, 2, 1, "ff5a4a")
        sheet.rect(3 + i, 13, 4, 3, NIGHT)
        sheet.rect(9 - i, 13, 4, 3, NIGHT)
        sheet.rect(6, 0, 4, 3, "d8485a")
    for i, tint in enumerate(("5ad06a", "5aa8ff", "ff6a4a")):  # 18..20 keys
        cell(18 + i)
        sheet.oval(7, 4, 4, 4, NIGHT)
        sheet.oval(7, 4, 3, 3, tint)
        sheet.oval(7, 4, 1, 1, NIGHT)
        sheet.rect(5, 8, 5, 8, NIGHT)
        sheet.rect(6, 8, 2, 7, tint)
        sheet.rect(8, 11, 3, 1, tint)
        sheet.rect(8, 13, 3, 1, tint)
    for i, tint in enumerate(("4ae0c0", "a0fff0")):  # 21, 22 gem
        cell(21 + i)
        sheet.poly([(7.5, 2), (12, 7), (7.5, 14), (3, 7)], tint)
        sheet.rect(6, 5, 2, 4, "ffffff")
        sheet.outline(0, 0, 16, 16, NIGHT)
    cell(23)  # heart
    for x in (5, 10):
        sheet.oval(x, 6, 2, 2, "ff4a6a")
    sheet.poly([(2, 7), (13.4, 7), (7.7, 13)], "ff4a6a")
    sheet.rect(4, 5, 2, 1, "ffd0d8")
    sheet.outline(0, 0, 16, 16, "701a3a")
    cell(24)  # seed
    sheet.oval(7, 7, 3, 3, NIGHT)
    sheet.oval(7, 7, 2, 2, "ffb04a")
    sheet.dot(6, 6, CREAM)
    for i in range(2):  # 25, 26 chest
        cell(25 + i)
        sheet.rect(1, 3, 14, 12, NIGHT)
        sheet.rect(2, 4, 12, 4, "d8924a" if not i else "3a2430")
        sheet.rect(2, 9, 12, 5, "b06a3a")
        sheet.rect(2, 8, 12, 1, GOLD)
        sheet.rect(7, 7, 2, 4, GOLD)
    for i in range(2):  # 27, 28 shrine
        cell(27 + i)
        sheet.rect(2, 11, 12, 4, NIGHT)
        sheet.rect(3, 11, 10, 3, "c8c0c8")
        sheet.rect(5, 5, 6, 6, "a098a8")
        sheet.rect(4, 3, 8, 2, "e0d8d8")
        sheet.oval(7, 7, 2, 2, "5a6a9a" if not i else "7affe0")
        if i:
            sheet.dot(7, 7, "ffffff")
    for i in range(3):  # 29..31 puff
        cell(29 + i)
        for k in range(5):
            r = 2 + i * 2
            sheet.oval(round(7 + r * math.cos(k * 1.26)), round(7 + r * math.sin(k * 1.26)), 2 - i // 2, 2 - i // 2, ["ffffff", "ffe8b0", "e0c0a0"][i])
    for way in range(4):  # sword strokes, 24 x 24: down, up, right, left
        sheet.area(way * 24, 112, 24, 24)
        angle = [math.pi / 2, -math.pi / 2, 0, math.pi][way]
        for k in range(60):
            a = angle - 1.1 + 2.2 * k / 59
            for r in range(6, 12):
                sheet.dot(round(11.5 + r * math.cos(a)), round(11.5 + r * math.sin(a)), "ffffff" if r > 9 else "bff4ff" if k > 14 else "7ac0e0")
    for i in range(2):  # the slime king, 48 x 40
        sheet.area(96 + i * 48, 112, 48, 40)
        q = i * 3
        sheet.oval(23, 26 + q, 22, 13 - q, "3a1a60")
        sheet.oval(23, 25 + q, 20, 12 - q, "9a4ad8")
        sheet.oval(18, 20 + q, 10, 4, "c88aff")
        for x in (12, 28):
            sheet.oval(x + 3, 26 + q, 4, 4, "ffffff")
            sheet.rect(x + 2, 25 + q, 3, 4, NIGHT)
        sheet.rect(16, 33, 15, 2, NIGHT)
        sheet.poly([(12, 15 + q), (12, 4 + q), (18, 10 + q), (24, 1 + q), (30, 10 + q), (36, 4 + q), (36, 15 + q)], NIGHT)
        sheet.poly([(14, 14 + q), (14, 8 + q), (18, 12 + q), (24, 5 + q), (30, 12 + q), (34, 8 + q), (34, 14 + q)], GOLD)
        sheet.rect(23, 9 + q, 3, 3, "ff5a6a")
    for i, roof in enumerate(("d8604a", "5a78c0")):  # houses, 48 x 48
        sheet.area(192 + i * 48, 112, 48, 48)
        sheet.rect(5, 24, 38, 23, NIGHT)
        sheet.rect(6, 24, 36, 22, "f0dcb8")
        for x in (6, 23, 40):
            sheet.rect(x, 24, 2, 22, "9a6248")
        sheet.poly([(0, 28), (9, 5), (39, 5), (48, 28)], NIGHT)
        sheet.poly([(2, 27), (10, 6), (38, 6), (46, 27)], roof)
        for y in range(10, 27, 5):
            sheet.rect(4 + (27 - y) // 3, y, 40 - (27 - y) * 2 // 3, 1, mix(roof, NIGHT, .35))
        sheet.rect(11, 33, 9, 13, NIGHT)
        sheet.rect(12, 34, 7, 12, "a8653f")
        sheet.rect(28, 32, 9, 8, NIGHT)
        sheet.rect(29, 33, 7, 6, "ffe48a")
        sheet.rect(32, 33, 1, 6, NIGHT)
    sheet.area(288, 112, 48, 64)  # the tower
    sheet.rect(6, 20, 36, 44, NIGHT)
    for row in range(11):
        sheet.area(295, 112, 34, 64)
        for x in range(-4 + row % 2 * 4, 34, 8):
            sheet.rect(x, 21 + row * 4, 7, 3, ["d8c8c0", "c8b8b0", "e8d8c8"][(row + x) % 3])
    sheet.area(288, 112, 48, 64)
    sheet.poly([(2, 24), (24, 1), (46, 24)], NIGHT)
    sheet.poly([(5, 23), (24, 3), (43, 23)], "7a4ac0")
    sheet.poly([(5, 23), (24, 3), (18, 23)], "a87ae8")
    sheet.rect(16, 46, 16, 18, NIGHT)
    sheet.rect(18, 48, 12, 16, "ffd070")
    sheet.rect(20, 50, 8, 14, "fff2c0")
    sheet.oval(23, 33, 4, 4, NIGHT)
    sheet.oval(23, 33, 3, 3, "8fe0ff")


def build():
    placed = world()
    check(placed)
    art()
    at = lambda c, r: grid[r][c] if 0 <= c < WIDE and 0 <= r < DEEP else "T"
    ground, crowns = [], []
    side, above = 16, 22
    for r in range(-above, DEEP + above):
        a, b = [], []
        for c in range(-side, WIDE + side):
            mark, seed = at(c, r), (c * 7 + r * 13 + c * r) % 17
            around = lambda same: sum(bit for bit, (x, y) in ((1, (c, r - 1)), (2, (c, r + 1)), (4, (c - 1, r)), (8, (c + 1, r))) if at(x, y) not in same)
            tile = {"b": 12, "W": 24, "X": 19, "Y": 20, "Z": 21}.get(mark)
            if mark == ".":
                tile = 4 + seed % 2 if seed < 3 else seed % 4
            elif mark == ",":
                tile = 32 + around(",XYZ_=")
            elif mark == "T":
                tile = 6 + seed % 2 if at(c, r + 1) == "T" else 8 + seed % 2
            elif mark == "~":
                tile = 64 + around("~=")
            elif mark == "=":
                tile = 23 if at(c, r - 1) in "=" or at(c, r + 1) in "=" else 22
            elif mark == "_":
                tile = 14 + (1 if seed == 4 else 2 if seed == 7 else 0)
            elif mark == "#":
                tile = 17 if at(c, r + 1) == "#" else 18
            a.append(tile + 1)
            b.append(11 + seed % 2 if at(c, r + 1) == "T" and mark != "T" else 0)
        ground.append(a)
        crowns.append(b)
    mask = lambda marks: [sum(1 << r for r in range(DEEP) if grid[r][c] in marks) for c in range(WIDE)]
    spots = lambda mark: [[c * T + 8, r * T + 8] for (c, r), v in sorted(placed.items()) if v == mark]
    kinds = {"s": "slime", "r": "ember", "m": "bat", "a": "seeder", "k": "guard", "K": "king"}
    foes = [{"kind": kinds[v], "x": c * T + 8, "y": r * T + 8} for (c, r), v in sorted(placed.items()) if v in kinds]
    level = {
        "name": "Find the green key in the forest", "wide": WIDE, "tall": DEEP, "margin": [side, above],
        "solid": mask("T~#WXYZb"), "high": mask("T#WXYZ"), "bushes": mask("b"),
        "gates": [[[c, r] for r in range(DEEP) for c in range(WIDE) if grid[r][c] == g] for g in "XYZ"],
        "start": spots("@")[0], "goal": spots("G")[0], "keys": [spots(k)[0] for k in "xyz"], "chests": spots("H"),
        "shrines": spots("S"), "gems": spots("o"), "houses": [[34 * T, 46 * T], [45 * T, 42 * T]], "foes": foes,
    }
    scene = base("quest", "foxglove", "Foxglove", "Three keys, three gates, one king", "Move • Strike",
                 sounds=["splat", "oops", "coin-sound", "light-sound", "door", "shot", "boom", "wood", "swing", "key-ring"], levels=[level])
    scene["atlas"] = "quest-art"
    scene["tilemap"] = {"tile_size": [T, T], "cell_size": [T, T], "chunk_size": 16,
                        "layers": [tilemap(T, T, WIDE + 2 * side, ground), tilemap(T, T, WIDE + 2 * side, crowns, phase="foreground", id="crowns")]}
    write_scene("quest", scene)
    print("foxglove", len(foes), "enemies")
    return grid


if __name__ == "__main__":
    for row in build():
        print("".join(row))
