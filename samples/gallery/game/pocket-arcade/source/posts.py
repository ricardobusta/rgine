"""Paint the islands of Twin Posts, their huts and soldiers, and write the scene."""
import math
import random

from pixels import CREAM, GOLD, NIGHT, Sheet, base, mix, rgb, write_scene

WIDE, TALL, PLAY = 400, 300, (256, 180)
SIDES = {"n": 0, "me": 1, "foe": 2}
# A post is x, y, kind, owner and soldiers. Kinds: camp, fort, tower and gold.
# `half` is mirrored through the middle, and its owner changes sides. Roads name posts by
# number, and "m" marks the mirrored one.
MAPS = [
    {"name": "First Landing", "wait": 200, "delay": 800, "seed": 1,
     "half": [(34, 90, "fort", "me", 14), (84, 46, "camp", "n", 5), (84, 134, "camp", "n", 5), (128, 30, "gold", "n", 8)],
     "roads": ["0-1", "0-2", "1-3", "2-3m", "1-2"]},
    {"name": "Old Bridge", "wait": 175, "delay": 600, "seed": 2,
     "half": [(30, 138, "fort", "me", 12), (72, 98, "camp", "n", 5), (92, 150, "camp", "n", 7), (46, 48, "tower", "n", 7), (104, 40, "gold", "n", 10)],
     "roads": ["0-1", "0-2", "1-3", "3-4", "1-4", "4-4m", "2-4m"]},
    {"name": "The Ring", "wait": 150, "delay": 480, "seed": 3,
     "half": [(26, 90, "fort", "me", 12), (62, 38, "camp", "n", 6), (62, 142, "camp", "n", 6), (128, 26, "gold", "n", 10), (80, 90, "camp", "n", 9)],
     "middle": [(128, 90, "tower", "n", 14)],
     "roads": ["0-1", "0-2", "0-4", "1-3", "2-3m", "4-10", "3-10", "1-4", "2-4"]},
    {"name": "Long Coast", "wait": 130, "delay": 420, "seed": 4,
     "half": [(28, 30, "fort", "me", 14), (76, 28, "camp", "n", 6), (28, 88, "camp", "n", 6), (80, 80, "tower", "n", 9), (36, 146, "camp", "n", 8), (90, 142, "gold", "n", 12)],
     "roads": ["0-1", "0-2", "1-3", "2-3", "2-4", "4-5", "3-5", "1-5m", "3-3m"]},
    {"name": "Storm Castle", "wait": 125, "delay": 640, "seed": 5,
     "posts": [(28, 90, "fort", "me", 26), (66, 36, "camp", "n", 6), (66, 146, "camp", "n", 6), (100, 90, "tower", "n", 10), (124, 30, "camp", "n", 9), (124, 152, "camp", "n", 9),
               (178, 42, "gold", "n", 18), (178, 140, "gold", "n", 20), (226, 90, "fort", "foe", 18), (172, 92, "camp", "foe", 6)],
     "roads": ["0-1", "0-2", "0-3", "1-4", "2-5", "3-4", "3-5", "4-6", "5-7", "6-8", "7-8", "8-9", "3-9"]},
]


def layout(spec):
    if "posts" in spec:
        posts = list(spec["posts"])
        return posts, [tuple(map(int, r.split("-"))) for r in spec["roads"]]
    half = spec["half"]
    n = len(half)
    posts = half + [(PLAY[0] - x, PLAY[1] - y, kind, {"me": "foe"}.get(owner, owner), men) for x, y, kind, owner, men in half] + spec.get("middle", [])
    roads = set()
    for road in spec["roads"]:
        a, b = (int(v.rstrip("m")) + (n if v.endswith("m") else 0) for v in road.split("-"))
        turn = lambda k: k if k >= 2 * n else (k + n) % (2 * n)
        roads |= {tuple(sorted((a, b))), tuple(sorted((turn(a), turn(b))))}
    return posts, sorted(roads)


def paint(sheet, spec, left, top):
    posts, roads = layout(spec)
    rng = random.Random(spec["seed"])
    ox, oy = (WIDE - PLAY[0]) // 2, (TALL - PLAY[1]) // 2
    sheet.area(left, top, WIDE, TALL)
    spots = [(x + ox, y + oy, 25 if kind != "fort" else 30) for x, y, kind, *_ in posts]
    lines = [(spots[a][:2], spots[b][:2]) for a, b in roads]
    extra = [(rng.randrange(40, WIDE - 40), rng.randrange(20, TALL - 20), rng.randrange(8, 20)) for _ in range(9)]
    extra = [e for e in extra if min(math.dist(e[:2], s[:2]) for s in spots) > 48]

    def height(x, y):
        """Above 0 is land. Islands have uneven edges."""
        wave = 2.4 * math.sin(x * .21 + y * .09 + spec["seed"]) + 2 * math.sin(y * .24 - x * .06)
        return max(r - math.hypot((x - a) * .9, (y - b) * 1.08) for a, b, r in spots + extra) + wave

    def road(x, y):
        best = 99
        for (a, b), (c, d) in lines:
            dx, dy = c - a, d - b
            t = min(1, max(0, ((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)))
            best = min(best, math.hypot(x - a - t * dx, y - b - t * dy))
        return best
    grass = ("6ebe5a", "62b04e", "84d068")
    levels = {}
    for y in range(TALL):
        for x in range(WIDE):
            h = height(x, y)
            levels[x, y] = h
            noise = (x * 7919 ^ y * 104729 ^ (x * y) * 31) >> 3 & 31
            edge = min(x, y, WIDE - 1 - x, TALL - 1 - y)
            if h > 3.5:
                color = rgb(grass[2 if noise == 2 else 1 if noise < 5 or h < 5 else 0])
            elif h > 0:
                color = rgb("f0dc9c" if noise > 3 else "dcc080")
            elif h > -4 and height(x, y - 5) > 0:
                color = rgb("b08a58" if h > -2.4 else "8a6a4c")  # the bank below an island
            elif h > -9:
                color = rgb("5ac0d8" if (h + noise * .05) > -6 else "44a8cc")
            else:
                color = rgb("3a98c4" if (y % 11 == 3 and (x + y * 3) % 29 < 6) and edge > 0 else "3088b8")
            sheet.dot(x, y, color)
    for (a, b), (c, d) in lines:
        size = math.hypot(c - a, d - b)
        ux, uy = (c - a) / size, (d - b) / size
        for k in range(int(size)):
            x, y = a + ux * k, b + uy * k
            wet = levels[round(x), round(y)] < 1
            for v in range(-4, 5):
                px, py = round(x - uy * v), round(y + ux * v)
                if wet and abs(v) < 4:
                    sheet.dot(px, py, "5c3f34" if abs(v) == 3 else "b47a48" if k % 4 else "7c5038")
                    if v == 3:
                        sheet.dot(px, py + 1, "2a6a90")
                elif not wet and abs(v) < 3:
                    sheet.dot(px, py, "e2c684" if (px * 5 + py * 3) % 7 else "cca866")
    things = []
    for _ in range(900):
        x, y = rng.randrange(6, WIDE - 6), rng.randrange(14, TALL - 4)
        if levels[x, y] > 5 and road(x, y) > 8 and min(math.hypot(x - a, (y - b - 2) * 1.2) for a, b, _ in spots) > 17 and all(math.dist((x, y), t) > 6 for t in things):
            things.append((x, y))
    for x, y in sorted(things, key=lambda t: t[1]):
        pick = rng.random()
        if pick < .55:
            sheet.oval(x + 1, y, 4, 1, "4a9040")
            sheet.rect(x, y - 3, 2, 4, "6a4438")
            sheet.poly([(x - 5, y - 2), (x + 1, y - 13), (x + 7, y - 2)], "1f5a48")
            sheet.poly([(x - 4, y - 3), (x + 1, y - 12), (x + 6, y - 3)], "2f8a58")
            sheet.poly([(x - 3, y - 4), (x + 1, y - 12), (x, y - 4)], "58b868")
        elif pick < .8:
            sheet.oval(x, y - 3, 4, 3, "2a6a4a")
            sheet.oval(x, y - 4, 3, 2, "4aa858")
            sheet.dot(x - 1, y - 5, "a0e080")
        elif pick < .9:
            sheet.oval(x, y - 1, 3, 2, "7a7488")
            sheet.oval(x, y - 2, 2, 1, "b4b0c0")
        else:
            for k in range(3):
                sheet.dot(x + k * 2 - 2, y - k % 2, ("ffffff", "ffd84a", "ff8ab0")[(x + k) % 3])
    kinds = ["camp", "fort", "tower", "gold"]
    return {"name": spec["name"], "wait": spec["wait"], "delay": spec["delay"], "at": [left, top],
            "posts": [[x, y, kinds.index(kind), SIDES[owner], men] for x, y, kind, owner, men in posts], "roads": [list(r) for r in roads]}


TINTS = [("a8a4b0", "dcd8e0", "78748a"), ("f0782c", "ffb05a", "b04a28"), ("5a6ae0", "94a8ff", "3a3f9c")]


def hut(sheet, kind, side):
    """One building of 36 x 36 pixels. It stands on row 30."""
    main, light, dark = TINTS[side]
    ox = 18
    sheet.oval(ox, 29, 13, 4, "3f7a3c")
    if kind == 0:  # tent
        sheet.poly([(5, 30), (18, 9), (32, 30)], NIGHT)
        sheet.poly([(7, 29), (18, 11), (30, 29)], main)
        sheet.poly([(7, 29), (18, 11), (15, 29)], light)
        sheet.poly([(15, 29), (18, 18), (22, 29)], NIGHT)
        sheet.rect(17, 3, 2, 8, NIGHT)
        sheet.poly([(19, 3), (27, 5), (19, 9)], light)
    elif kind == 1:  # fort
        sheet.rect(3, 13, 30, 18, NIGHT)
        sheet.rect(4, 14, 28, 16, "d8c8b0")
        for y in range(16, 30, 4):
            for x in range(4 + y % 8 // 2, 32, 8):
                sheet.rect(x, y, 6, 1, "b8a48c")
        for x in (3, 25):
            sheet.rect(x, 7, 8, 24, NIGHT)
            sheet.rect(x + 1, 8, 6, 22, "ecdcc4")
            sheet.poly([(x - 1, 8), (x + 4, 0), (x + 9, 8)], NIGHT)
            sheet.poly([(x, 7), (x + 4, 1), (x + 8, 7)], main)
            sheet.rect(x + 3, 13, 2, 4, NIGHT)
        sheet.rect(11, 11, 14, 4, main)
        sheet.rect(11, 11, 14, 1, light)
        sheet.rect(14, 20, 8, 11, NIGHT)
        sheet.rect(15, 21, 6, 10, dark)
    elif kind == 2:  # tower
        sheet.poly([(10, 31), (12, 10), (24, 10), (27, 31)], NIGHT)
        sheet.poly([(11, 30), (13, 10), (23, 10), (26, 30)], "a87850")
        for y in range(13, 30, 5):
            sheet.rect(12, y, 13, 1, "7c5238")
        sheet.rect(8, 6, 21, 7, NIGHT)
        sheet.rect(9, 7, 19, 5, main)
        sheet.rect(9, 7, 19, 1, light)
        for x in (8, 15, 22):
            sheet.rect(x, 3, 6, 5, NIGHT)
            sheet.rect(x + 1, 4, 4, 4, light)
        sheet.rect(16, 23, 5, 8, NIGHT)
    else:  # gold post, a tall banner on steps
        sheet.rect(6, 25, 25, 6, NIGHT)
        sheet.rect(7, 26, 23, 4, "e8d8c0")
        sheet.rect(10, 21, 17, 5, NIGHT)
        sheet.rect(11, 22, 15, 4, "fff0d8")
        sheet.rect(16, 1, 4, 21, NIGHT)
        sheet.rect(17, 2, 2, 20, GOLD)
        sheet.poly([(20, 2), (34, 2), (30, 8), (34, 14), (20, 14)], NIGHT)
        sheet.poly([(20, 3), (32, 3), (28, 8), (32, 13), (20, 13)], main)
        sheet.rect(20, 3, 11, 2, light)
        sheet.oval(18, 1, 2, 2, NIGHT)
        sheet.oval(18, 1, 1, 1, "ffe890")
        for x in (8, 26):
            sheet.rect(x, 18, 3, 7, NIGHT)
            sheet.rect(x + 1, 19, 1, 5, GOLD)


def main():
    sheet = Sheet(1648, 720)
    levels = [paint(sheet, spec, i % 4 * WIDE, i // 4 * TALL) for i, spec in enumerate(MAPS)]
    ox, oy = WIDE, TALL
    for kind in range(4):
        for side in range(3):
            sheet.area(ox + (kind * 3 + side) * 36, oy, 36, 36)
            hut(sheet, kind, side)
    for side in (1, 2):  # soldiers of 10 x 11 pixels, two steps
        main_, light, dark = TINTS[side]
        for step in range(2):
            sheet.area(ox + ((side - 1) * 2 + step) * 10, oy + 40, 10, 11)
            sheet.rect(2, 2, 6, 7, NIGHT)
            sheet.rect(3, 6, 4, 3, dark)
            sheet.rect(3, 3, 4, 3, light)
            sheet.dot(3, 1 + (side == 2), NIGHT)
            sheet.dot(6, 1 + (side == 2), NIGHT)
            sheet.dot(4, 4, NIGHT)
            sheet.dot(6, 4, NIGHT)
            sheet.rect(2 + step * 3, 9, 2, 2, NIGHT)
            sheet.rect(6 - step, 9, 2, 1, NIGHT)
            sheet.rect(8, 1, 1, 8, "fff2dc")
    font = ("111101101101111", "010110010010111", "111001111100111", "111001111001111", "101101111001001",
            "111100111001111", "111100111101111", "111001001010010", "111101111101111", "111101111001111")
    for side in range(3):
        for n, bits in enumerate(font):
            sheet.area(ox + n * 6 + side * 64, oy + 54, 6, 9)
            sheet.rect(0, 0, 6, 9, NIGHT)
            for k, bit in enumerate(bits):
                if bit == "1":
                    sheet.dot(1 + k % 3, 2 + k // 3, ("e8e4f0", "ffd08a", "c4d0ff")[side])
    for i, tint in enumerate((CREAM, GOLD)):  # cursor and selection, 40 x 40
        for step in range(2):
            sheet.area(ox + (i * 2 + step) * 40, oy + 66, 40, 40)
            r = 17 + step
            for a in range(240):
                t = a / 240 * math.tau
                if i == 1 or int(t / math.tau * 16 + step) % 2:
                    for w in range(3):
                        sheet.dot(round(19.5 + (r - w) * math.cos(t)), round(21 + (r - w) * .72 * math.sin(t)), NIGHT if w != 1 else tint)
    for i in range(3):  # puffs
        sheet.area(ox + 200 + i * 16, oy + 40, 16, 16)
        for k in range(5):
            r = 1 + i * 2
            sheet.oval(round(7 + r * math.cos(k * 1.26)), round(7 + r * math.sin(k * 1.26)), 2 - i // 2, 2 - i // 2, ("ffffff", "ffe8b0", "e0c0a0")[i])
    sheet.area(ox + 250, oy + 40, 8, 8)  # an arrow from a tower
    sheet.rect(1, 1, 4, 4, NIGHT)
    sheet.rect(2, 2, 2, 2, "fff2a0")
    sheet.area(ox + 264, oy + 40, 8, 4)  # dot of a chosen road
    sheet.rect(1, 0, 4, 4, NIGHT)
    sheet.rect(2, 1, 2, 2, GOLD)
    sheet.area(ox + 480, oy, 64, 66)  # open sea
    for y in range(66):
        for x in range(64):
            sheet.dot(x, y, "3a98c4" if y % 11 == 3 and (x + y // 11 * 22) % 32 < 6 else "3088b8")
    for i, tint in enumerate(("f0782c", "5a6ae0")):  # the bar while a side holds both golds
        sheet.area(ox + 280 + i * 100, oy + 54, 100, 8)
        sheet.rect(0, 0, 100, 8, NIGHT)
        sheet.rect(1, 1, 98, 6, tint)
        sheet.rect(1, 1, 98, 2, mix(tint, "ffffff", .4))
    sheet.area(ox + 280, oy + 66, 100, 8)
    sheet.rect(0, 0, 100, 8, NIGHT)
    sheet.rect(1, 1, 98, 6, "3a3654")
    sheet.save("command")
    scene = base("command", "posts", "Twin Posts", "Hold both gold posts", "Pick a post, then where to go",
                 sounds=["turn", "shot", "splat", "light-sound", "oops", "march"], levels=levels)
    scene["atlas"] = "command-art"
    scene["data"]["art"] = [ox, oy]
    scene["free_mouse"] = True
    write_scene("command", scene)
    print("posts", [len(level["posts"]) for level in levels])


if __name__ == "__main__":
    main()
