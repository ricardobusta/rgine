"""Rebuild the meshes of Rush Hour."""
import math
from pathlib import Path
import random
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

rng = random.Random(11)
SAMPLE = "rush-hour"
WALKERS = {  # skin, hair, top, legs, height, shoulder width
    "a": ("e0ac84", "3a2a22", "e2574c", "2d3b58", 1.75, .23), "b": ("8d5a3c", "1d1614", "f2c14e", "3b3f4a", 1.68, .21),
    "c": ("f0c8a4", "b5642f", "3f8fd2", "7a6a55", 1.82, .25), "d": ("6b4530", "17110f", "6ab58a", "23283a", 1.6, .2),
    "e": ("d79f77", "8f8f96", "8c6bb8", "4a4f63", 1.7, .24), "f": ("f3d2b5", "e0c16a", "ef8bb0", "e9e4d8", 1.55, .19),
    "g": ("a8734d", "2a1c18", "f3f0e6", "35507a", 1.88, .26), "h": ("c98f66", "4a2e20", "ee8a3c", "20242f", 1.62, .22)}

BUILDINGS = {  # height, walls, trim, glass, roof
    "a": (16, "c96f53", "ede0c8", "35506b", "8b8f98"), "b": (28, "d8c7a3", "7c8794", "3d6482", "a9a59b"),
    "c": (22, "7f9fb0", "eef0ea", "2f4a63", "6d7681"), "d": (38, "e4e1d8", "56657a", "4a7ea3", "9aa0a8"),
    "e": (13, "e0a15b", "fbf0d9", "3a4d5c", "a75d48"), "f": (32, "8a6f8f", "d9cfdf", "39476b", "777286")}


def walker(look, phase, near):
    skin, hair, top, legs, height, wide = look
    mesh = Mesh()
    swing = math.sin(phase * math.tau) * 27
    bob = abs(math.cos(phase * math.tau)) * .03
    sides = 6 if near else 3
    for side, angle in ((-1, swing), (1, -swing)):
        leg = Mesh().round(side * .09, 0, 0, [(.04, .055), (height * .47, .09)], legs, sides)
        if near:
            leg.box(side * .09, 0, -.05, .1, .07, .24, "2a2422")
        mesh.add(leg.turned((0, height * .47, 0), x=angle))
        if near:
            arm = Mesh().round(side * (wide + .05), height * .47, 0, [(0, .045), (height * .33, .06)], top, 5)
            arm.ball(side * (wide + .05), height * .45, 0, .05, .06, .05, skin, 5, 3)
            mesh.add(arm.turned((0, height * .79, 0), x=-angle * .8))
    mesh.round(0, height * .45, 0, [(0, wide * .8), (height * .2, wide * .78), (height * .36, wide)], top, 8 if near else 4, .62)
    if near:
        mesh.ball(0, height * .905, 0, .115, .14, .125, skin, 8, 5)
        mesh.ball(0, height * .935, .025, .13, .13, .13, hair, 8, 4)
    else:
        mesh.box(0, height * .82, 0, .22, .26, .22, hair)
    return mesh.moved(y=bob)


def street(mesh, length):
    mesh.box(0, -.3, 0, 12, .3, length, "4a4d57", "565a66")
    for side in (-1, 1):
        mesh.box(side * 8, -.3, 0, 4, .42, length, "b9b2a4", "cfc8b8")
        mesh.box(side * 6.1, -.3, 0, .2, .44, length, "8f8a80")
    return mesh


def building(name, height, wall, trim, glass, roof, night=False):
    """At night more windows are lit, and they are brighter than the walls."""
    mesh = Mesh()
    lamp = shade(linear("ffc46b"), 3.4) if night else linear("ffe0a0")
    mesh.box(0, 0, 0, 23, 4.2, 23, trim)
    mesh.box(0, 4.2, 0, 21, height - 4.2, 21, wall, roof)
    mesh.box(0, height, 0, 21.8, .7, 21.8, trim, roof)
    mesh.box(0, height + .7, 0, 19.4, .05, 19.4, roof)
    for side in range(4):
        part = Mesh()
        for column in range(6):
            x = column * 3.4 - 8.5
            part.box(x, .3, -11.5, 2.5, 3, .3, shade(lamp, .6) if night else glass)
            for floor in range(int((height - 5) // 3.4)):
                lit = lamp if rng.random() < (.42 if night else .16) else glass
                part.box(x, 5.4 + floor * 3.4, -10.5, 2.1, 1.9, .24, lit)
        part.box(0, 3.5, -12, 21, .22, 1.6, rng.choice(["d9594c", "f0b84a", "4f9d94", "f2ead8"]))
        mesh.add(part.turned((0, 0, 0), y=side * 90))
    for _ in range(5):
        mesh.box(rng.uniform(-7, 7), height + .7, rng.uniform(-7, 7), rng.uniform(1.5, 4), rng.uniform(1, 3), rng.uniform(1.5, 4), "9a9da6")
    return mesh.save(SAMPLE, name)


def car(name, paint, length=4.1, height=.75, taxi=False):
    mesh = Mesh()
    mesh.box(0, .32, 0, 1.75, height * .62, length, paint)
    cabin = [(-.72, -.55), (.72, -.55), (.72, 1.1), (-.72, 1.1)]
    if length < 6:
        base = .32 + height * .62
        mesh.loft([[(x, base, z) for x, z in cabin], [(x * .82, base + .55, z * .68 + .1) for x, z in cabin]], linear("22303f"))
        mesh.box(0, base + .55, .3, 1.2, .04, 1.05, paint)
    else:
        mesh.box(0, 1.6, 0, 2.3, .95, length - .3, "22303f")
        mesh.box(0, .4, 0, 2.4, 1.2, length, paint)
        mesh.box(0, 2.55, 0, 2.4, .35, length, "f4f0e4")
    if taxi:
        mesh.box(0, 1.35, .3, .6, .2, .25, "fff3c4")
    wide = 1.2 if length > 6 else .88
    for x in (-1, 1):
        for z in (-.31, .31):
            wheel = Mesh().round(0, -.1, 0, [(0, .34), (.2, .34)], "17181c", 10).turned((0, 0, 0), z=90)
            mesh.add(wheel.moved(x * (wide - .05), .34, z * length))
        mesh.box(x * .6, .55, -length / 2, .32, .16, .06, "fff3cf")
        mesh.box(x * .6, .55, length / 2, .32, .16, .06, "c7352f")
    return mesh.save(SAMPLE, name)


def signs():
    """The marks that show what may move. They face negative Z, the way a car drives."""
    for name, tint in (("stop", "ff3b30"), ("go", "3ee07a")):
        color = shade(linear(tint), 1.5)
        mesh = Mesh().box(0, .02, 0, 5.4, .06, .7, color)
        for x in (-2.95, 2.95):  # Lamps on both sides, so that the buildings never hide both.
            mesh.box(x, 0, 0, .16, 2.1, .16, "39424e").ball(x, 2.4, 0, .42, .42, .42, color, 10, 6)
        mesh.save(SAMPLE, "city-line-" + name)
    for name, tint in (("street", "4aa8ff"), ("avenue", "ffb02e")):
        mesh = Mesh()
        for z in (0, 2.4, 4.8):
            for side in (-1, 1):
                points = [(0, .03, z - 1.3), (side * 1.7, .03, z + .3), (side * 1.7, .03, z + 1.2), (0, .03, z - .4)]
                mesh.face(points, linear(tint), (0, -1, z))
        mesh.save(SAMPLE, "city-arrow-" + name)
    walk = Mesh()
    for side in range(4):
        part = Mesh()
        for stripe in range(10):
            part.box(stripe * 1.2 - 5.4, .01, -8, .62, .03, 3.2, shade(linear("3ee07a"), 1.3))
        walk.add(part.turned((0, 0, 0), y=side * 90))
    walk.save(SAMPLE, "city-walk")
    alert = Mesh().ball(0, 0, 0, 1.25, 1.25, .3, shade(linear("ff3b30"), 1.4), 16, 8)
    for z in (-.3, .3):
        alert.box(0, -.15, z, .32, .95, .12, shade(linear("ffffff"), 1.4)).box(0, -.72, z, .32, .32, .12, shade(linear("ffffff"), 1.4))
    alert.save(SAMPLE, "city-alert")
    van = Mesh().box(0, .4, 0, 2, 1.1, 5, "f7f5ef").box(0, 1.5, .5, 2, .95, 4, "f7f5ef")
    van.box(0, 1.5, -1.75, 1.8, .75, .6, "22303f").box(0, .95, .3, 2.06, .28, 4.4, "e2483d")
    for side in (-1, 1):
        van.box(side * 1.01, 1.6, .9, .06, .7, .22, "e2483d").box(side * 1.01, 1.84, .9, .06, .22, .7, "e2483d")
        van.box(side * .5, 2.45, -.9, .7, .26, .4, shade(linear("ff3b30" if side < 0 else "3b7bff"), 2.2))
        for z in (-1.6, 1.6):
            wheel = Mesh().round(0, -.1, 0, [(0, .38), (.2, .38)], "17181c", 10).turned((0, 0, 0), z=90)
            van.add(wheel.moved(side * .95, .38, z))
    van.save(SAMPLE, "ambulance")


def build():
    for letter, look in WALKERS.items():
        for frame in range(8):
            walker(look, frame / 8, True).save(SAMPLE, f"walker-{letter}-{frame}")
        for frame in range(4):
            walker(look, frame / 4, False).save(SAMPLE, f"walker-{letter}-far-{frame}")
    road = street(Mesh(), 12)
    for z in range(-5, 6, 4):
        road.box(0, 0, z, .16, .012, 1.9, "f3ead0")
    road.save(SAMPLE, "city-street")
    road.turned((0, 0, 0), y=90).save(SAMPLE, "city-street-x")
    cross = Mesh().box(0, -.3, 0, 20, .3, 20, "4a4d57", "565a66")
    for x in (-1, 1):
        for z in (-1, 1):
            cross.box(x * 8, -.29, z * 8, 4, .41, 4, "b9b2a4", "cfc8b8")
    for side in range(4):
        part = Mesh()
        for stripe in range(10):
            part.box(stripe * 1.2 - 5.4, 0, -8, .62, .012, 3.2, "f5efdf")
        cross.add(part.turned((0, 0, 0), y=side * 90))
    cross.save(SAMPLE, "city-crossing")
    plaza = Mesh().box(0, 0, 0, 24, .12, 24, "c9bfa9", "dbd1ba")
    plaza.round(0, .12, 0, [(0, 4), (.6, 4), (.6, 3.6), (.35, 3.6)], ["e6dfcf", "e6dfcf", "b8b2a4"], 20)
    plaza.round(0, .46, 0, [(0, 3.6), (.02, 3.6)], "59b7cf", 20)
    plaza.round(0, .4, 0, [(0, .5), (1.4, .3), (1.5, 1.3), (1.7, 1.4)], "e6dfcf", 12)
    for x in (-1, 1):
        for z in (-1, 1):
            plaza.box(x * 8, .12, z * 8, 5, .5, 5, "b0a690", "6fa65a")
            for _ in range(14):
                plaza.ball(x * 8 + rng.uniform(-2.1, 2.1), .75, z * 8 + rng.uniform(-2.1, 2.1), .3, .3, .3,
                           rng.choice(["f27d8d", "f7d35e", "ffffff", "4f8a45", "4f8a45"]), 6, 3)
    plaza.save(SAMPLE, "city-plaza")
    for name, style in BUILDINGS.items():
        building("city-building-" + name, *style)
    signs()
    tree = Mesh().round(0, 0, 0, [(0, .16), (2.2, .1)], "7a5a40", 6)
    for x, y, z, r in ((0, 3.2, 0, 1.25), (.7, 2.7, .3, .8), (-.6, 2.8, -.4, .85)):
        tree.ball(x, y, z, r, r * .95, r, rng.choice(["5c9a4f", "6bab58"]), 8, 5)
    tree.save(SAMPLE, "city-tree")
    lamp = Mesh().round(0, 0, 0, [(0, .14), (.4, .07), (4.6, .05)], "39424e", 6)
    lamp.box(0, 4.6, -.6, .3, .14, 1.5, "39424e").box(0, 4.55, -1.1, .24, .06, .4, "fff1c0").save(SAMPLE, "city-lamp")
    light = Mesh().round(0, 0, 0, [(0, .1), (3.4, .07)], "39424e", 6).box(0, 2.7, 0, .36, 1, .3, "22262d")
    for y, tint in ((3.42, "e2483d"), (3.12, "f2b63c"), (2.82, "4fc76d")):
        light.box(0, y, -.16, .2, .2, .05, tint)
    light.save(SAMPLE, "city-light")
    Mesh().box(0, 0, 0, 2.6, 2.3, 2, "e9dcc0").box(0, 2.3, 0, 3.2, .3, 2.7, "d9594c").box(0, 1, -1.05, 2, .9, .1, "3a4d5c").save(SAMPLE, "city-kiosk")
    Mesh().box(0, .4, 0, 1.8, .1, .5, "a8754a").box(0, .5, .24, 1.8, .45, .08, "a8754a").box(-.7, 0, 0, .1, .4, .45, "39424e").box(.7, 0, 0, .1, .4, .45, "39424e").save(SAMPLE, "city-bench")
    Mesh().box(0, 2.4, 0, 4, .12, 1.6, "39424e").box(0, 0, .7, 4, 2.4, .06, "8fc0d6").box(-1.9, 0, 0, .1, 2.4, .1, "39424e").box(1.9, 0, 0, .1, 2.4, .1, "39424e").box(0, .45, .4, 3, .1, .45, "a8754a").save(SAMPLE, "city-bus-stop")
    for name, paint in (("a", "d9483f"), ("b", "3d7fc4"), ("c", "eceae2")):
        car("car-" + name, paint)
    car("car-taxi", "f5bd30", taxi=True)
    car("bus", "3f9d8b", 10, 1.2)
    for name, style in BUILDINGS.items():
        building(f"city-building-{name}-night", *style, night=True)


if __name__ == "__main__":
    build()
