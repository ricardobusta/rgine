"""Rebuild the meshes of Target Run."""
import math
from pathlib import Path
import random
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

rng = random.Random(8)
SAMPLE = "target-run"
WOOD, DARK, CREAM = "b57b48", "6d4630", "f3e3bd"


# A beaten monster has crosses for eyes.
beaten = False


def eyes(mesh, x, y, z, size, look=0., brow=False):
    for side in (-1, 1):
        if beaten:
            mesh.ball(side * x, y, z, size, size * 1.15, size * .6, "fffbe6", 8, 5)
            for turn in (-45, 45):
                mesh.add(Mesh().box(side * x, y - size * .85, z - size * .62, size * .34, size * 1.7, size * .2, "2a1b33").turned((side * x, y, z), z=turn))
            continue
        mesh.ball(side * x, y, z, size, size * 1.15, size * .6, "fffbe6", 8, 5)
        mesh.ball(side * x + look, y, z - size * .5, size * .5, size * .6, size * .3, "2a1b33", 6, 4)
        if brow:
            mesh.add(Mesh().box(side * x, y + size, z - size * .3, size * 2, size * .5, size * .5, "3a2440").turned((side * x, y + size, z), z=side * 18))
    return mesh


def blob(t):
    up = max(0, math.sin(t * math.tau))
    flat = 1 - .25 * max(0, -math.sin(t * math.tau)) + up * .1
    mesh = Mesh().ball(0, .4, 0, .46, .42, .42, "7ed957", 10, 7).ball(0, .16, 0, .5, .17, .46, "5cb540", 10, 4)
    eyes(mesh, .17, .52, -.36, .12)
    mesh.box(0, .22, -.46, .3, .07, .06, "2a4a22")
    for x in (-.08, .08):
        mesh.box(x, .23, -.48, .05, .06, .05, "fffbe6")
    mesh.round(0, .78, 0, [(0, .03), (.16, .03)], "5cb540", 5).ball(0, .98, 0, .07, .07, .07, "ffd447", 6, 4)
    return mesh.moved(y=up * .55, scale=(2 - flat, flat, 2 - flat))


def imp(t):
    swing = math.sin(t * math.tau) * 40
    mesh = Mesh()
    for side in (-1, 1):
        mesh.add(Mesh().round(side * .1, 0, 0, [(0, .08), (.06, .05), (.45, .06)], "b03a3a", 6).turned((side * .1, .45, 0), x=side * swing))
        mesh.add(Mesh().round(side * .27, .4, 0, [(0, .07), (.08, .04), (.4, .05)], "d8504a", 6).turned((side * .22, .78, 0), x=-side * swing, z=side * 28))
        mesh.add(Mesh().round(side * .14, 1.2, 0, [(0, .06), (.22, 0)], CREAM, 5).turned((side * .14, 1.2, 0), z=-side * 24))
        mesh.add(Mesh().ball(side * .33, 1.04, 0, .15, .07, .05, "b03a3a", 6, 4))
    mesh.round(0, .4, 0, [(0, .15), (.2, .22), (.42, .15)], ["f0a24e", "d8504a"], 8).ball(0, 1.02, 0, .27, .24, .25, "e2605a", 9, 6)
    eyes(mesh, .11, 1.06, -.21, .08, brow=True)
    mesh.box(0, .88, -.25, .2, .05, .05, "4a1420")
    mesh.add(Mesh().round(0, .4, .2, [(0, .05), (.4, .02)], "b03a3a", 5).turned((0, .45, .2), x=60))
    return mesh.moved(y=abs(math.sin(t * math.tau)) * .08)


def brute(t):
    swing = math.sin(t * math.tau)
    mesh = Mesh()
    for side in (-1, 1):
        lift = max(0, side * swing) * .16
        mesh.round(side * .34, lift, 0, [(0, .25), (.14, .24), (.55, .27)], ["3d3560", "5b4f8f"], 8)
        mesh.add(Mesh().round(side * .76, .5, -.05, [(0, .19), (.2, .22), (.95, .16)], "6a5ca6", 8).turned((side * .66, 1.4, 0), x=-side * swing * 22, z=side * 10))
        mesh.add(Mesh().round(side * .34, 1.95, -.05, [(0, .12), (.18, .07), (.3, 0)], CREAM, 6).turned((side * .34, 1.95, 0), z=-side * 35))
    for y, r, tint in ((.75, .68, "5b4f8f"), (1.12, .72, "6a5ca6"), (1.55, .6, "7b6cbc")):
        mesh.ball(0, y, 0, r, .45, r * .8, tint, 11, 6)
    mesh.ball(0, .95, -.35, .42, .42, .3, "b9a7e0", 9, 6)
    eyes(mesh, .19, 1.68, -.44, .13, brow=True)
    mesh.box(0, 1.33, -.52, .5, .1, .08, "2a1b33")
    for x in (-.17, .17):
        mesh.box(x, 1.36, -.55, .08, .13, .05, "fffbe6")
    return mesh.turned((0, 0, 0), z=swing * 3)


def moth(t):
    flap = math.sin(t * math.tau) * 42
    mesh = Mesh().ball(0, 0, 0, .23, .25, .34, "f1d9a4", 9, 6).ball(0, .03, .3, .16, .17, .2, "d2a865", 8, 5)
    for side in (-1, 1):
        wing = Mesh().ball(side * .42, 0, .02, .3, .03, .34, "ff9b54", 8, 4).ball(side * .46, .02, .02, .13, .03, .15, "fff0c4", 7, 4)
        mesh.add(wing.turned((side * .14, 0, 0), z=side * flap))
        mesh.add(Mesh().round(side * .08, .2, -.2, [(0, .02), (.24, .02)], "8a5a35", 4).turned((side * .08, .2, -.2), x=-25, z=-side * 24))
    return eyes(mesh, .1, .06, -.3, .09)


def owl(t, flying=False):
    bob = math.sin(t * math.tau)
    wing = 80 + bob * 55 if flying else 12 + bob * 10
    mesh = Mesh().ball(0, .4, 0, .3, .4, .28, "4aa8d8", 10, 7).ball(0, .32, -.14, .21, .27, .18, "eaf6ff", 9, 6)
    for side in (-1, 1):
        mesh.add(Mesh().ball(side * .31, .4, .02, .07, .26, .17, "2f7fb5", 7, 5).turned((side * .28, .6, 0), z=side * wing))
        mesh.add(Mesh().round(side * .17, .72, 0, [(0, .07), (.16, 0)], "2f7fb5", 5).turned((side * .17, .72, 0), z=-side * 18))
        mesh.ball(side * .1, .01, -.12, .07, .04, .1, "ffb43f", 6, 3)
    eyes(mesh, .11, .58, -.23, .11)
    mesh.add(Mesh().round(0, .43, -.3, [(0, 0), (.08, .05)], "ffb43f", 5))
    return mesh.box(0, .22, -.3, .34, .06, .06, "ff6f91").moved(y=abs(bob) * .06)


def puff(mesh, y, step):
    """A ring of dust that grows, thins out and is gone after three steps."""
    spread, size = (.55, .95, 1.25)[step], (.2, .17, .08)[step]
    for i in range(9):
        a = i * math.tau / 9 + step * .2
        mesh.ball(math.cos(a) * spread, y + size * .6 + step * .1, math.sin(a) * spread * .7, size, size * .8, size, ("f3e3bd", "dcc79a")[i % 2], 6, 4)
    return mesh


def fall(make, step):
    """Tip over backwards, bounce once on the ground and leave a puff of dust.

    The first step is also the flinch of a monster that has hits left."""
    lean = (14, 40, 68, 88, 80, 88, 88, 88)[step]
    mesh = make(.12).turned((0, 0, 0), x=lean)
    # The back stays on the ground instead of sinking into it.
    low = min(point[1] for point, _ in mesh.vertices)
    mesh.moved(y=(.12 if step == 4 else 0) - min(low, 0))
    if step >= 6:
        k = (.6, .22)[step - 6]
        mesh.moved(scale=(k, k, k))
    return puff(mesh, 0, step - 5) if step >= 5 else mesh


def tumble(make, step):
    """The moth rolls over in the air while the script lets it drop."""
    mesh = make(.25 if step % 2 else .75).turned((0, 0, 0), x=(20, 70, 125, 180, 180, 180, 180, 180)[step], z=(0, 15, 30, 10, 0, 0, 0, 0)[step])
    if step >= 6:
        k = (.6, .22)[step - 6]
        mesh.moved(scale=(k, k, k))
    return puff(mesh, -.25, step - 5) if step >= 5 else mesh


def board(points, tint, edge=DARK, thick=.12):
    """A flat painted cut-out."""
    front = [(x, y, -thick / 2) for x, y in points]
    back = [(x, y, thick / 2) for x, y in points]
    middle = (sum(x for x, _ in points) / len(points), sum(y for _, y in points) / len(points), 0)
    mesh = Mesh()
    mesh.face(front, linear(tint), middle)
    mesh.face(back, shade(linear(edge), 1.2), middle)
    for i in range(len(points)):
        j = (i + 1) % len(points)
        mesh.face([front[i], front[j], back[j], back[i]], linear(edge), middle)
    return mesh


def circle(x, y, r, count=14, squash=1.):
    return [(x + math.cos(i * math.tau / count) * r, y + math.sin(i * math.tau / count) * r * squash) for i in range(count)]


def tree(seed, height, tint):
    random_ = random.Random(seed)
    trunk = Mesh()
    lean = random_.uniform(-.4, .4)
    trunk.round(0, 0, 0, [(-.2, .95), (.25, .6), (1, .42), (height * .55, .3), (height * .75, .12)], ["5d4030", "6e4c37", "7a563e", "80603f"], 9)
    for i in range(6):
        a = i * math.tau / 6 + random_.random()
        trunk.add(Mesh().round(0, 0, 0, [(0, .22), (1.2, .06)], "5d4030", 5).turned((0, 0, 0), x=70).turned((0, 0, 0), y=math.degrees(a)).moved(0, .25, 0))
    leaves = Mesh()
    for i in range(16):
        a = i * 2.4
        r = random_.uniform(.4, 2.1)
        y = height * random_.uniform(.52, .92)
        size = random_.uniform(.9, 1.6) * (1.25 - y / height * .5)
        k = .7 + .5 * (y / height - .5) * 2
        leaves.ball(math.cos(a) * r + lean, y, math.sin(a) * r, size, size * .72, size, shade(linear(tint), k), 8, 5)
    return trunk, leaves


def ground():
    mesh = Mesh()
    size, step = 44, 1.1
    count = int(size / step)

    def height(x, z):
        away = max(abs(x) - 11, -18 - z, z - 8, 0)
        return min(3.2, away * away * .045) * (1 + .25 * math.sin(x * .7) * math.cos(z * .6))
    grid = [[(x := i * step - 22, height(x, j * step - 30), j * step - 30) for i in range(count + 1)] for j in range(count + 1)]
    grass = [linear(c) for c in ("5d8f3c", "679a42", "548537", "72a349")]
    earth = [linear(c) for c in ("a77f55", "9c754d", "b08a5f")]
    for j in range(count):
        for i in range(count):
            a, b, c, d = grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i]
            for tri in ((a, d, c), (a, c, b)):
                x, z = sum(p[0] for p in tri) / 3, sum(p[2] for p in tri) / 3
                path = abs(x + math.sin(z * .5) * .7) < 2.6 + math.sin(z * 1.1) * .4 or any(abs(z - r) < 1.1 + .2 * math.sin(x * 1.3) and abs(x) < 10.5 for r in (-4.8, -10.8, -16.8))
                mesh.face(list(tri), rng.choice(earth if path else grass), (x, -9, z))
    # Tufts of grass around the bare earth.
    for _ in range(2600):
        x, z = rng.uniform(-15, 15), rng.uniform(-24, 7)
        if abs(x + math.sin(z * .5) * .7) < 2.8 and z > -3 or any(abs(z - r) < 1.25 for r in (-4.8, -10.8, -16.8)):
            continue
        y, h, tint = height(x, z), rng.uniform(.12, .34), shade(rng.choice(grass), rng.uniform(1.05, 1.5))
        for _ in range(3):
            a = rng.uniform(0, math.tau)
            u, v = math.cos(a) * .05, math.sin(a) * .05
            p, q = (x + rng.uniform(-.12, .12), y, z + rng.uniform(-.12, .12)), None
            q = (p[0] + v * 2, y + h, p[2] + u * 2)
            mesh.vertices += [((p[0] - u, y, p[2] - v), shade(tint, .7)), ((p[0] + u, y, p[2] + v), shade(tint, .7)), (q, tint)]
            mesh.vertices += [((p[0] + u, y, p[2] + v), shade(tint, .7)), ((p[0] - u, y, p[2] - v), shade(tint, .7)), (q, tint)]
    return mesh


def build():
    global beaten
    def save(mesh, name):
        mesh.save(SAMPLE, name)
    save(ground(), "range-ground")
    backdrop = Mesh()
    for ring, (radius, tint) in enumerate(((27, "4d7a45"), (33, "5f8d63"), (41, "85a98a"))):
        for i in range(46):
            a = i * math.tau / 46 + ring * .1
            s = rng.uniform(3, 5) + ring * 1.4
            x, z = math.cos(a) * radius, math.sin(a) * radius - 8
            backdrop.round(x, 1, z, [(0, .4), (s, .3)], "5d4636", 5)
            backdrop.ball(x, s + 1, z, s * .62, s * .75, s * .62, shade(linear(tint), rng.uniform(.8, 1.2)), 7, 5)
        # A bank of earth that faces the clearing.
        for i in range(40):
            a, b = (k * math.tau / 40 for k in (i, i + 1))
            low, high, top = radius - 3, radius + 5, 3.2 + ring * 2
            corners = [(math.cos(k) * r, y, math.sin(k) * r - 8) for k, r, y in ((a, low, -1), (b, low, -1), (b, high, top), (a, high, top))]
            backdrop.face(corners, shade(linear(tint), rng.uniform(.85, 1.1)), (0, -60, -8))
    save(backdrop, "range-backdrop")
    stand = Mesh().box(0, .95, 0, 5, .1, .8, "c98f55").box(0, 0, -.25, 4.8, .95, .1, WOOD)
    for i in range(10):
        stand.box(i * .5 - 2.25, .42, -.36, .5, .55, .05, "d9534a" if i % 2 else CREAM)
    for side in (-1, 1):
        stand.box(side * 2.5, 0, 0, .16, 3.7, .16, DARK).box(side * 2.5, 0, .5, .16, 3.7, .16, DARK)
    for i in range(10):
        stand.add(Mesh().box(i * .54 - 2.43, 3.6, .2, .54, .06, 1.7, "d9534a" if i % 2 else CREAM).box(i * .54 - 2.43, 3.38, -.62, .54, .26, .05, "d9534a" if i % 2 else CREAM))
    save(stand, "range-stand")
    rail = Mesh()
    for i in range(8):
        rail.box(i * .5 - 1.75, 0, 0, .44, .62 + .08 * (i % 3), .07, WOOD if i % 2 else "a66d3e")
    save(rail.box(0, .4, -.06, 4, .1, .05, DARK), "range-rail")
    for name, seed, height, tint in (("a", 3, 8.6, "5c9440"), ("b", 7, 7.4, "79a043")):
        trunk, leaves = tree(seed, height, tint)
        save(trunk, "range-tree-" + name)
        save(leaves, "range-leaves-" + name)
    under = Mesh()
    for i in range(16):
        x, z = rng.uniform(-1.3, 1.3), rng.uniform(-.8, .8)
        for j in range(6):
            leaf = Mesh().ball(0, 0, -.4, .09, .02, .42, "4f8a3c" if j % 2 else "6aa84d", 5, 3)
            under.add(leaf.turned((0, 0, 0), x=38 + j * 3).turned((0, 0, 0), y=j * 60 + i * 20).moved(x, .02, z))
        if i % 2:
            under.box(x, 0, z, .03, .5, .03, "4f8a3c").ball(x, .53, z, .1, .07, .1, rng.choice(["ff8fb1", "ffe27a", "b99cff", "ffffff"]), 6, 3)
    save(under, "range-undergrowth")
    rocks = Mesh()
    for x, z, r in ((0, 0, .8), (1, .2, .5), (-.95, .1, .55), (.4, -.6, .35)):
        rocks.ball(x, r * .4, z, r, r * .7, r * .9, "8b8f86", 7, 5).ball(x, r * .75, z, r * .7, r * .38, r * .62, "6f9a4a", 7, 4)
    save(rocks, "range-rocks")
    shrooms = Mesh()
    for x, z, h in ((0, 0, 1.1), (.55, .2, .7), (-.5, .15, .5), (.2, -.45, .35)):
        shrooms.round(x, 0, z, [(0, h * .16), (h * .7, h * .11)], CREAM, 8).round(x, h * .6, z, [(0, h * .48), (h * .16, h * .42), (h * .4, 0)], "e25a4f", 10)
        for i in range(5):
            shrooms.ball(x + math.cos(i * 1.257) * h * .3, h * .82, z + math.sin(i * 1.257) * h * .3, h * .07, h * .05, h * .07, "fff6e0", 5, 3)
    save(shrooms, "range-mushrooms")
    lantern = Mesh().round(0, 0, 0, [(0, .16), (.2, .07), (2.7, .06)], DARK, 7).box(.3, 2.62, 0, .7, .08, .08, DARK)
    save(lantern.box(.55, 2.1, 0, .26, .36, .26, "ffd873", "ffd873").round(.55, 2.46, 0, [(0, .24), (.16, 0)], "4a3a38", 4), "range-lantern")
    bunting = Mesh()
    colors = ["e25a4f", "ffd447", "4aa8d8", "7ed957", "ff8fb1"]
    for i in range(16):
        x = i * .5 - 3.75
        y = (x / 4) ** 2 * .8 - .8
        bunting.box(x, y, 0, .52, .025, .025, CREAM)
        for points in ([(x - .17, y, 0), (x + .17, y, 0), (x, y - .4, 0)], [(x + .17, y, 0), (x - .17, y, 0), (x, y - .4, 0)]):
            bunting.face(points, linear(colors[i % 5]))
    save(bunting, "range-bunting")
    props = Mesh().box(-.8, 0, 0, 1.2, .7, .8, "e0b95a").box(-.7, .7, .1, 1, .55, .7, "d2a84a").box(.4, 0, .3, .8, .8, .8, WOOD)
    props.round(1.15, 0, -.1, [(0, .3), (.45, .4), (.9, .3)], ["9a5f38", "ab6d42"], 10)
    save(props.round(1.15, .25, -.1, [(0, .39), (.08, .4)], "4a3a38", 10), "range-props")
    plank = Mesh()
    for i in range(6):
        plank.box(i * .3 - .75, 0, 0, .285, 1.9 + .1 * ((i * 7) % 3 - 1), .08, "c68c54" if i % 2 else WOOD)
    for y in (.35, 1.45):
        plank.box(0, y, -.07, 1.75, .16, .06, DARK)
    save(plank, "obstacle-plank")
    # The bullseye hangs on the plank until a shot knocks it off. It lands face up.
    for i, tilt in enumerate((0, 25, 55, 90)):
        disc = Mesh().add(board(circle(0, 0, .4), "d9534a", thick=.05), board(circle(0, 0, .24), CREAM, thick=.05).moved(z=-.03),
                          board(circle(0, 0, .1), "d9534a", thick=.05).moved(z=-.06))
        save(disc.turned((0, 0, 0), x=tilt), f"bullseye-{i}")
    fir = Mesh().box(0, 0, 0, .34, .6, .1, DARK)
    for y, w, h, tint in ((.45, 2, .95, "3f8a4e"), (1.1, 1.6, .85, "4fa05c"), (1.7, 1.15, .9, "65b46c")):
        fir.add(board([(-w / 2, y), (w / 2, y), (0, y + h)], tint).moved(z=-y * .02))
    save(fir, "obstacle-tree")
    wagon = Mesh().add(board([(-1.5, .5), (1.5, .5), (1.35, 1.1), (-1.35, 1.1)], "d98a3d"), board([(-1.25, 1.1), (1.25, 1.1), (1.15, 1.6), (.7, 1.8), (-.7, 1.8), (-1.15, 1.6)], CREAM))
    for x in (-.85, .85):
        wagon.add(board(circle(x, .42, .42), DARK).moved(z=-.08), board(circle(x, .42, .3), "e6b65c").moved(z=-.11), board(circle(x, .42, .09), DARK).moved(z=-.14))
    save(wagon, "obstacle-wagon")
    cloud = Mesh()
    for x, y, r in ((-.75, -.12, .42), (.78, -.14, .4), (0, .05, .55), (-.35, .15, .4), (.42, .12, .42)):
        cloud.add(board(circle(x, y, r), "f3f7ff", "8fb3d9").moved(z=rng.uniform(-.05, .05)))
    for x in (-.6, .6):
        cloud.box(x, .4, .05, .04, 7, .04, "d8c08a")
    save(cloud, "obstacle-cloud")
    for name, make in (("blob", blob), ("imp", imp), ("brute", brute), ("moth", moth)):
        for i in range(8):
            save(make(i / 8), f"monster-{name}-{i}")
        for i in range(8):
            beaten = i > 0
            save((tumble if name == "moth" else fall)(make, i), f"monster-{name}-fall-{i}")
        beaten = False
    for i in range(8):
        save(owl(i / 8), f"friend-owl-{i}")
        save(owl(i / 8, True), f"friend-owl-fly-{i}")
    bow = Mesh().box(0, -.05, -.25, .07, .08, .62, "a0683c").box(0, -.2, .02, .06, .18, .09, DARK).box(0, .035, -.32, .025, .025, .5, CREAM)
    for side in (-1, 1):
        bow.add(Mesh().box(side * .17, -.03, -.5, .36, .05, .06, "d9534a").turned((0, 0, -.5), y=side * -18))
        bow.add(Mesh().box(side * .16, 0, -.3, .36, .012, .012, "fff6e0").turned((0, 0, -.2), y=side * 26))
    save(bow.moved(scale=(.62, .62, .8)), "range-crossbow")


if __name__ == "__main__":
    build()
