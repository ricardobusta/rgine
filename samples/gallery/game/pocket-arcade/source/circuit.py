"""Paint the three circuits of Pine Circuit, their cars and the scene."""
import math
import random

from pixels import CREAM, NIGHT, Sheet, base, mix, rgb, write_scene
from tracks import CARS, curve, gap, overlay, turning

WIDE, TALL, STEP, HALF = 1024, 896, 16, 30
# Each circuit: its corners, then boost pads and puddles as (sample, offset from the middle).
CIRCUITS = [
    {"name": "Pine Woods", "laps": 3, "pace": .92,
     "points": [(170, 560), (165, 330), (260, 160), (460, 130), (600, 220), (610, 380), (740, 440), (870, 540), (850, 720), (690, 780),
                (520, 690), (400, 740), (260, 780)],
     "boosts": [(30, -12), (92, 10), (118, 0)], "puddles": [(56, 14), (112, -12)], "lakes": [(420, 440, 120, 90), (840, 230, 80, 56)],
     "ground": ("5aa84e", "68b858", "4c9848"), "road": "5b5a6e", "dirt": "b08a5a", "tree": ("1c6a50", "2f8a58", "5ab868"), "water": ("3f86c8", "58a4dc")},
    {"name": "Lakeside", "laps": 3, "pace": .98,
     "points": [(140, 480), (150, 230), (300, 120), (440, 230), (560, 330), (690, 220), (830, 130), (910, 290), (860, 450), (690, 500),
                (650, 630), (780, 670), (800, 780), (640, 810), (460, 770), (430, 590), (330, 560), (270, 700), (170, 660)],
     "boosts": [(24, 10), (72, -10), (118, 8), (150, -8)], "puddles": [(46, -12), (84, 12), (136, 12)], "lakes": [(340, 390, 120, 74), (890, 610, 70, 80), (620, 110, 90, 50)],
     "ground": ("d8a850", "e4b860", "c89444"), "road": "6a5f68", "dirt": "a87048", "tree": ("a8482c", "d8703a", "f0a048"), "water": ("2f9aa8", "4cc0c4")},
    {"name": "Snow Pass", "laps": 3, "pace": 1.02,
     "points": [(130, 640), (130, 420), (240, 300), (150, 170), (280, 100), (420, 190), (420, 370), (330, 500), (430, 610), (580, 540),
                (570, 340), (600, 150), (750, 110), (760, 280), (900, 340), (830, 470), (900, 610), (850, 750), (700, 790),
                (560, 730), (380, 790), (200, 780)],
     "boosts": [(20, 0), (66, 10), (104, -10), (160, 0)], "puddles": [(40, 12), (82, -10), (126, 10), (182, -12), (204, 12)], "lakes": [(690, 420, 48, 40), (250, 640, 56, 50)],
     "ground": ("d4e4f4", "e4f0fa", "bcd0ea"), "road": "566080", "dirt": "9aacc8", "tree": ("28587a", "4a8aa0", "f4fbff"), "water": ("6aa8d8", "a4d4f0")},
]


def paint(sheet, circuit, number):
    line = curve(circuit["points"], STEP)
    near = gap(line, 14)
    assert near > 2 * HALF + 40, (circuit["name"], near)
    bends = turning(line)
    rng = random.Random(number + 3)
    n = len(line)
    ways = [(line[(i + 1) % n][0] - line[i][0], line[(i + 1) % n][1] - line[i][1]) for i in range(n)]
    buckets = {}
    for i, (x, y) in enumerate(line):
        for a in range(int(x - 72) >> 5, (int(x + 72) >> 5) + 1):
            for b in range(int(y - 72) >> 5, (int(y + 72) >> 5) + 1):
                buckets.setdefault((a, b), []).append(i)

    def place(x, y):
        """Distance to the middle, signed offset, and position along the line."""
        best = (99, 0, 0)
        for i in buckets.get((x >> 5, y >> 5), ()):
            (px, py), (wx, wy) = line[i], ways[i]
            dx, dy = x - px, y - py
            size = wx * wx + wy * wy
            t = min(1, max(0, (dx * wx + dy * wy) / size))
            d = math.hypot(dx - t * wx, dy - t * wy)
            if d < best[0]:
                best = (d, d if wx * dy - wy * dx > 0 else -d, i + t)
        return best

    sheet.area(number % 2 * WIDE, number // 2 * TALL, WIDE, TALL)
    grass = [rgb(c) for c in circuit["ground"]]
    road, dirt = circuit["road"], circuit["dirt"]
    shades = [mix(road, "ffffff", .03 * k) for k in range(3)] + [mix(road, NIGHT, .18)]
    waves = [rgb(c) for c in circuit["water"]]
    shore = mix(dirt, CREAM, .4)
    lakes = circuit["lakes"]

    def lake(x, y):
        return min(math.hypot((x - a) / w, (y - b) / h) + .07 * math.sin(math.atan2(y - b, x - a) * 5 + a) for a, b, w, h in lakes)
    for y in range(TALL):
        for x in range(WIDE):
            d, side, along = place(x, y)
            noise = (x * 7919 ^ y * 104729 ^ (x * y) * 31) >> 3 & 31
            if d < HALF - 5:
                color = shades[3 if noise == 0 else noise % 3 if noise < 9 else 1]
                if d < 1 and along % 4 < 1.6:
                    color = mix(road, CREAM, .55)
            elif d < HALF:
                sharp = abs(bends[int(along) % n]) > .006
                color = rgb(("d8485a", "fff2dc")[int(along * 2) % 2]) if sharp else rgb("e8e0d0") if d < HALF - 3 else shades[3]
            elif d < HALF + 7 + noise % 4:
                color = mix(dirt, NIGHT, .12) if noise == 5 else rgb(dirt)
            else:
                wet = lake(x, y)
                if wet < 1 and d > HALF + 14:
                    color = waves[1] if (y % 9 == 0 and (x + y * 5) % 23 < 7) or wet > .95 else waves[0]
                elif wet < 1.07 and d > HALF + 12:
                    color = shore
                else:
                    patch = math.sin(x * .021 + number) + math.sin(y * .027 + x * .008)
                    color = grass[1 if patch + noise * .02 > .9 else 0]
                    if noise == 1:
                        color = grass[2]
            sheet.dot(x, y, color)

    def spot(i, side):
        i = round(i) % n
        (x, y), (wx, wy) = line[i], ways[i]
        size = math.hypot(wx, wy)
        return x - wy / size * side, y + wx / size * side, wx / size, wy / size

    # The start line, boost pads and puddles.
    for j in range(-HALF + 5, HALF - 4):
        for k in range(-5, 5):
            x, y, wx, wy = spot(0, j)
            sheet.dot(round(x + wx * k), round(y + wy * k), CREAM if (j // 5 + k // 5) % 2 else NIGHT)
    marks = {"boosts": [], "puddles": []}
    for i, side in circuit["boosts"]:
        # Move each pad to the start of the straightest part nearby.
        i = min(range(i - 9, i + 10), key=lambda k: sum(abs(bends[(k + j) % n]) for j in range(-1, 7)))
        x, y, wx, wy = spot(i, side)
        marks["boosts"].append([round(x), round(y)])
        for u in range(-24, 25):
            for v in range(-20, 21):
                a, b = u / 2, v / 2
                stripe = (a + abs(b) * .9) % 8
                sheet.dot(round(x + wx * a - wy * b), round(y + wy * a + wx * b), "ffe07a" if stripe < 3.5 else "f0722c")
    for i, side in circuit["puddles"]:
        x, y, *_ = spot(i, side)
        marks["puddles"].append([round(x), round(y)])
        icy = number == 2
        sheet.oval(round(x), round(y), 13, 9, mix(road, NIGHT, .3))
        sheet.oval(round(x), round(y), 12, 8, "a8dcf4" if icy else "4a7ab0")
        sheet.oval(round(x) - 3, round(y) - 3, 5, 2, "e8faff" if icy else "8ab8dc")

    # Trees and stones stand where no car can reach them.
    things = []
    for y in range(6, TALL + 20, 17):
        for x in range(4, WIDE, 19):
            px, py = x + rng.randrange(-6, 7), y + rng.randrange(-5, 6)
            d = min(place(min(WIDE - 1, max(0, px)), min(TALL - 1, max(0, py - k)))[0] for k in (0, 8, 16))
            if d > HALF + 26 and lake(px, py - 4) > 1.16 and rng.random() < (.9 if d > 80 else .55):
                things.append((py, px))
    dark, mid, light = circuit["tree"]
    for y, x in sorted(things):
        if rng.random() < .07:
            sheet.oval(x, y - 4, 7, 5, mix(dirt, NIGHT, .6))
            sheet.oval(x, y - 5, 6, 4, "a09aa8")
            sheet.oval(x - 2, y - 7, 3, 1, "d0ccd4")
            continue
        for a in range(-9, 10):  # shadow
            for b in range(-3, 4):
                if (a / 9) ** 2 + (b / 3.4) ** 2 < 1 and 0 <= x + a + 3 < WIDE and 0 <= y + b < TALL:
                    sheet.dot(x + a + 3, y + b, mix(sheet.get(x + a + 3, y + b)[:3], NIGHT, .3))
        sheet.rect(x - 1, y - 5, 3, 6, "5a3a3a")
        for k, (low, w) in enumerate(((3, 9), (9, 7), (15, 5))):
            top = 9 if k < 2 else 8
            sheet.poly([(x - w, y - low), (x + .5, y - low - top - 1), (x + w + 1, y - low)], mix(dark, NIGHT, .45))
            sheet.poly([(x - w + 1, y - low - 1), (x + .5, y - low - top), (x + w, y - low - 1)], mid)
            sheet.poly([(x - w + 2, y - low - 2), (x + .5, y - low - top), (x, y - low - 2)], light)
            sheet.rect(x - w + 1, y - low - 1, 2 * w - 1, 1, dark)
    # A stand full of fans beside the start line.
    x, y, *_ = spot(4, 0)
    cx, cy = round(x) - HALF - 60, round(y) - 30
    sheet.rect(cx, cy, 34, 74, NIGHT)
    for row in range(4):
        sheet.rect(cx + 1 + row * 8, cy + 1, 8, 72, ("c8ccdc", "a8aec4", "8890ac", "6a7294")[row])
        for k in range(9):
            tone = rng.choice(("ff8a3a", "ffe07a", "5ab8ff", "f06a8a", "a0e070"))
            sheet.rect(cx + 2 + row * 8, cy + 3 + k * 8, 4, 4, NIGHT)
            sheet.rect(cx + 3 + row * 8, cy + 3 + k * 8, 3, 3, tone)
    # Rivals brake where the road bends, a little before the corner.
    ease = []
    for i in range(n):
        bend = max(abs(bends[(i + k) % n]) for k in range(-1, 5))
        ease.append(round(1 - min(.24, max(0, bend - .007) * 18), 3))
    return {"name": circuit["name"], "laps": circuit["laps"], "pace": circuit["pace"], "at": [number % 2 * WIDE, number // 2 * TALL],
            "line": [[round(x, 1), round(y, 1)] for x, y in line], "ease": ease, "boosts": marks["boosts"], "puddles": marks["puddles"]}


def car(u, v, paint_, head):
    """The colour of a small car seen from above. `v` points forward."""
    a = abs(u)
    if a > 5.2 and a < 7.4 and (3.2 < v < 7.4 or -8 < v < -3.4):
        return NIGHT
    nose = 4.6 if v > 5 else 5.6
    if a > nose or v > 10 or v < -9.5:
        return None
    if v < -7.6:
        return mix(paint_, NIGHT, .35)  # spoiler
    if math.hypot(u, v + .5) < 3.4:
        return CREAM if v > 1.2 and a < 1.8 else head
    if v > 8 and 2 < a < 4.4:
        return "fff2a0"
    if a < 1.2 and v > 3:
        return CREAM
    return mix(paint_, "ffffff", .25) if u < -3.4 else paint_


def cars(sheet, x0, y0):
    """Four cars in 32 directions, in cells of 24 pixels."""
    for row, (tint, head) in enumerate(CARS):
        for k in range(32):
            sheet.area(x0 + k * 24, y0 + row * 24, 24, 24)
            s, c = math.sin(k * math.tau / 32), math.cos(k * math.tau / 32)
            for j in range(24):
                for i in range(24):
                    dx, dy = i - 11.5, j - 11.5
                    color = car(dx * c + dy * s, dx * s - dy * c, tint, head)
                    if color:
                        sheet.dot(i, j, color)
            sheet.outline(0, 0, 24, 24, NIGHT)


def main():
    sheet = Sheet(2 * WIDE, 2 * TALL)
    levels = [paint(sheet, circuit, i) for i, circuit in enumerate(CIRCUITS)]
    x0, y0 = WIDE, TALL
    cars(sheet, x0, y0)
    for i, tint in enumerate(("ffffff", "e8d8c0", "c0a890")):  # dust
        sheet.area(x0 + i * 16, y0 + 96, 16, 16)
        for k in range(5):
            r = 1 + i * 2
            sheet.oval(round(7 + r * math.cos(k * 1.26)), round(7 + r * math.sin(k * 1.26)), 2 - i // 2, 2 - i // 2, tint)
    overlay(sheet, x0, y0 + 96, [[(x / 16, y / 16) for x, y in curve(c["points"], 8)] for c in CIRCUITS], [c["ground"][0] for c in CIRCUITS])
    sheet.save("drive")
    scene = base("drive", "circuit", "Pine Circuit", "Finish first", "Steer • Gas", sounds=["oops", "count-in", "race-start", "rev", "splash", "skid", "lap"], levels=levels)
    scene["atlas"] = "drive-art"
    scene["data"]["car"] = [x0, y0]
    write_scene("drive", scene)
    print("circuit", [len(level["line"]) for level in levels])


if __name__ == "__main__":
    main()
