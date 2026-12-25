"""Rebuild the meshes of Lantern Isles."""
import math
from pathlib import Path
import random
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear  # noqa: E402

rng = random.Random(5)
SAMPLE = "lantern-isles"
GRASS, SOIL, ROCK = "7cc05a", "a56b47", ["7b6a86", "8d7a94", "a08aa0"]


def hero(run=None, lean=0., arms=0., crouch=0., legs=(0, 0)):
    """The fox. `run` is the phase of the stride."""
    fur, dark, cream = "f0813a", "5a2f26", "fff0d8"
    swing = math.sin(run * math.tau) * 42 if run is not None else 0
    mesh = Mesh()
    for side, bend in ((-1, legs[0] + swing), (1, legs[1] - swing)):
        leg = Mesh().round(side * .11, 0, 0, [(.02, .07), (.32, .09)], fur, 7)
        leg.box(side * .11, 0, -.05, .15, .1, .26, dark)
        mesh.add(leg.turned((side * .11, .34, 0), x=bend))
        arm = Mesh().round(side * .25, .34, 0, [(0, .05), (.27, .06)], fur, 6).ball(side * .25, .33, 0, .07, .07, .07, dark, 6, 4)
        mesh.add(arm.turned((side * .22, .6, 0), x=-bend * .9, z=side * (12 + arms)))
    mesh.round(0, .28, 0, [(0, .15), (.1, .22), (.3, .19), (.38, .13)], ["e2723a", fur, fur], 10)
    mesh.ball(0, .46, -.1, .14, .17, .13, cream, 8, 5)
    mesh.round(0, .62, 0, [(0, .2), (.05, .23), (.1, .19)], "3f8fd2", 10)
    mesh.box(.1, .5, .16, .1, .16, .05, "3f8fd2")
    mesh.ball(0, .86, 0, .24, .21, .22, fur, 10, 7)
    mesh.ball(0, .79, -.16, .13, .1, .17, cream, 8, 5).ball(0, .82, -.33, .04, .035, .04, dark, 6, 4)
    for side in (-1, 1):
        mesh.ball(side * .1, .89, -.19, .034, .05, .025, "241a1a", 6, 4)
        ear = Mesh().round(side * .14, .98, .02, [(0, .09), (.24, 0)], fur, 5, .5)
        ear.round(side * .14, 1.12, .02, [(0, .045), (.11, 0)], dark, 5, .5)
        mesh.add(ear.turned((side * .14, 1, 0), z=-side * 12))
    tail = Mesh().ball(0, .46, .42, .13, .13, .26, fur, 8, 6).ball(0, .48, .62, .09, .09, .13, cream, 8, 5)
    mesh.add(tail.turned((0, .36, .16), x=-24 - swing * .2))
    return mesh.turned((0, .35, 0), x=-lean).moved(y=-crouch, scale=(1 + crouch, 1 - crouch, 1 + crouch))


def island(width, depth, thick, top=GRASS, tufts=True):
    """A flat top with rock hanging below it."""
    mesh = Mesh()
    outline = []
    count = 20
    for i in range(count):
        a = i * math.tau / count
        c, s = math.cos(a), math.sin(a)
        k = 1 / max(abs(c), abs(s)) ** .82
        outline.append((c * k, s * k))
    rings, colors = [], []
    for level, (drop, size) in enumerate(((thick, .12), (thick * .66, .5), (thick * .34, .8), (.42, .98))):
        rings.append([(x * width / 2 * size * rng.uniform(.88, 1.08), -drop * rng.uniform(.93, 1.05), z * depth / 2 * size * rng.uniform(.88, 1.08)) for x, z in outline])
        colors.append(ROCK[level % 3] if level < 3 else SOIL)
    rings.append([(x * width / 2, -.2, z * depth / 2) for x, z in outline])
    rings.append([(x * width / 2, 0, z * depth / 2) for x, z in outline])
    mesh.loft(rings, [linear(c) for c in (*colors[:4], top)], (True, False))
    mesh.face(rings[-1], linear(top), (0, -1, 0))
    if tufts:
        for _ in range(int(width * depth / 2.2)):
            x, z = rng.uniform(-.44, .44) * width, rng.uniform(-.44, .44) * depth
            r = rng.uniform(.12, .4)
            mesh.round(x, 0, z, [(.004, r), (.02, r * .8)], rng.choice(["8ccc66", "6db351", "98d472"]), 6)
    return mesh


def tree(palm=False):
    mesh = Mesh()
    if palm:
        # One bent trunk up to the crown. Each band flares under the next, like old leaf scars.
        rings, colors = [], []
        for i in range(7):
            for step, flare in ((i, 1), (i + .9, 1.22)):
                height, radius = step / 6.9, (.2 - step * .014) * flare
                rings.append([(.95 * height ** 1.8 + radius * math.cos(k * math.tau / 7), 2.85 * height,
                               radius * math.sin(k * math.tau / 7)) for k in range(7)])
                colors.append(linear("b58455" if i % 2 else "a07148"))
        mesh.loft(rings, colors[:-1])
        for i in range(7):
            leaf = Mesh().ball(0, 0, -.8, .22, .07, .85, "4fae62" if i % 2 else "68c274", 6, 4)
            mesh.add(leaf.turned((0, 0, 0), x=-22).turned((0, 0, 0), y=i * 360 / 7).moved(.95, 2.85, 0))
        return mesh
    mesh.round(0, 0, 0, [(0, .24), (.3, .16), (1.5, .12)], "8a5a43", 7)
    for y, r, tint in ((1.7, 1.05, "3f9a72"), (2.35, .85, "52b07c"), (2.95, .55, "70c78c")):
        mesh.ball(0, y, 0, r, r * .62, r, tint, 9, 6)
    return mesh


def lantern(lit):
    stone, glow = ("cfc3d6", "ffd766") if lit else ("9a90a8", "4a4560")
    mesh = Mesh().round(0, 0, 0, [(0, .36), (.14, .34), (.16, .17), (.7, .13)], stone, 8)
    mesh.box(0, .7, 0, .62, .08, .62, stone).box(0, .78, 0, .36, .36, .36, glow, glow)
    for x in (-1, 1):
        for z in (-1, 1):
            mesh.box(x * .22, .78, z * .22, .06, .36, .06, stone)
    return mesh.round(0, 1.14, 0, [(0, .48), (.1, .3), (.26, 0)], "ff9f5a" if lit else "6f6684", 4)


def lighthouse(lit):
    mesh = Mesh().round(0, 0, 0, [(0, 2), (.4, 2), (.5, 1.7)], "8d8298", 16)
    bands = [(0, 1.65), (1.9, 1.5), (3.8, 1.35), (5.7, 1.2), (7.6, 1.08), (8.6, 1.02)]
    mesh.round(0, .5, 0, bands, ["f7efe2", "e2604f", "f7efe2", "e2604f", "f7efe2"], 16)
    mesh.round(0, 9.1, 0, [(0, 1.5), (.2, 1.5), (.24, 1.1)], "4d4766", 16)
    mesh.round(0, 9.3, 0, [(0, .8), (1.3, .8)], "ffe58a" if lit else "5d6a86", 12)
    mesh.round(0, 10.6, 0, [(0, 1.25), (.5, .8), (1.4, 0)], "e2604f", 12)
    mesh.box(0, .5, -1.62, 1.5, 2.3, .3, "8d8298").box(0, .5, -1.8, 1.1, 1.9, .1, "ffd766" if lit else "5a3b34")
    return mesh.turned((0, 0, 0), y=180)


def beetle(phase):
    mesh = Mesh()
    for side in (-1, 1):
        for i in range(3):
            lift = max(0, math.sin((phase + i / 3 + (side > 0) / 2) * math.tau)) * .07
            mesh.box(side * .34, lift, i * .24 - .24, .09, .22, .1, "33264a")
    mesh.ball(0, .3, .05, .38, .34, .45, "8a4fc0", 10, 6).box(0, .4, .05, .03, .24, .8, "5c2f8c")
    mesh.ball(0, .28, -.42, .2, .18, .18, "46326a", 8, 5)
    for side in (-1, 1):
        mesh.ball(side * .11, .36, -.55, .07, .08, .05, "fff6d8", 6, 4).ball(side * .11, .36, -.6, .03, .04, .02, "241a30", 5, 3)
        mesh.ball(side * .2, .5, .12, .09, .05, .11, "f2c14e", 6, 3)
    return mesh


def build():
    def save(mesh, name):
        mesh.save(SAMPLE, name)
    for i in range(4):
        wave = math.sin(i * math.tau / 4)
        save(hero(arms=wave * 4, crouch=.012 + wave * .012), f"hero-idle-{i}")
        save(hero(arms=130 + wave * 22, crouch=max(0, -wave) * .06).moved(y=max(0, wave) * .25), f"hero-cheer-{i}")
    for i in range(8):
        save(hero(run=i / 8, lean=11).moved(y=abs(math.sin(i / 4 * math.pi)) * .05), f"hero-run-{i}")
    save(hero(lean=6, arms=60, legs=(38, -30)), "hero-jump-0")
    save(hero(lean=-6, arms=105, legs=(-18, 16)), "hero-fall-0")
    save(hero(crouch=.16, arms=30), "hero-land-0")
    save(hero(crouch=.08, arms=16), "hero-land-1")
    save(island(10, 10, 6), "isle-large")
    save(island(6, 6, 4), "isle-medium")
    save(island(3, 3, 2.6), "isle-small")
    save(island(3, 9, 3.4), "isle-long")
    ruins = island(6, 6, 4, "c9bda6", False)
    for x in range(4):
        for z in range(4):
            ruins.box(x * 1.36 - 2.04, -.02, z * 1.36 - 2.04, 1.26, .04, 1.26, rng.choice(["d9ceb8", "cbbfa8", "c0b49e"]))
    for x, h in ((-2.6, 2.2), (2.6, 1.3)):
        ruins.round(x, 0, -2.6, [(0, .34), (.2, .34), (.22, .25), (h, .23)], "e2d8c4", 8)
    save(ruins, "isle-ruins")
    platform = Mesh()
    for i in range(5):
        platform.box(i * .5 - 1, -.14, 0, .47, .14, 2.5, "c08a55" if i % 2 else "b07a48")
    save(platform.box(0, -.4, -.9, 2.5, .26, .2, "7a5238").box(0, -.4, .9, 2.5, .26, .2, "7a5238"), "isle-platform")
    bridge = Mesh()
    for i in range(15):
        bridge.box(0, -.12, i * .4 - 2.8, 2, .12, .34, "c08a55" if i % 2 else "a9764a")
    for x in (-1, 1):
        for i in range(4):
            bridge.box(x * .98, 0, i * 1.9 - 2.85, .1, .8, .1, "7a5238")
        bridge.box(x * .98, .68, 0, .05, .06, 5.8, "e6d3a4")
    save(bridge, "isle-bridge")
    steps = Mesh()
    for i in range(3):
        steps.box(0, 0, -.5 - i, 3, .5 * (i + 1), 1, "cbbfa8", "ddd2bc")
    save(steps, "isle-steps")
    save(tree(), "isle-tree")
    save(tree(True), "isle-palm")
    bush = Mesh()
    for x, z, r in ((0, 0, .5), (.45, .1, .36), (-.42, -.08, .38)):
        bush.ball(x, r * .7, z, r, r * .8, r, "58b06b", 8, 5)
    save(bush, "isle-bush")
    flowers = Mesh()
    for _ in range(11):
        x, z = rng.uniform(-.7, .7), rng.uniform(-.7, .7)
        flowers.box(x, 0, z, .04, .3, .04, "4f9a56").ball(x, .33, z, .1, .06, .1, rng.choice(["ff7f9d", "ffe27a", "ffffff", "b58cff"]), 6, 3)
    save(flowers, "isle-flowers")
    save(Mesh().ball(0, .25, 0, .6, .5, .5, "9a8aa0", 7, 5).ball(.55, .12, .25, .3, .26, .3, "87788f", 6, 4), "isle-rock")
    save(Mesh().box(-.7, 0, 0, .12, .7, .12, "a9764a").box(.7, 0, 0, .12, .7, .12, "a9764a").box(0, .42, 0, 1.6, .12, .07, "c08a55").box(0, .2, 0, 1.6, .1, .07, "c08a55"), "isle-fence")
    far = Mesh()
    for x, y, z, s in ((-14, 2, 0, 9), (0, -3, -8, 13), (13, 4, 3, 8)):
        far.add(island(s, s, s * .7, "86b98a", False).moved(x, y, z), Mesh().ball(x, y + s * .16, z, s * .2, s * .24, s * .2, "5f9c86", 7, 5))
    save(far, "isle-far")
    clouds = Mesh()
    for _ in range(120):
        x, z = rng.uniform(-30, 30), rng.uniform(-30, 30)
        r = rng.uniform(3, 6)
        clouds.ball(x, -r * .42, z, r, r * .4, r, rng.choice(["fff2e8", "ffe3dc", "f6d4e0", "ffeadb"]), 9, 5)
    save(clouds, "isle-clouds")
    for lit in (False, True):
        save(lantern(lit), "lantern-on" if lit else "lantern-off")
        save(lighthouse(lit), "lighthouse-lit" if lit else "lighthouse")
    save(Mesh().ball(0, 0, 0, .16, .25, .05, "ffc93c", 8, 6).box(0, -.3, 0, .04, .12, .04, "c98a2b"), "coin")
    spring = Mesh().round(0, 0, 0, [(0, .26), (.36, .2)], "fbe8cf", 8).round(0, .3, 0, [(0, .6), (.12, .58), (.24, .36), (.3, 0)], "ea5a78", 12)
    for i in range(6):
        spring.ball(math.cos(i * 1.047) * .38, .5, math.sin(i * 1.047) * .38, .09, .04, .09, "fff3e2", 6, 3)
    save(spring, "spring")
    for i in range(8):
        save(beetle(i / 8), f"beetle-{i}")


if __name__ == "__main__":
    build()
