"""Rebuild the simple stand-in meshes of the hall, the light puzzles and the artifact."""
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

Mesh.folder = "assets/shapes"

SAMPLE = "sunwake"
INK, ROCK, BRASS, GOLD = "252445", "433957", "d79356", "ffe2a1"


def band(mesh, x, y, z, r, tube, color, axis="z", sides=20):
    """A ring of square bars."""
    ring = Mesh()
    points = []
    for i in range(sides):
        a = i * math.tau / sides
        c, s = math.cos(a), math.sin(a)
        points.append([(c * (r + u), s * (r + u), v) for u, v in ((-tube, -tube), (tube, -tube), (tube, tube), (-tube, tube))])
    for i in range(sides):
        low, high = points[i], points[(i + 1) % sides]
        middle = [sum(p[k] for p in low + high) / 8 for k in range(3)]
        for k in range(4):
            tint = color if isinstance(color, tuple) else linear(color)
            ring.face([low[k], low[(k + 1) % 4], high[(k + 1) % 4], high[k]], shade(tint, (1.25, 1.05, .8, .65)[k]), middle)
    if axis == "y":
        ring.turned((0, 0, 0), x=90)
    if axis == "x":
        ring.turned((0, 0, 0), y=90)
    return mesh.add(ring.moved(x, y, z))


def crystal(mesh, x, y, z, r, h, colors):
    """An octahedron with one tint for each side."""
    ring = [(x + r * math.cos(i * math.tau / 6), y, z + r * math.sin(i * math.tau / 6)) for i in range(6)]
    for i in range(6):
        a, b = ring[i], ring[(i + 1) % 6]
        mesh.face([a, b, (x, y + h, z)], linear(colors[i % len(colors)]), (x, y, z))
        mesh.face([a, b, (x, y - h, z)], linear(colors[(i + 2) % len(colors)]), (x, y, z))
    return mesh


def pedestal(height=.72):
    mesh = Mesh().box(0, 0, 0, .9, .12, .9, INK).box(0, .12, 0, .74, .07, .74, BRASS, GOLD)
    return mesh.box(0, .19, 0, .52, height - .29, .52, ROCK).box(0, height - .1, 0, .68, .1, .68, INK, BRASS)


def hall():
    mesh = Mesh()
    floor = ["4c456e", "544c78", "48426a", "5a5280"]
    for i in range(18):
        for j in range(24):
            mesh.box(i - 8.5, -.08, j - 11.5, .98, .08, .98, INK, floor[(i * 7 + j * 5 + i * j) % 4])
    mesh.box(0, -.3, 0, 18, .2, 24, INK)
    # Walls with an opening for each door.
    for side in (-1, 1):
        mesh.box(side * 9.2, 0, 0, .4, 7, 24, "3a3260")
        for z in (-12.2, 12.2):
            mesh.box(side * 5.7, 0, z, 7, 7, .4, "3f3668")
            mesh.box(side * 2.15, 0, z, .3, 4.7, .7, INK).box(side * 1.98, 0, z, .06, 4.6, .76, BRASS, GOLD)
        for z in range(-10, 11, 5):
            mesh.box(side * 8.4, 0, z, 1.1, .5, 1.1, INK, BRASS).box(side * 8.4, .5, z, .76, 5.5, .76, ROCK)
            mesh.box(side * 8.4, 6, z, 1.2, .3, 1.2, INK).box(side * 8, .7, z, .03, 5, .1, BRASS)
            if z < 10:
                banner = side * 8.94
                mesh.box(banner, 2.4, z + 2.5, .05, 3, 1.3, "8f2f57").box(banner - side * .04, 3.5, z + 2.5, .04, .5, .5, GOLD)
        mesh.box(side * 8.9, .8, 0, .06, .1, 24, BRASS)
    for z in (-12.2, 12.2):
        mesh.box(0, 4.5, z, 4.6, 2.5, .4, "3f3668").box(0, 4.5, z, 4.7, .16, .72, BRASS, GOLD)
    band(mesh, 0, 5.7, -11.9, .75, .07, "ffcf87")
    crystal(mesh, 0, 5.7, -11.9, .3, .45, ["ffb25a", "ffe39b", "ff8a4e"])
    # Roof beams leave the evening sky open.
    for z in range(-10, 11, 5):
        mesh.box(0, 6.4, z, 18, .5, .7, INK).box(0, 6.36, z, 18, .05, .74, BRASS)
    for x in (-7.2, 0, 7.2):
        mesh.box(x, 6.55, 0, .5, .35, 24, INK)
    for x in (-7, 7):
        mesh.box(x, .002, 0, .05, .012, 21, BRASS, GOLD)
    for z in (-10.4, 10.4):
        mesh.box(0, .002, z, 14, .012, .05, BRASS, GOLD)
    for x in range(-6, 7, 2):
        for z in range(-8, 9, 2):
            mesh.box(x, .002, z, .16, .008, .16, "8b6a78", "a88074")
    return mesh


def door(side):
    """`side` is 1 when the leaf reaches to the right of its hinge."""
    mesh = Mesh().box(side, 0, 0, 1.98, 4.5, .16, "5a3f6e")
    for y in (.1, 2.1, 4.2):
        mesh.box(side, y, 0, 1.9, .16, .22, BRASS, GOLD)
    for x in (.12, 1.86):
        mesh.box(side * x, .1, 0, .12, 4.3, .2, BRASS)
    band(mesh, side * 1.84, 2.9, .05, .5, .05, GOLD, sides=16)
    return crystal(mesh, side * 1, 1.2, .1, .22, .4, ["ff9c59", "ffe39b", "db4562"])


def altar():
    mesh = Mesh()
    for i, (r, h, tint) in enumerate(((1.25, .22, INK), (1.05, .2, ROCK), (.78, .6, INK), (.9, .16, BRASS))):
        y = (0, .22, .42, 1.02)[i]
        mesh.round(0, y, 0, [(0, r), (h, r)], tint, 12)
    for i in range(3):
        a = math.radians(i * 120)
        crystal(mesh, math.sin(a) * .62, 1.3, math.cos(a) * .62, .08, .16, ["ffb25a", "ffe39b"])
    return mesh


def target(lit):
    mesh = pedestal()
    band(mesh, 0, 1.2, 0, .36, .035, GOLD if lit else BRASS)
    return crystal(mesh, 0, 1.2, 0, .2, .32, ["fff3c4", "ffe39b", "ffc86a"] if lit else ["5b4f86", "6f629c", "473d6d"])


def build():
    def save(mesh, name):
        mesh.save(SAMPLE, name)
    save(hall(), "hall")
    save(door(1), "hall-door-left")
    save(door(-1), "hall-door-right")
    source = pedestal()
    crystal(source, 0, 1.2, 0, .24, .4, ["ffc55c", "fff3c4", "ff9c59"])
    band(source, 0, 1.2, -.3, .16, .04, GOLD, sides=12)
    save(source, "light-source")
    # The mirror looks halfway between negative Z and positive X.
    glass = Mesh().box(0, .82, 0, .74, .8, .08, "8f7ad0")
    glass.box(0, .85, -.05, .66, .74, .02, "bff4ff", "eaffff").box(0, .78, 0, .86, .06, .16, BRASS).box(0, 1.6, 0, .86, .06, .16, BRASS)
    for x in (-.4, .4):
        glass.box(x, .78, 0, .06, .86, .14, BRASS, GOLD)
    save(pedestal().add(glass.turned((0, 0, 0), y=-45)), "light-mirror")
    save(target(False), "light-target-off")
    save(target(True), "light-target-on")
    beam = Mesh().box(0, -.04, 0, .08, .08, 2, "ffe9a0", "fffbe0")
    save(beam, "light-beam")
    ring = band(Mesh(), 0, 0, 0, .42, .06, "ffb95e")
    for i in range(8):
        a = i * math.tau / 8
        crystal(ring, math.cos(a) * .42, math.sin(a) * .42, 0, .07, .12, ["fff0bd", "ffd07a"])
    save(ring, "artifact-ring")
    lens = band(Mesh(), 0, 0, 0, .28, .03, BRASS, sides=16).ball(0, 0, 0, .26, .26, .1, "78e2ee", 12, 6)
    save(lens, "artifact-lens")
    core = crystal(Mesh(), 0, 0, 0, .2, .36, ["ff7851", "ffb947", "db4562", "ff9c59"])
    save(core, "artifact-core")
    save(Mesh().add(ring, lens.moved(scale=(.95, .95, .5)), crystal(Mesh(), 0, 0, 0, .13, .24, ["fff9d1", "ffb947", "ff7851"])).moved(scale=(1.25, 1.25, 1.25)), "artifact-whole")
    save(altar(), "artifact-altar")
    seal = Mesh()
    for axis in ("x", "y", "z"):
        band(seal, 0, 0, 0, .56, .018, "8e79c9", axis, 18)
    save(seal.turned((0, 0, 0), x=25, z=20), "artifact-seal")


if __name__ == "__main__":
    build()
