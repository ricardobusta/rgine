"""Build the tiles and the three levels of Cloudstep from text maps."""
import math

from pixels import CREAM, GOLD, NIGHT, Sheet, base, fox, mix, tilemap, write_scene

# Each level is a row of screens. A screen lists its lowest rows; the rest is sky.
# # ground   = thin platform   % crumbling platform   ^ spikes   S spring
# o coin     * star            h heart     C flag    @ start    G tower
# s slime    b bat             m..n and v..w (below it) end points of a moving platform
# t tree or its cave or keep counterpart               f small plant
MEADOW = ["""
..............
..........oo..
.........====.
..............
..@..f......t.
##############
##############
##############
""", """
.............o........
............o.o.......
..oo................f.
.................#####
..f...s......t...#####
##########..##########
##########..##########
##########..##########
""", """
.......*.............
......===............
.....................
..........===........
.....................
.........o.....oo....
......====....====...
.....................
.t.f...............f.
#####............####
#####............####
#####...^^^^.....####
""", """
..................ooo.....
.................====.....
..........................
.......oo.................
..C...====..s......f......
################..########
################..########
################..########
""", """
.............*..........
.........v..###.........
............###.........
.......................
...o.o.o................
.......................
.........w.............
......b.......b.........
..f.................t...
####..===..===..==..####
####................####
####................####
""", """
...........oooo.........
..........######........
..........######........
..........######...f....
..h...S...######.s....s.
########################
########################
########################
""", """
..........o......................
.................................
..............................*..
.............................===.
......m...............n..........
..C..f.....................===...
####....................###......
####....................####..f..
####....................#########
""", """
...............
...............
...............
...............
..oo...........
..oo.......G...
###############
###############
###############
"""]
HOLLOW = ["""
####################
####################
.........#######....
...........####.....
....................
....................
..........oo........
..@..f..............
########.====.######
########......######
########......######
########^^^^^^######
""", """
########################
########################
....#####...............
......##................
........................
...oo...............oo..
........%%%...%%%.......
..s.....................
#######...........######
#######...........######
#######...........######
#######^^^^^^^^^^^######
""", """
################
################
##.....*....####
##....===.....##
##..............
##.........======
##............o.
##.............o
........===.....
................
................
...====.........
................
.f............t.
################
################
################
""", """
##############################
##############################
........####...######.........
.........##.....####..........
..............................
.....b...........b............
..............................
...........................C..
..====..v.............########
........................######
................o.......######
..............=======...######
........w...............######
..............................
^^^^^^^^^^^^^^^^^^^^^^^^######
##############################
""", """
######################
######################
............########..
..........*...####....
......................
.......s..............
.....#####............
.....#####....s....h..
..S..#####..##########
##########..##########
##########..##########
##########^^##########
""", """
##############################
##############################
...........................*..
..........................===.
..............................
.....oo.......................
....%%%%..%%%%..%%%%..m....n..
..............................
..............................
###........................###
###........................###
###........................###
###^^^^^^^^^^^^^^^^^^^^^^^^###
""", """
##################
##################
...###............
....#.............
..................
..................
..oo.oo........G..
##################
##################
##################
"""]
KEEP = ["""
.................
.................
.............==..
.................
.........==......
.................
.....==..........
.................
..@..........f...
#################
#################
#################
""", """
......................
......................
..o...o...............
......................
..........b...........
......................
..===..%%%..%%%..===..
......................
......................
......................
^^^^^^^^^^^^^^^^^^^^^^
######################
""", """
####........*........
####.......===.......
####................C
####...............###
####..........=======#
####...............###
####................##
####.....======.....##
####................##
.........oo.........##
................===.##
....................##
....................##
................====##
....................##
..s.......oo........##
#####################
#####################
#####################
""", """
...........................
...........................
......o......o......o......
...........................
......b......b......b......
...........................
##...====...====...====..##
##.......................##
##.......................##
##.......................##
##.......................##
##^^^^^^^^^^^^^^^^^^^^^^^##
""", """
..........................
..........................
..............*...........
.............###..........
.............###..........
..C......s...###...s......
####################..####
####################..####
####################..####
####################^^####
""", """
..............................
..............................
..............................
..............................
......oo..............oo......
..............................
..m.......n....m..........n...
..............................
..............................
..............................
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
##############################
""", """
............*..........
.......................
...........oo..........
..........####.........
......%%..####..%%.....
..........####.........
..h..S....####......s..
#######################
#######################
#######################
""", """
..............
..............
..............
..............
..............
..oo.oo...G...
##############
##############
##############
"""]
THEMES = [
    dict(earth="b36b4a", dark="7c4244", light="d98e58", lip="6cbf4b", glow="b9ec6a", under="3d8a4e"),
    dict(earth="4d5a8c", dark="333a66", light="6b7cb4", lip="39b8b0", glow="9df5dc", under="2a7f93"),
    dict(earth="7b6a92", dark="4d3f68", light="a192b4", lip="c6bcd8", glow="fff3f0", under="8f80a8"),
]
COLUMNS = 32


def tiles(sheet, t, look):
    """Sixteen edge shapes (bits: open above, below, left, right), then details."""
    rng = sheet.rng
    for mask in range(20):
        sheet.area(mask * 16, t * 32, 16, 16)
        edges = mask if mask < 16 else 0
        sheet.rect(0, 0, 16, 16, look["earth"])
        if t == 2:
            for row in range(4):
                for x in range(-4 + row % 2 * 4, 16, 8):
                    sheet.rect(x, row * 4, 7, 3, mix(look["earth"], look["light"], rng.random() * .5))
                sheet.rect(0, row * 4 + 3, 16, 1, look["dark"])
                for x in range(3 + row % 2 * 4, 16, 8):
                    sheet.rect(x, row * 4, 1, 3, look["dark"])
        else:
            sheet.speckle(0, 0, 16, 16, [look["dark"], look["light"]], 9, (2, 1))
            if mask > 16:
                x, y = rng.randrange(3, 10), rng.randrange(3, 10)
                sheet.oval(x, y, 3, 2, look["dark"])
                sheet.oval(x, y - 1, 2, 1, look["light"])
        if edges & 2:
            sheet.rect(0, 14, 16, 2, look["dark"])
        if edges & 4:
            sheet.rect(0, 0, 2, 16, look["dark"])
            sheet.rect(2, 0, 1, 16, look["light"])
        if edges & 8:
            sheet.rect(14, 0, 2, 16, look["dark"])
        if edges & 1:
            sheet.rect(0, 0, 16, 5, look["lip"])
            sheet.rect(0, 0, 16, 2, look["glow"])
            for x in range(0, 16, 2):
                sheet.rect(x, 5, 2, rng.randrange(1, 4) if t < 2 else 1, look["lip"] if t < 2 else look["under"])
            for x in range(0, 16, 3):
                sheet.rect(x, 4, 1, 2, look["under"])
    # Decoration for the row of open cells above the ground, drawn as ordinary tiles.
    at = lambda i: sheet.area(i * 16, t * 32 + 16, 16, 16)
    for i in range(3):  # thin platform: left, middle, right
        at(i)
        sheet.rect(0, 0, 16, 6, NIGHT)
        sheet.rect(0 if i else 1, 1, 16 - (i != 1), 2, ["ffce7f", "9df5dc", "ffe0a8"][t])
        sheet.rect(0 if i else 1, 3, 16 - (i != 1), 2, ["b8713f", "3f8fa0", "b05a5a"][t])
        for x in range(3, 16, 6):
            sheet.rect(x, 2, 1, 3, NIGHT)
        if i != 1:
            sheet.rect(2 if i == 0 else 12, 6, 2, 4, NIGHT)
    at(3)  # spikes
    for x in range(0, 16, 4):
        for k in range(7):
            sheet.rect(x + k // 4, 15 - k, 4 - k // 2, 1, ["f2f4ff", "bfe8ff", "ffd0c0"][t] if k > 3 else ["8f96b8", "5a86b0", "a55a6a"][t])
    for i in range(3):  # small plants
        at(4 + i)
        if t == 0:
            for x in (3, 8, 12):
                h = rng.randrange(4, 9)
                sheet.rect(x, 16 - h, 1, h, "3d8a4e")
                sheet.rect(x - 1, 14 - h, 3, 3, ["ff8fa0", "ffe38a", "f4f6ff"][i])
                sheet.dot(x, 15 - h, "df7248")
        elif t == 1:
            for x, h in ((4, 8), (8, 12), (11, 6)):
                tint = ["9df5dc", "ff9de0", "8fc8ff"][i]
                sheet.rect(x, 16 - h, 3, h, mix(tint, "2a3060", .4))
                sheet.rect(x, 16 - h, 1, h, tint)
                sheet.dot(x + 1, 15 - h, CREAM)
        else:
            sheet.rect(7, 5, 2, 11, NIGHT)
            sheet.rect(5, 6, 6, 2, "7a4a4a")
            sheet.oval(7, 3, 2, 2, "ff8a3a")
            sheet.dot(7, 2, CREAM)
    # A tree, a crystal or a banner, two tiles wide and three tall.
    sheet.area(8 * 16, t * 32 + 16, 0, 0)


def big(sheet, x, y, t):
    """Tall decoration, 32 x 48."""
    sheet.area(x, y, 32, 48)
    if t == 0:
        sheet.rect(13, 26, 6, 22, "5c3a3c")
        sheet.rect(15, 26, 2, 22, "9b5f45")
        for dx, dy in ((16, 11), (9, 19), (23, 20), (16, 25)):
            for k, tint in enumerate(("1f4a4a", "2c7a4e", "52a84f", "a5dc5e")):
                sheet.oval(dx - k // 2, dy - k, 9 - 2 * k, 8 - 2 * k, tint)
    elif t == 1:
        for a, w, h, tint in ((4, 9, 26, "3aa8b8"), (17, 11, 40, "7a6ae0"), (12, 7, 17, "e08ad8")):
            sheet.poly([(a, 48), (a, 54 - h), (a + w / 2, 47 - h), (a + w, 54 - h), (a + w, 48)], mix(tint, "1c2050", .35))
            sheet.poly([(a, 48), (a, 54 - h), (a + w / 2, 47 - h), (a + w / 2, 48)], tint)
            sheet.rect(a + 1, 56 - h, 1, h - 12, CREAM)
    else:
        sheet.rect(15, 0, 3, 48, NIGHT)
        sheet.rect(16, 0, 1, 48, "a192b4")
        for y in range(24):
            sheet.rect(18, 3 + y, 12 - (y - 18 if y > 18 else 0) * 2, 1, "c9405a" if y % 8 < 6 else "8f2b4a")
        sheet.oval(23, 12, 3, 3, GOLD)


def backdrop(sheet, y, t):
    """A far picture and a near one with a clear sky. Both repeat after 512 pixels."""
    sheet.area(0, y, 512, 240)
    wave = lambda x, *parts: sum(a * math.sin(math.tau * k * x / 512 + p) for a, k, p in parts)
    rng = sheet.rng
    if t == 0:
        sheet.bands(["4f8fe0", "4f8fe0", "7ab8f0", "a8dcf4", "ffe9c0"], 240)
        sheet.oval(390, 62, 21, 21, "ffeeb0")
        sheet.oval(390, 62, 18, 18, "fffbe0")
        for _ in range(15):
            x, h = rng.randrange(-20, 500), rng.randrange(48, 150)
            for d, tint in ((3, "bcd4f0"), (0, "ffffff")):
                for dx, k in ((-14, 5), (-5, 9), (6, 11), (17, 6)):
                    sheet.oval(x + dx, h + d - k // 2, k + 2, k // 2, tint)
        layers = [("8fb4dc", 150, 16, 3), ("6f9ccc", 172, 12, 5)]
    elif t == 1:
        sheet.bands(["151a3c", "151a3c", "1d2650", "27406e", "2f6484"], 240)
        for _ in range(90):
            x, h = rng.randrange(512), rng.randrange(44, 230)
            sheet.dot(x, h, rng.choice(["6fd6d8", "b48af0", "4a6aa8"]))
        layers = [("1f2f5c", 140, 20, 4), ("22406c", 176, 14, 7)]
        for x in range(0, 512, 23):
            h = 40 + rng.randrange(60)
            sheet.poly([(x, 40), (x + 14, 40), (x + 7, h)], "10142e")
        sheet.rect(0, 0, 512, 41, "10142e")
    else:
        sheet.bands(["2b2450", "2b2450", "4a3570", "8a4a80", "e07a70"], 240)
        for _ in range(26):
            x, h = rng.randrange(-20, 512), rng.randrange(44, 130)
            sheet.oval(x, h, rng.randrange(20, 54), rng.randrange(3, 8), rng.choice(["3b2f62", "54407a", "6d4a84"]))
        layers = [("6a4478", 160, 14, 4), ("4c3566", 186, 10, 6)]
        for x, h in ((60, 70), (92, 100), (240, 86), (330, 60), (356, 96), (470, 78)):
            sheet.rect(x, 210 - h, 20, h, "5a3d70")
            sheet.poly([(x - 3, 210 - h), (x + 23, 210 - h), (x + 10, 184 - h)], "7a4a80")
            sheet.rect(x + 8, 222 - h, 4, 7, "ffd58a")
    for tint, level, swing, k in layers:
        for x in range(512):
            top = int(level + wave(x, (swing, k, k), (swing / 2, k * 2 + 1, 1)))
            sheet.rect(x, top, 1, 240, tint)
            sheet.dot(x, top, mix(tint, "ffffff", .25))
    sheet.area(0, y + 240, 512, 112)
    tint = ["4f9c78", "1a2a50", "38285a"][t]
    for x in range(512):
        top = int(56 + wave(x, (13, 3, 2), (7, 8, .4), (3, 21, 0)))
        sheet.rect(x, top, 1, 112, tint)
        sheet.rect(x, top, 1, 3, mix(tint, ["d8f09a", "5ad0d0", "9a70b0"][t], .5))
    for x in range(10, 512, 37):
        h = 24 + rng.randrange(18)
        at = 62 + rng.randrange(14)
        if t == 0:
            for k in range(3):
                sheet.poly([(x - 9 + k * 2, at - k * 9), (x + 9 - k * 2, at - k * 9), (x, at - 16 - k * 9)], ["35786a", "3f8a70", "4f9c78"][k])
        elif t == 1:
            sheet.poly([(x - 6, at + 9), (x + 6, at + 9), (x + 2, at - h)], "243c68")
        else:
            sheet.rect(x, at - h, 16, h + 20, "2b1f4a")
            for k in (0, 6, 12):
                sheet.rect(x + k, at - h - 4, 4, 5, "2b1f4a")


def sprites(sheet, y):
    """One row of 16-pixel cells, a taller row for the tower, flag and slimes."""
    for i in range(4):
        fox(sheet.area(i * 16, y, 16, 16), 0, 0, i)
        fox(sheet.area(64 + i * 16, y, 16, 16), 0, 0, i, True)
    for i, w in enumerate((5, 4, 1, 4)):  # 8..11 coin
        sheet.area(128 + i * 16, y, 16, 16)
        sheet.oval(7, 8, w, 5, NIGHT)
        sheet.oval(7, 8, max(0, w - 1), 4, GOLD)
        if w > 1:
            sheet.rect(7 - w // 2, 5, 1, 5, CREAM)
    for i in range(2):  # 12, 13 star
        sheet.area(192 + i * 16, y, 16, 16)
        points = [(7.5 + (7.5 if k % 2 == 0 else 3.4) * math.sin(k * math.pi / 5), 8 - (7.5 if k % 2 == 0 else 3.4) * math.cos(k * math.pi / 5)) for k in range(10)]
        sheet.poly(points, ["ffe45a", "fff6b8"][i])
        sheet.outline(0, 0, 16, 16, "a0522d")
    for i in range(2):  # 14, 15 slime
        sheet.area(224 + i * 16, y, 16, 16)
        sheet.oval(7, 11 + i, 7, 5 - i, "6a2f94")
        sheet.oval(7, 10 + i, 6, 4 - i, "c060e0")
        sheet.rect(3, 8 + i, 3, 1, "f0b8ff")
        for x in (4, 9):
            sheet.rect(x, 10 + i, 2, 3, NIGHT)
            sheet.dot(x, 10 + i, "ffffff")
        sheet.rect(0, 16 - 1, 15, 1, "4a1f70")
    for i in range(2):  # 16, 17 bat
        sheet.area(256 + i * 16, y, 16, 16)
        for side in (-1, 1):
            sheet.poly([(8, 8), (8 + side * 8, 3 + i * 7), (8 + side * 6, 10 + i * 3), (8 + side * 3, 9 + i)], "5a3f98")
        sheet.oval(7, 8, 3, 3, "8a5fd0")
        sheet.rect(5, 3, 1, 3, "8a5fd0")
        sheet.rect(10, 3, 1, 3, "8a5fd0")
        sheet.dot(6, 7, "ffe45a")
        sheet.dot(9, 7, "ffe45a")
    for i in range(2):  # 18, 19 spring
        sheet.area(288 + i * 16, y, 16, 16)
        top = 9 if i == 0 else 3
        sheet.rect(2, 14, 12, 2, NIGHT)
        for k in range(top + 3, 14, 2):
            sheet.rect(4 + k // 2 % 2, k, 7, 1, "c8d0e8")
        sheet.rect(1, top, 14, 3, NIGHT)
        sheet.rect(2, top, 12, 2, "ff5a5a")
        sheet.rect(3, top, 5, 1, "ffd0c0")
    sheet.area(320, y, 16, 16)  # 20 heart
    for x in (4, 10):
        sheet.oval(x, 6, 3, 3, "ff4a6a")
    sheet.poly([(1, 7), (14, 7), (7.5, 14.5)], "ff4a6a")
    sheet.rect(3, 4, 2, 2, "ffd0d8")
    sheet.outline(0, 0, 16, 16, "701a3a")
    for i, tint in enumerate(("fff8d8", "ffd070", "ffffff")):  # 21..23 sparks
        sheet.area(336 + i * 16, y, 16, 16)
        for k in range(4):
            a = k * math.pi / 2 + i * .8
            r = 2 + i * 2
            sheet.rect(round(7 + r * math.cos(a)), round(7 + r * math.sin(a)), 2, 2, tint)
    for i in range(2):  # 24-25, 26-27: crumbling and moving platforms, two cells each
        sheet.area(384 + i * 32, y, 32, 16)
        sheet.rect(0, 0, 32 if i else 16, 8, NIGHT)
        sheet.rect(1, 1, 30 if i else 14, 3, "ffd98a" if i else "e8c8a0")
        sheet.rect(1, 4, 30 if i else 14, 3, "d0803f" if i else "a07060")
        for x in ((5, 15, 25) if i else ()):
            sheet.rect(x, 2, 2, 3, NIGHT)
        if not i:
            for x, h in ((4, 3), (5, 5), (9, 2), (10, 4)):
                sheet.dot(x, h, NIGHT)
    y += 16
    for i in range(2):  # flag, 16 x 32
        sheet.area(i * 16, y, 16, 32)
        sheet.rect(3, 2, 2, 30, NIGHT)
        sheet.dot(3, 1, GOLD)
        for k in range(10):
            sheet.rect(5, 3 + k, 10 - abs(k - 5), 1, ("ff5a5a" if k < 6 else "b83a50") if i else ("9aa0b8" if k < 6 else "6a7090"))
        sheet.rect(0, 30, 8, 2, NIGHT)
    for t in range(3):
        big(sheet, 32 + 32 * t, y, t)
    sheet.area(128, y, 48, 64)  # the goal tower
    sheet.rect(8, 24, 32, 40, NIGHT)
    for row in range(10):
        for x in range(-4 + row % 2 * 4, 30, 8):
            sheet.area(137, y, 30, 64)
            sheet.rect(x, 25 + row * 4, 7, 3, ["d8b8a8", "c8a498", "e8ccb4"][(row + x) % 3])
    sheet.area(128, y, 48, 64)
    sheet.rect(16, 46, 16, 18, NIGHT)
    sheet.oval(23, 46, 7, 6, NIGHT)
    sheet.rect(18, 46, 12, 18, "ffd070")
    sheet.oval(23, 46, 5, 4, "ffd070")
    sheet.rect(20, 48, 8, 16, "fff2c0")
    sheet.rect(20, 32, 7, 7, NIGHT)
    sheet.rect(21, 33, 5, 5, "8fe0ff")
    sheet.poly([(3, 26), (45, 26), (24, 4)], NIGHT)
    sheet.poly([(6, 25), (42, 25), (24, 7)], "e0523f")
    sheet.poly([(6, 25), (20, 25), (24, 7)], "ff8a4a")
    sheet.rect(23, 0, 2, 8, NIGHT)
    sheet.rect(25, 0, 9, 5, "ffdd67")


def art():
    sheet = Sheet(512, 1248, 203)
    for t, look in enumerate(THEMES):
        tiles(sheet, t, look)
    sprites(sheet, 96)
    for t in range(3):
        backdrop(sheet, 192 + t * 352, t)
    sheet.save("jump")


def level(screens, theme, name):
    blocks = [[line for line in text.split()] for text in screens]
    tall = max(map(len, blocks))
    grid = [""] * tall
    for block in blocks:
        wide = max(map(len, block))
        # A cave keeps its roof above a short screen, and other levels their sky.
        top = block[0].ljust(wide, ".") if theme == 1 else "." * wide
        block = [top] * (tall - len(block)) + [line.ljust(wide, line[-1] if line[-1] in "#^" else ".") for line in block]
        grid = [a + b for a, b in zip(grid, block)]
    wide = len(grid[0])
    at = lambda c, r: grid[min(r, tall - 1)][c] if 0 <= c < wide and r >= 0 else "#" if theme == 1 or r >= 0 else "."
    find = lambda mark: [(c, r) for c in range(wide) for r in range(tall) if grid[r][c] == mark]
    feet = lambda mark: [[c * 16 + 8, r * 16 + 16] for c, r in find(mark)]
    movers = []
    for c, r in find("m"):
        movers.append([c * 16 + 16, r * 16, (c + grid[r][c:].index("n")) * 16 + 16, r * 16] if "n" in grid[r][c:] else
                      [c * 16 + 16, r * 16, *next(([x * 16 + 16, y * 16] for x, y in find("n") if abs(y - r) < 2))])
    for c, r in find("v"):
        movers.append([c * 16 + 16, r * 16, c * 16 + 16, next(y for x, y in find("w") if x == c) * 16])
    walks = []
    for c, r in find("s"):
        a = b = c
        while at(a - 1, r) not in "#=" and at(a - 1, r + 1) == "#":
            a -= 1
        while at(b + 1, r) not in "#=" and at(b + 1, r + 1) == "#":
            b += 1
        a, b = max(a, c - 5), min(b, c + 5)
        walks.append([a * 16 + 8, b * 16 + 8, r * 16 + 16])
    mask = lambda marks: [sum(1 << r for r in range(tall) if grid[r][c] in marks) for c in range(wide)]
    # The tile rows go on below the map, for tall screens.
    rows, decor = [], []
    for r in range(-24 if theme == 1 else 0, tall + 12):
        row = []
        for c in range(wide):
            mark = at(c, r)
            base_id = 1 + theme * 2 * COLUMNS
            if mark == "#":
                edges = sum(bit for bit, (x, y) in ((1, (c, r - 1)), (2, (c, r + 1)), (4, (c - 1, r)), (8, (c + 1, r))) if at(x, y) != "#")
                row.append(base_id + (edges or [0, 16, 0, 17, 0, 18, 0][(c * 7 + r * 5) % 7]))
            elif mark == "=":
                row.append(base_id + COLUMNS + (0 if at(c - 1, r) != "=" else 2 if at(c + 1, r) != "=" else 1))
            elif mark == "^":
                row.append(base_id + (COLUMNS + 3 if r < tall else 0))
            elif mark == "f":
                row.append(base_id + COLUMNS + 4 + c % 3)
            else:
                row.append(0)
        rows.append(row)
    return {"name": name, "theme": theme, "wide": wide, "tall": tall, "solid": mask("#"), "thin": mask("="),
            "spikes": mask("^"), "start": feet("@")[0], "goal": feet("G")[0], "coins": feet("o"), "stars": feet("*"),
            "hearts": feet("h"), "springs": feet("S"), "crumbles": [[c * 16 + 8, r * 16] for c, r in find("%")],
            "movers": movers, "slimes": walks, "bats": feet("b"), "flags": feet("C"), "trees": feet("t")}, rows


def build():
    art()
    levels, rows, first = [], [], 0
    for screens, name in ((MEADOW, "Meadow Rise"), (HOLLOW, "Crystal Hollow"), (KEEP, "Storm Keep")):
        data, tiles_ = level(screens, len(levels), name)
        # All maps share one tile layer, far enough apart for the tallest screens.
        above = len(tiles_) - data["tall"] - 12
        first = 64 * len(levels)
        rows += [[]] * (first - above - len(rows)) + tiles_
        levels.append({**data, "row": first})
        assert len(data["stars"]) == 3, name
        for x, y in [data["start"], data["goal"], *data["flags"], *data["springs"], *data["trees"]]:
            assert data["solid"][x // 16] >> y // 16 & 1, (name, "nothing stands under", x, y)
    wide = max(len(r) for r in rows)
    rows = [r + [0] * (wide - len(r)) for r in rows]
    scene = base("jump", "cloudstep", "Cloudstep", "Reach the tower", "Move • Jump, hold for higher",
                 sounds=["hop", "boing", "oops", "coin-sound", "light-sound", "splat"], levels=levels)
    scene["atlas"] = "jump-art"
    scene["tilemap"] = {"tile_size": [16, 16], "cell_size": [16, 16], "chunk_size": 16,
                        "layers": [tilemap(16, 16, wide, rows, phase="foreground")]}
    write_scene("jump", scene)
    print("cloudstep", [(d["wide"], d["tall"], len(d["coins"]), len(d["slimes"]) + len(d["bats"])) for d in levels])


if __name__ == "__main__":
    build()
