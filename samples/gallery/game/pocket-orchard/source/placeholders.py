"""Rebuild the meshes and the fruit icons of Pocket Orchard."""
import math
from pathlib import Path
import random
import struct
import sys
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

rng = random.Random(23)
SAMPLE = "pocket-orchard"
TEXTURES = Path(__file__).resolve().parents[1] / "assets/textures"
FRUIT = {  # skin, leaves, trunk, blossom
    "apple": ("e23c37", ("4a9a48", "5fb052", "78c462"), "8a5a43", "ffd7de"),
    "pear": ("d3d844", ("3f8f63", "52a873", "6cc088"), "96694a", "fbf6e4"),
    "orange": ("ff9226", ("2f8a4c", "429f55", "5bb562"), "7a5240", "ffffff"),
    "cherry": ("b3123f", ("6fa548", "88ba58", "a3cc6c"), "6b3f3c", "ffa9c6")}
GUESTS = {  # fur, belly, ears, clothes
    "rabbit": ("f1e6d6", "ffffff", "long", "4f8fd0"), "bear": ("9a6a48", "d9b48c", "round", "e2574c"),
    "cat": ("8f95a8", "e9ebf2", "point", "f2b63c"), "pig": ("f4a9ad", "ffd3d2", "flop", "6ab58a"),
    "fox": ("ee8140", "fff0d8", "point", "7a6bd0"), "mouse": ("c3b7ae", "f3e9e0", "round", "ef8bb0")}


def fruit(mesh, kind, x, y, z, size=1.):
    skin = FRUIT[kind][0]
    if kind == "pear":
        mesh.round(x, y - .2 * size, z, [(0, .07 * size), (.07 * size, .17 * size), (.2 * size, .15 * size), (.34 * size, .07 * size), (.38 * size, .02 * size)], skin, 8)
    elif kind == "cherry":
        for side in (-1, 1):
            mesh.ball(x + side * .1 * size, y - .05 * size, z, .115 * size, .115 * size, .115 * size, skin, 8, 5)
            mesh.loft([[(x + side * .1 * size - .015, y + .04 * size, z), (x + side * .1 * size + .015, y + .04 * size, z), (x + side * .1 * size, y + .04 * size, z + .02)],
                       [(x - .015, y + .26 * size, z), (x + .015, y + .26 * size, z), (x, y + .26 * size, z + .02)]], linear("5f8a3c"))
        return
    else:
        mesh.ball(x, y, z, .19 * size, .18 * size, .19 * size, skin, 9, 6)
    mesh.box(x, y + .15 * size, z, .035 * size, .1 * size, .035 * size, "6b4630")
    mesh.ball(x + .08 * size, y + .22 * size, z, .08 * size, .02 * size, .045 * size, "5fae4c", 6, 3)


def tree(kind, stage):
    """0 is a sprout, 1 a young tree, 2 a grown tree and 3 to 5 carry one to three fruits."""
    _, leaves, trunk, blossom = FRUIT[kind]
    mesh = Mesh().round(0, 0, 0, [(0, 1.02), (.1, .94), (.13, .7)], ["7a4f36", "6a432e"], 14)
    if stage == 0:
        mesh.round(0, .1, 0, [(0, .05), (.42, .03)], leaves[1], 6)
        for side in (-1, 1):
            leaf = Mesh().ball(side * .2, .52, 0, .2, .05, .11, leaves[2], 7, 4)
            mesh.add(leaf.turned((0, .5, 0), z=side * 24))
        return mesh
    size = .62 if stage == 1 else 1
    mesh.round(0, .1, 0, [(0, .22 * size), (.3 * size, .14 * size), (1.35 * size, .11 * size)], trunk, 8)
    for side in (-1, 1):
        mesh.add(Mesh().round(0, .95 * size, 0, [(0, .07 * size), (.62 * size, .04 * size)], trunk, 6).turned((0, .95 * size, 0), z=side * 42))
    crown = [(0, 1.75, 0, .78, 0), (-.5, 1.6, .2, .55, 0), (.52, 1.62, .12, .54, 1), (.05, 1.6, .5, .5, 1), (-.1, 1.7, -.5, .55, 0), (.12, 2.18, .02, .56, 2), (-.32, 2.05, .2, .4, 2)]
    for x, y, z, r, tint in crown:
        mesh.ball(x * size, y * size + .05, z * size, r * size, r * .86 * size, r * size, leaves[tint], 9, 6)
    if stage == 2:
        for x, y, z in ((-.62, 1.85, .52), (.3, 2.3, .52), (.72, 1.8, .5), (.05, 1.75, .95), (-.3, 1.4, .72)):
            mesh.ball(x, y, z, .075, .075, .06, blossom, 6, 4)
    spots = [(-.52, 1.62, .76), (.5, 1.55, .72), (.05, 2.02, .72)]
    for x, y, z in spots[:max(0, stage - 2)]:
        fruit(mesh, kind, x, y, z, 1.5)
        fruit(mesh, kind, -x * .9 + .1, y + .22, -z, 1.4)
    return mesh


def guest(kind, step=None, cheer=False, hat=False):
    """An animal on two legs. `step` is the phase of the stride."""
    fur, belly, ears, cloth = GUESTS[kind]
    swing = math.sin(step * math.tau) * 34 if step is not None else 0
    mesh = Mesh()
    for side, bend in ((-1, swing), (1, -swing)):
        leg = Mesh().round(side * .15, .02, 0, [(0, .1), (.32, .11)], fur, 7).ball(side * .15, .06, -.07, .11, .07, .17, fur, 7, 4)
        mesh.add(leg.turned((side * .15, .36, 0), x=bend))
        arm = Mesh().round(side * .3, .42, 0, [(0, .06), (.32, .075)], cloth, 6).ball(side * .3, .4, 0, .085, .085, .085, fur, 6, 4)
        mesh.add(arm.turned((side * .27, .74, 0), x=-bend * .8, z=side * (150 if cheer else 14)))
    mesh.round(0, .28, 0, [(0, .2), (.12, .29), (.34, .25), (.5, .15)], cloth, 11)
    mesh.ball(0, .5, -.14, .18, .19, .15, belly, 8, 5)
    mesh.ball(0, 1.02, 0, .33, .29, .3, fur, 11, 7)
    mesh.ball(0, .95, -.22, .15, .11, .15, belly, 8, 5)
    mesh.ball(0, 1, -.36, .07 if kind == "pig" else .045, .045, .04, "c96a76" if kind in ("pig", "rabbit") else "3a2a2a", 7, 4)
    for side in (-1, 1):
        mesh.ball(side * .14, 1.08, -.255, .042, .06, .03, "241a1a", 6, 4)
        if ears == "long":
            ear = Mesh().ball(side * .13, 1.55, .03, .085, .32, .05, fur, 7, 6).ball(side * .13, 1.55, -.012, .045, .23, .03, "f3b0b4", 6, 5)
            mesh.add(ear.turned((side * .13, 1.25, 0), z=-side * 10))
        elif ears == "round":
            size = .19 if kind == "mouse" else .12
            mesh.ball(side * .26, 1.3, .03, size, size, .06, fur, 9, 5).ball(side * .26, 1.3, -.02, size * .6, size * .6, .03, belly, 7, 4)
        elif ears == "point":
            mesh.round(side * .19, 1.22, .02, [(0, .12), (.26, 0)], fur, 5, .55)
        else:
            mesh.add(Mesh().ball(side * .24, 1.27, -.05, .12, .05, .1, fur, 7, 4).turned((side * .2, 1.25, 0), z=-side * 28))
    if kind in ("fox", "cat"):
        mesh.add(Mesh().ball(0, .42, .44, .09, .09, .26, fur, 7, 5).ball(0, .43, .66, .06, .06, .1, belly, 6, 4).turned((0, .4, .2), x=-28))
    else:
        mesh.ball(0, .42, .28, .09, .09, .09, belly, 6, 4)
    if hat:
        mesh.round(0, 1.24, 0, [(0, .5), (.035, .48), (.05, .29), (.22, .24), (.25, .1)], ["e2b85c", "f0ca72", "c9543f", "f0ca72"], 14)
    bob = abs(math.sin(step * math.tau)) * .05 if step is not None else 0
    return mesh.moved(y=bob + (.2 if cheer else 0))


def crow(flap):
    mesh = Mesh().ball(0, .22, 0, .16, .16, .3, "2a2b3a", 8, 6).ball(0, .42, -.2, .14, .13, .14, "343547", 8, 5)
    mesh.round(0, 0, 0, [(0, .02), (.12, .02)], "e2a23c", 4)
    mesh.add(Mesh().round(0, .42, -.32, [(0, .05), (.2, 0)], "f0a830", 5).turned((0, .42, -.32), x=-90))
    mesh.box(0, .2, .34, .16, .04, .26, "2a2b3a")
    for side in (-1, 1):
        mesh.ball(side * .08, .47, -.29, .03, .035, .02, "ffffff", 6, 4)
        wing = Mesh().ball(side * (.36 if flap is not None else .17), .27, .04, .36 if flap is not None else .05, .035 if flap is not None else .13, .17 if flap is not None else .26, "3d3f55", 8, 4)
        mesh.add(wing.turned((side * .1, .27, 0), z=side * (flap or 0)))
    return mesh


def island():
    grass, light, soil = "7fbf5a", "93cd69", "8a5b3d"
    mesh = Mesh()
    outline = []
    for i in range(48):
        a = i * math.tau / 48
        c, s = math.cos(a), math.sin(a)
        k = 1 / max(abs(c), abs(s)) ** .72 * (1 + .025 * math.sin(a * 5) + .02 * math.cos(a * 7))
        outline.append((c * k * 11.4, s * k * 9.6))
    rings = []
    for depth, size in ((7.5, .2), (5, .52), (2.6, .8), (.6, .985)):
        rings.append([(x * size * rng.uniform(.96, 1.04), -depth * rng.uniform(.95, 1.05), z * size * rng.uniform(.96, 1.04)) for x, z in outline])
    rings += [[(x, -.35, z) for x, z in outline], [(x, 0, z) for x, z in outline]]
    mesh.loft(rings, [linear(c) for c in ("6b4a40", "7a5546", "8a6350", soil, grass)], (True, False))
    mesh.face(rings[-1], linear(grass), (0, -1, 0))
    for _ in range(90):  # Patches of lighter grass.
        x, z, r = rng.uniform(-9.6, 9.6), rng.uniform(-8, 8), rng.uniform(.2, .65)
        mesh.round(x, 0, z, [(.004, r), (.02, r * .8)], rng.choice([light, "88c661", "74b352"]), 7)
    # The path of the guests behind the trees.
    mesh.box(0, .02, -6.6, 23, .03, 2.1, "e6cf9c")
    for _ in range(46):
        mesh.ball(rng.uniform(-10.6, 10.6), .05, -6.6 + rng.uniform(-.95, .95), .16, .035, .12, rng.choice(["d2b57e", "f1dfb4", "c9a870"]), 6, 3)
    for x in (-9.4, 9.2):
        for z in ((-3.4, .4, 4.6) if x < 0 else (-5, 1.6)):
            for _ in range(5):
                a, b = x + rng.uniform(-.7, .7), z + rng.uniform(-.9, .9)
                mesh.box(a, 0, b, .03, .3, .03, "5fae4c").ball(a, .34, b, .09, .06, .09, rng.choice(["ffffff", "f7d35e", "f27d8d", "b79af0"]), 6, 3)
    for x, z, r in ((-9.6, 6.6, .55), (9.9, 7.3, .4), (7.2, 6.6, .3), (-10, -1.2, .4)):
        mesh.ball(x, .12, z, r, r * .7, r * .85, "a7a3ad", 7, 5)
    # Bridges carry the path to the next islands.
    for side in (-1, 1):
        for i in range(24):
            mesh.box(side * (11.2 + i * .5), -.05, -6.6, .42, .1, 2, "b98a5a" if i % 2 else "a97b4e")
        for z in (-7.55, -5.65):
            mesh.box(side * 17, .55, z, 12, .07, .07, "8a5f3c")
            for i in range(9):
                mesh.box(side * (11.3 + i * 1.45), 0, z, .1, .6, .1, "8a5f3c")
    # A pond with lilies.
    pond = Mesh().round(0, 0, 0, [(.01, 1.9), (.05, 1.75)], "d9c9a0", 18).round(0, 0, 0, [(.03, 1.6), (.06, 1.58)], "58b7dc", 18)
    for x, z in ((-.5, .4), (.6, -.2), (.1, .9)):
        pond.round(x, .06, z, [(0, .26), (.03, .24)], "5fae4c", 9).ball(x, .13, z, .09, .08, .09, "ffc2dc", 6, 4)
    mesh.add(pond.moved(8.9, 0, 5.2, (.9, 1, 1.05)))
    # A fence along the front.
    for i in range(12):
        x = i * 1.5 - 8.25
        mesh.box(x, 0, 8.35, .14, .75, .14, "f4ead2")
        if i < 11 and i != 5:
            mesh.box(x + .75, .5, 8.35, 1.5, .1, .07, "f4ead2").box(x + .75, .22, 8.35, 1.5, .1, .07, "f4ead2")
    return mesh


def house():
    mesh = Mesh().box(0, 0, 0, 3.2, 1.9, 2.6, "f4e2c0")
    mesh.loft([[(-1.9, 1.85, -1.55), (1.9, 1.85, -1.55), (1.9, 1.85, 1.55), (-1.9, 1.85, 1.55)], [(-1.9, 3.2, -.06), (1.9, 3.2, -.06), (1.9, 3.2, .06), (-1.9, 3.2, .06)]], linear("c9543f"))
    mesh.box(0, 0, 1.32, .8, 1.35, .08, "7a4f36").ball(.25, .65, 1.38, .05, .05, .05, "f2c14e", 6, 4)
    for x in (-1.05, 1.05):
        mesh.box(x, .75, 1.32, .62, .62, .07, "8fd0e8").box(x, .62, 1.38, .8, .14, .2, "c9543f")
        for i in range(3):
            mesh.ball(x - .24 + i * .24, .84, 1.4, .09, .09, .09, ("f27d8d", "f7d35e", "ffffff")[i], 6, 4)
    return mesh.box(-1.05, 2.5, -.5, .4, 1.1, .4, "9a6a58")


def build():
    for kind in FRUIT:
        for stage in range(6):
            tree(kind, stage).save(SAMPLE, f"orchard-{kind}-{stage}")
        lone = Mesh()
        fruit(lone, kind, 0, .15, 0, 1.7)
        lone.save(SAMPLE, f"orchard-fly-{kind}")
    for kind in GUESTS:
        guest(kind, hat=kind == "rabbit").save(SAMPLE, f"guest-{kind}-0")
        for i in range(4):
            guest(kind, i / 4, hat=kind == "rabbit").save(SAMPLE, f"guest-{kind}-{i + 1}")
        guest(kind, cheer=True, hat=kind == "rabbit").save(SAMPLE, f"guest-{kind}-5")
    for i, flap in enumerate((None, 38, 12, -20, 12)):
        crow(flap).save(SAMPLE, f"crow-{i}")
    island().save(SAMPLE, "orchard-island")
    house().save(SAMPLE, "orchard-house")
    Mesh().round(0, 0, 0, [(0, 1.02), (.1, .94), (.13, .7)], ["7a4f36", "6a432e"], 14).save(SAMPLE, "orchard-soil")
    wild = Mesh()
    for _ in range(9):
        a, r = rng.uniform(0, math.tau), rng.uniform(.1, .85)
        wild.ball(math.cos(a) * r, .16, math.sin(a) * r, .34, .3, .32, rng.choice(["5e9c4a", "6fae52", "4f8a45"]), 7, 5)
    wild.ball(.35, .22, .5, .34, .26, .3, "9d99a5", 7, 5)
    wild.box(-.3, 0, .6, .1, .95, .1, "a9764a").box(-.3, .62, .66, .8, .42, .07, "e8c98c").save(SAMPLE, "orchard-wild")
    ring = Mesh()
    for i in range(20):
        a = i * math.tau / 20
        ring.add(Mesh().box(0, .1, -1.22, .3, .07, .12, shade(linear("ffe27a"), 1.5)).turned((0, 0, 0), y=math.degrees(a)))
    ring.save(SAMPLE, "orchard-ring")
    hive = Mesh().box(0, 0, 0, .7, .35, .7, "8a5a43")
    hive.round(0, .35, 0, [(0, .36), (.2, .42), (.45, .38), (.66, .24), (.76, .05)], ["e9b44c", "d99a35", "e9b44c", "d99a35"], 12)
    hive.box(0, .5, .4, .18, .14, .06, "4a2f22").save(SAMPLE, "orchard-hive")
    Mesh().ball(0, 0, 0, .06, .05, .09, "ffcf3a", 6, 4).ball(0, 0, .02, .062, .052, .03, "33261c", 6, 4).ball(0, .06, 0, .13, .01, .05, "ffffff", 6, 3).save(SAMPLE, "orchard-bee")
    can = Mesh().round(0, 0, 0, [(0, .3), (.45, .27)], "4aa3c9", 12).box(0, .5, 0, .06, .06, .5, "3a87a8")
    can.add(Mesh().round(0, 0, 0, [(0, .05), (.6, .035), (.61, .12), (.66, .12)], "4aa3c9", 8).turned((0, 0, 0), z=-52).moved(.22, .15, 0)).save(SAMPLE, "orchard-can")
    drop = Mesh()
    for _ in range(14):
        x, z = rng.uniform(-.8, .8), rng.uniform(-.8, .8)
        drop.ball(x, rng.uniform(0, 1.3), z, .05, .1, .05, shade(linear("8fd8ff"), 1.3), 5, 4)
    drop.save(SAMPLE, "orchard-drops")
    coin = Mesh().round(0, -.05, 0, [(0, .24), (.09, .24)], "ffc93c", 14).turned((0, 0, 0), x=90)
    coin.box(0, -.12, 0, .06, .24, .12, "c98a2b").save(SAMPLE, "orchard-fly-coin")
    # The harvest fair: tents, flags and a balloon.
    fair = Mesh()
    for x, tint in ((-6.5, "e2574c"), (-3.2, "f2b63c"), (3.4, "4f9d94"), (6.6, "8c6bb8")):
        for a in (-1, 1):
            for b in (-1, 1):
                fair.box(x + a * 1.05, 0, -8.3 + b * .5, .1, 1.7, .1, "f4ead2")
        fair.box(x, .6, -7.75, 2.2, .12, .5, "c08a55").box(x, 0, -7.72, 2.1, .6, .1, tint)
        for i in range(6):
            fair.loft([[(x - 1.3 + i * .43, 1.65, -8.95), (x - .87 + i * .43, 1.65, -8.95), (x - .87 + i * .43, 1.65, -7.5), (x - 1.3 + i * .43, 1.65, -7.5)],
                       [(x - .1, 2.5, -8.3), (x + .1, 2.5, -8.3), (x + .1, 2.5, -8.1), (x - .1, 2.5, -8.1)]], linear(tint if i % 2 else "fff6e4"))
    fair.save(SAMPLE, "orchard-fair")
    flags = Mesh()
    for x in (-7.5, 0, 7.5):
        flags.box(x, 0, -7.75, .12, 3.7, .12, "f4ead2")
    for side in (-1, 1):
        for i in range(12):
            t = (i + .5) / 12
            x, y = side * 7.5 * t, 3.6 - math.sin(t * math.pi) * .6
            flags.face([(x - .22, y, -7.75), (x + .22, y, -7.75), (x, y - .42, -7.75)], linear(("e2574c", "f2b63c", "4f9d94", "8c6bb8")[i % 4]), (0, 0, -12))
            flags.box(x, y, -7.76, .64, .03, .03, "fff6e4")
    flags.save(SAMPLE, "orchard-flags")
    balloon = Mesh().box(0, 0, 0, .9, .6, .9, "a9764a")
    for x in (-.4, .4):
        for z in (-.4, .4):
            balloon.box(x, .6, z, .04, 1.2, .04, "f4ead2")
    for i in range(12):
        ring = [(math.cos((i + k) * math.tau / 12), math.sin((i + k) * math.tau / 12)) for k in (0, 1)]
        low = None
        for h, r in ((1.8, .45), (2.6, 1.3), (3.5, 1.7), (4.4, 1.4), (5, .1)):
            high = [(c * r, h, s * r) for c, s in ring]
            if low:
                balloon.face([low[0], low[1], high[1], high[0]], linear("e2574c" if i % 2 else "fff0c8"), (0, 3.4, 0))
            low = high
    balloon.save(SAMPLE, "orchard-balloon")
    clouds = Mesh()
    for _ in range(22):
        a, r, y = rng.uniform(0, math.tau), rng.uniform(26, 44), rng.uniform(-15, -7)
        for _ in range(4):
            clouds.ball(math.cos(a) * r + rng.uniform(-3, 3), y + rng.uniform(-.5, .5), math.sin(a) * r + rng.uniform(-2, 2), rng.uniform(2, 3.6), rng.uniform(.9, 1.5), rng.uniform(1.6, 2.6), rng.choice(["ffffff", "fff3e4", "f3f2ff"]), 9, 5)
    clouds.save(SAMPLE, "orchard-clouds")


def picture(name, paint, size=96):
    """Save a square icon. `paint(x, y)` returns a colour with alpha for a point from -1 to 1."""
    rows = bytearray()
    for j in range(size):
        rows.append(0)
        for i in range(size):
            total = [0, 0, 0, 0]
            for a in range(3):
                for b in range(3):
                    color = paint((i + (a + .5) / 3) / size * 2 - 1, (j + (b + .5) / 3) / size * 2 - 1)
                    if color:
                        total = [t + c for t, c in zip(total, (*color, 1))]
            rows += bytes([round(t / max(1, total[3])) for t in total[:3]] + [round(total[3] / 9 * 255)])

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    TEXTURES.mkdir(parents=True, exist_ok=True)
    (TEXTURES / (name + ".png")).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", size, size, 8, 6, 0, 0, 0))
                                             + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b""))


def icons():
    def ball(x, y, cx, cy, r, tint):
        d = math.hypot(x - cx, y - cy) / r
        if d > 1:
            return None
        light = math.hypot(x - cx + r * .35, y - cy + r * .4) / r
        gain = 1.3 if light < .28 else 1.08 - .28 * d * d
        return [min(255, round(c * gain + (36 if light < .28 else 0))) for c in bytes.fromhex(tint)]

    def paint(kind):
        tint = FRUIT[kind][0]

        def at(x, y):
            leaf = ((x - .3) / .3) ** 2 + ((y + .72 + (x - .3) * .4) / .13) ** 2 < 1
            if leaf:
                return bytes.fromhex("5fae4c")
            if kind == "cherry":
                for side in (-1, 1):
                    if color := ball(x, y, side * .42, .38, .42, tint):
                        return color
                if -.78 < y < .2 and abs(x) < .5 and abs(abs(x) - .42 * ((y + .78) / 1.1) ** .7) < .06:
                    return bytes.fromhex("6f9a45")
                return None
            if abs(x) < .06 and -.85 < y < -.4:
                return bytes.fromhex("6b4630")
            if kind == "pear":
                return ball(x, y, 0, .32, .6, tint) or ball(x, y, 0, -.18, .4, tint)
            return ball(x, y, 0, .14, .72, tint)
        return at
    for kind in FRUIT:
        picture("fruit-" + kind, paint(kind))
    picture("fruit-coin", lambda x, y: ball(x, y, 0, 0, .86, "c98a2b" if math.hypot(x, y) > .7 or abs(x) < .1 and abs(y) < .38 else "ffc93c"))

    def drop(x, y):
        half = .56 if y > .25 else .56 * max(0, (y + .9) / 1.15) ** .8
        inside = math.hypot(x, y - .25) < .58 if y > .25 else abs(x) < half
        return bytes.fromhex("e6f8ff" if math.hypot(x + .2, y - .2) < .13 else "58bdf2") if inside and y > -.9 else None
    picture("fruit-water", drop)


if __name__ == "__main__":
    build()
    icons()
