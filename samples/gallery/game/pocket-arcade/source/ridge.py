"""Build the three hill tracks of Ridge Rush, its cars and the scene."""
import math
import random
import sys

from pixels import ARCADE, Sheet, base, write_scene
from tracks import CARS, curve, gap, overlay, turning

sys.path.insert(0, str(ARCADE.parent / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

STEP, HALF, EDGE, SCALE = 4, 4.2, 144, 1.22
# Corners are x, z and height. Boosts are (sample, offset). Coins stand in rows of (first sample, offset, count).
TRACKS = [
    {"name": "Dusty Canyon", "laps": 3, "pace": .9, "kind": "canyon",
     "points": [(-82, 25, 0), (-84, -25, 2), (-62, -72, 7), (-10, -84, 12), (28, -56, 7), (62, -72, 5), (90, -34, 8), (74, 12, 13),
                (28, 8, 8), (12, 44, 3), (40, 78, 1), (-8, 88, 0), (-46, 68, 4), (-66, 62, 2)],
     "boosts": [(18, 0), (66, 2)], "coins": [(8, -2, 5), (34, 2, 5), (56, -2, 5), (92, 0, 5), (112, 2, 4)],
     "ground": ("d8844a", "c06a3c", "e8a860"), "cliff": ("a84c34", "c4683e", "8a3c34"), "road": ("5c4a5a", "63505f"), "side": "b8703e"},
    {"name": "Cedar Hills", "laps": 3, "pace": .96, "kind": "hills",
     "points": [(-90, 0, 2), (-84, -48, 8), (-48, -86, 3), (-14, -60, 9), (12, -30, 4), (44, -44, 10), (52, -84, 5), (92, -72, 1), (88, -22, 7),
                (62, 10, 14), (84, 50, 8), (54, 86, 2), (14, 70, 7), (6, 30, 11), (-30, 14, 5), (-34, 56, 9), (-62, 86, 3), (-90, 50, 0)],
     "boosts": [(14, 0), (58, -2), (112, 2)], "coins": [(6, 2, 5), (26, -2, 5), (48, 0, 5), (74, 2, 5), (98, -2, 5), (128, 0, 5)],
     "ground": ("6aa84e", "5a9446", "86bc58"), "cliff": ("8a7a5a", "7a6a50", "9a8a64"), "road": ("56566a", "5e5e72"), "side": "a08a5a"},
    {"name": "Frozen Crown", "laps": 3, "pace": .95, "kind": "snow",
     "points": [(-60, 84, 0), (-92, 60, 5), (-86, 16, 12), (-50, 14, 17), (-46, -24, 10), (-88, -42, 5), (-80, -86, 11), (-34, -80, 19), (-8, -50, 12),
                (10, -86, 6), (54, -92, 13), (90, -64, 21), (72, -28, 14), (28, -20, 8), (26, 16, 14), (72, 14, 20), (94, 50, 12), (66, 84, 5),
                (26, 70, 9), (-4, 48, 8), (-28, 72, 3)],
     "boosts": [(20, 0), (70, 2), (120, -2)], "coins": [(8, 0, 5), (30, 2, 5), (56, -2, 5), (84, 0, 5), (108, 2, 5), (138, -2, 5), (160, 0, 4)],
     "ground": ("dce8f6", "c4d8f0", "f0f6fc"), "cliff": ("7a88a8", "8c9ab8", "66749a"), "road": ("4c5878", "546082"), "side": "a8bcd8"},
]


def smooth(t):
    t = min(1, max(0, t))
    return t * t * (3 - 2 * t)


def track(number, spec):
    mesh, rng = Mesh(), random.Random(number + 9)
    line = curve([(x * SCALE, z * SCALE, y * 1.2) for x, z, y in spec["points"]], STEP, 18)
    n = len(line)
    assert gap(line, 12) > 26, (spec["name"], gap(line, 12))
    bends = turning(line, 2)
    kind = spec["kind"]

    def normal(i):
        a, b = line[(i - 1) % n], line[(i + 1) % n]
        x, z = b[0] - a[0], b[1] - a[1]
        size = math.hypot(x, z)
        return x / size, z / size

    def point(i, side, lift=0.):
        """`side` grows to the right of the driver."""
        (x, z, y), (wx, wz) = line[i % n], normal(i % n)
        return x - wz * side, y + lift, z + wx * side

    def far(x, z):
        """Height of the land away from the road."""
        waves = math.sin(x * .043 + number * 2) * math.cos(z * .051 - number) + .5 * math.sin(x * .09 + z * .07 + number)
        edge = smooth((max(abs(x), abs(z)) - 108) / 36)
        if kind == "canyon":
            step = (waves + 1.5 + edge * 2.4) * 1.6
            return (math.floor(step) + smooth((step % 1 - .7) / .3)) * 7 - 6
        if kind == "hills":
            return waves * 8 + 6 + edge * 14
        return waves * 13 + 10 + edge * 34 + 4 * abs(math.sin(x * .13 + z * .17))

    def land(x, z):
        close = sorted((math.hypot(x - p[0], z - p[1]), p[2]) for p in line)[:6]
        weights = [1 / (d + .5) ** 3 for d, _ in close]
        road = sum(w * h for w, (_, h) in zip(weights, close)) / sum(weights)
        d = close[0][0]
        return road - .9 + (far(x, z) - road + .9) * smooth((d - 12) / 24), d
    cells, size = 46, 2 * EDGE / 46
    grid = [[land(-EDGE + i * size, -EDGE + j * size) for i in range(cells + 1)] for j in range(cells + 1)]
    ground, cliff = [linear(c) for c in spec["ground"]], [linear(c) for c in spec["cliff"]]
    for j in range(cells):
        for i in range(cells):
            x, z = -EDGE + i * size, -EDGE + j * size
            a, b, c, d = (x, grid[j][i][0], z), (x + size, grid[j][i + 1][0], z), (x + size, grid[j + 1][i + 1][0], z + size), (x, grid[j + 1][i][0], z + size)
            for tri in (((a, b, c), (a, c, d)) if (i + j) % 2 else ((a, b, d), (b, c, d))):
                heights = [p[1] for p in tri]
                steep = (max(heights) - min(heights)) / size > (.75 if kind != "snow" else 1.1)
                mesh.face(list(tri), shade(rng.choice(cliff if steep else ground), rng.uniform(.93, 1.05)), (x, -99, z))
    # The road is a band with stripes, kerbs at the corners and soft shoulders.
    road, side = [linear(c) for c in spec["road"]], linear(spec["side"])
    under = lambda i: [line[i % n][0], -99, line[i % n][1]]
    for i in range(n):
        sharp = max(abs(bends[i]), abs(bends[(i + 1) % n])) > .024
        kerb = linear(("d8484a", "fff0d8")[i % 2]) if sharp else linear("f0e4d0")
        strips = [(-HALF + .45, HALF - .45, road[i // 2 % 2], 0), (-HALF, -HALF + .45, kerb, .05), (HALF - .45, HALF, kerb, .05)]
        for a, b, color, lift in strips:
            mesh.face([point(i, a, lift), point(i, b, lift), point(i + 1, b, lift), point(i + 1, a, lift)], color, under(i))
        for a, b in ((-HALF - 6, -HALF), (HALF + 6, HALF)):
            mesh.face([point(i, a, -1.5), point(i, b, 0), point(i + 1, b, 0), point(i + 1, a, -1.5)], side, under(i))
        if i % 2 == 0 and i not in (0, n - 1):
            mesh.face([point(i, -.13, .03), point(i, .13, .03), point(i + 1, .13, .03), point(i + 1, -.13, .03)], linear("d8ccb8"), under(i))
        # Boards warn before sharp corners, on the outside.
        if abs(bends[i]) > .04 and i % 3 == 0:
            out = -1 if bends[i] > 0 else 1
            x, y, z = point(i, out * (HALF + 2.4), -.6)
            wx, wz = normal(i)
            yaw = math.degrees(math.atan2(wx, -wz))
            board = Mesh().box(0, 0, 0, .16, 1.2, .16, "4a3a4a").box(0, 1, 0, 2.1, 1.1, .14, "f4d04a")
            for k in (-.6, 0, .6):
                board.box(k, 1.15, .1, .26, .8, .06, "382a48")
            mesh.add(board.turned((0, 0, 0), y=-yaw).moved(x, y, z))
    # Checks on the start line, an arch above it, and fans.
    for row in range(2):
        for k in range(8):
            a, b = -HALF + .5 + k * .925, -HALF + .5 + (k + 1) * .925
            p, q = [point(0, a, .06), point(0, b, .06)], normal(0)
            shift = lambda v, t: (v[0] + q[0] * t, v[1], v[2] + q[1] * t)
            mesh.face([shift(p[0], row), shift(p[1], row), shift(p[1], row + 1), shift(p[0], row + 1)], linear("fff8e8" if (k + row) % 2 else "28203c"), under(0))
    wx, wz = normal(0)
    yaw = math.degrees(math.atan2(wx, -wz))
    arch = Mesh()
    for s in (-1, 1):
        arch.box(s * (HALF + 1), -.6, 0, .7, 6, .7, "f0e8f4")
        for k in range(3):
            arch.box(s * (HALF + 1), .6 + k * 1.7, 0, .76, .8, .76, "e8443c")
        stand = Mesh().box(0, -1, 0, 3, 1.2, 12, "8a90ac").box(s * .8, .2, 0, 1.5, .8, 12, "a4aac4")
        for k in range(9):
            for row in range(2):
                stand.box(s * (row * 1.4 - .5), .2 + row * .8, -5.3 + k * 1.3, .6, .9, .6, rng.choice(("ff8a3a", "ffe07a", "5ab8ff", "f06a8a", "a0e070")))
        arch.add(stand.moved(s * (HALF + 5), 0, -8))
    arch.box(0, 5.2, 0, 2 * HALF + 3, 1.3, .8, "382a58")
    for k in range(10):
        arch.box(-HALF + .42 + k * .84, 5.45, .42, .42, .8, .08, "fff0c8" if k % 2 else "f0722c")
    mesh.add(arch.turned((0, 0, 0), y=-yaw).moved(line[0][0], line[0][2], line[0][1]))
    for i, offset in spec["boosts"]:
        wx, wz = normal(i)
        for k in range(3):
            for s in (-1, 1):
                at = lambda u, v: (lambda p: (p[0] + wx * v, p[1], p[2] + wz * v))(point(i, offset + s * u, .2))
                mesh.face([at(0, k * 1.2 + .9), at(1.3, k * 1.2), at(1.3, k * 1.2 + .55), at(0, k * 1.2 + 1.45)], linear("ffd84a"), under(i))
        mesh.face([point(i, offset - 1.6, .07), point(i, offset + 1.6, .07), point(i + 1, offset + 1.6, .07), point(i + 1, offset - 1.6, .07)], linear("e85a2c"), under(i))

    # Plants and stones, thicker away from the road.
    def cone(x, y, z, r, h, color, sides=5):
        turn = rng.random() * 6
        ring = [(x + r * math.cos(turn + k * math.tau / sides), y, z + r * math.sin(turn + k * math.tau / sides)) for k in range(sides)]
        for k in range(sides):
            mesh.face([ring[k], ring[(k + 1) % sides], (x, y + h, z)], shade(color, 1 if k % 2 else .88), (x, y, z))
    placed = 0
    while placed < 280:
        x, z = rng.uniform(-EDGE + 4, EDGE - 4), rng.uniform(-EDGE + 4, EDGE - 4)
        y, d = land(x, z)
        if d < 9.5 or d > 60 or d < 13 and rng.random() < .6:
            continue
        placed += 1
        # The mesh is coarser than the function, so plants start below the ground.
        y -= .7
        if kind == "canyon" and rng.random() < .62:
            if rng.random() < .5:
                h, tone = rng.uniform(2, 3.6), linear("4a8a5a")
                mesh.box(x, y, z, .55, h + .7, .55, tone)
                mesh.box(x + .65, y + h * .5, z, .8, .4, .4, tone).box(x + .9, y + h * .5, z, .4, h * .38, .4, tone)
            else:
                cone(x, y, z, rng.uniform(1, 2.6), rng.uniform(1.4, 4), rng.choice(cliff), 5)
        elif rng.random() < .08:
            cone(x, y, z, rng.uniform(1, 1.8), rng.uniform(1.4, 2.4), linear("8a8498"), 5)
        elif kind != "canyon":
            h = rng.uniform(.8, 1.5)
            low, high = (("2a6a4a", "3f8a52") if kind == "hills" else ("3f6a88", "f0f6ff"))
            if kind == "hills" and rng.random() < .2:
                low, high = "c8703a", "e89a48"
            cone(x, y + .9 * h, z, 1.75 * h, 3 * h, linear(low))
            cone(x, y + 2.6 * h, z, 1.25 * h, 2.8 * h, linear(high))
            mesh.box(x, y, z, .4 * h, 1.2 * h, .4 * h, "6a4438")
        else:
            cone(x, y, z, rng.uniform(.8, 1.3), 1.5, linear("c89a4a"), 6)
    triangles = mesh.save("pocket-arcade", f"ridge-{number}")
    ease = []
    for i in range(n):
        bend = max(abs(bends[(i + k) % n]) for k in range(-1, 4))
        ease.append(round(1 - min(.26, max(0, bend - .03) * 5), 3))
    print(spec["name"], n, "samples", triangles, "triangles", "gap", round(gap(line, 12)), "bend", round(max(map(abs, bends)), 3))
    return {"name": spec["name"], "laps": spec["laps"], "pace": spec["pace"],
            "line": [[round(v, 2) for v in p] for p in line], "ease": ease,
            "boosts": [[i + .4, float(s)] for i, s in spec["boosts"]],
            "coins": [[float(i + k), float(s)] for i, s, count in spec["coins"] for k in range(count)]}, line


def cars():
    """Each car leans on slopes: five frames from nose down to nose up."""
    for number, (paint, head) in enumerate(CARS):
        for frame, tilt in enumerate((-14, -7, 0, 7, 14)):
            car = Mesh()
            for x in (-.62, .62):
                for z, r in ((-.72, .3), (.72, .36)):
                    wheel = Mesh().round(0, -.16, 0, [(0, r), (.32, r)], "241e38", 8).round(0, -.17, 0, [(0, r * .5), (.34, r * .5)], "c8ccdc", 6)
                    car.add(wheel.turned((0, 0, 0), z=90).moved(x, r, z))
            car.box(0, .22, 0, .95, .3, 2.1, paint)
            car.box(0, .3, -1.05, .7, .2, .5, paint, "fff2dc").box(0, .5, .1, .86, .16, 1.1, paint)
            car.box(-.38, .3, -1.3, .16, .14, .06, "fff6b0").box(.38, .3, -1.3, .16, .14, .06, "fff6b0")
            car.box(0, .85, .98, 1.3, .08, .36, "2c2444").box(-.45, .5, .98, .08, .36, .2, "2c2444").box(.45, .5, .98, .08, .36, .2, "2c2444")
            car.box(0, .5, .2, .5, .4, .4, "f4e8d8" if number else "3c6ad0")
            car.ball(0, 1.12, .16, .33, .32, .33, head, 8, 5)
            if number == 0:
                for s in (-1, 1):
                    car.round(s * .2, 1.32, .16, [(0, .11), (.26, 0)], head, 4)
                car.box(0, .98, -.16, .26, .16, .12, "fff0c7")
            else:
                car.box(0, 1.06, -.14, .46, .16, .12, "241e38")
            car.turned((0, .3, 0), x=tilt).save("pocket-arcade", f"racer-{number}-{frame}")
    Mesh().round(0, 0, -.06, [(0, .55), (.12, .55)], "ffc23a", 8).round(0, 0, -.08, [(0, .3), (.16, .3)], "fff0a0", 8).turned((0, 0, 0), x=90).moved(0, .9, 0).save("pocket-arcade", "race-coin")
    for i in range(3):
        Mesh().ball(0, .3, 0, .22 + .16 * i, .2 + .12 * i, .22 + .16 * i, ("f4e0c8", "e0c8b0", "c8b0a0")[i], 6, 4).save("pocket-arcade", f"dust-{i}")


def main():
    levels, lines = zip(*[track(i, spec) for i, spec in enumerate(TRACKS)])
    cars()
    sheet = Sheet(384, 96)
    overlay(sheet, 0, 0, [[((x + EDGE) / 4.6, (z + EDGE) / 5.2) for x, z, _ in line] for line in lines], [t["ground"][0] for t in TRACKS])
    sheet.save("kart")
    entity = lambda id, asset, frames=(): {"id": id, "movable": True, "position": [0, 0, 0], "components": {"asset": asset, **({"frames": list(frames)} if frames else {})}}
    racer = lambda i: [f"racer-{i}-{k}" for k in range(5)]
    entities = [entity("track", "ridge-0", ["ridge-1", "ridge-2"]), entity("hero", racer(0)[0], racer(0)[1:])]
    entities += [entity(f"rival-{i}", racer(i + 1)[0], racer(i + 1)[1:]) for i in range(3)]
    entities += [entity(f"shade-{i}", "shade") for i in range(4)] + [entity(f"coin-{i}", "race-coin") for i in range(10)]
    entities += [entity(f"dust-{i}", "dust-0", ["dust-1", "dust-2"]) for i in range(8)]
    scene = base("kart", "ridge", "Ridge Rush", "Finish first", "Steer • Gas", sounds=["oops", "coin-sound", "count-in", "race-start", "suspension", "rev", "skid", "lap"], levels=list(levels),
                 scene={"min_horizontal_fov": 74, "ambient": [.95, .5, .36], "sky": [[.16, .2, .5], [.95, .56, .42]], "fog": [70, 200],
                        "lighting": {"ambient": [.52, .46, .58], "sunlight": [.62, .5, .36], "direction": [-.6, .75, .4]}})
    scene["atlas"] = "kart-art"
    scene["entities"] = entities
    write_scene("kart", scene)


if __name__ == "__main__":
    main()
