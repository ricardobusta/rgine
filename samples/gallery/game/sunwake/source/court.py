"""Rebuild the court of Sunwake: its mesh and the scene with the light puzzle."""
import json
import math
from pathlib import Path
import random

from placeholders import BRASS, GOLD, INK, ROCK, SAMPLE, Mesh, band, crystal, linear, shade

GAME = Path(__file__).resolve().parents[1]
CLOTH = "ae385c"
STONE = ["5b5275", "655879", "5f5575", "544f71"]

# Everything that light can meet stands on a grid of two metres. The light only
# travels along these lanes, so nothing else may stand on them.
SOURCE = (0, 8)
MIRRORS = [(0, 2, 0), (-8, 2, 2), (8, 2, 3), (8, 8, 1), (4, 8, 2), (-8, -10, 3), (8, -10, 0)]
PARTS = [("ring", -8, -6), ("core", 4, -6), ("lens", 8, -4)]
LANES = [((0, 8), (0, 2)), ((-8, 2), (8, 2)), ((-8, 2), (-8, -10)), ((8, 2), (8, 8)), ((8, 8), (4, 8)),
         ((4, 8), (4, -6)), ((-8, -10), (8, -10)), ((8, -10), (8, -4))]
# The ruin beside the lens and the south wall stop the light.
WALLS = [(8, -2), (-8, 14), (4, 14), (8, 14)]
ALTAR = -15


def column(mesh, x, z):
    side = -1 if x < 0 else 1
    for y, w, h, tint in ((0, 1.1, .4, INK), (.4, .92, .14, BRASS), (.54, .68, 4.3, ROCK), (4.84, .84, .14, BRASS), (4.98, .98, .34, INK)):
        mesh.box(x, y, z, w, h, w, tint)
    inside = x - side * .75
    mesh.box(x - side * .36, .8, z, .03, 3.7, .1, BRASS, GOLD).box(inside, 4.4, z, .9, .07, .07, BRASS)
    mesh.box(inside - side * .05, 2.5, z, .7, 1.9, .04, CLOTH)
    mesh.face([(inside - side * .05 - .35, 2.5, z), (inside - side * .05 + .35, 2.5, z), (inside - side * .05, 2, z)], linear("802d56"))
    band(mesh, inside - side * .05, 3.6, z + .03, .19, .025, GOLD, sides=4)


def tree(mesh, x, z, size):
    mesh.round(x, .5, z, [(0, .17 * size), (1.5 * size, .1 * size)], "5a3b4d", 7)
    for dx, y, dz, r, tint in ((0, 2.5, 0, .95, "e0708a"), (.55, 2.1, .3, .62, "c4587d"), (-.5, 2.2, -.25, .66, "ef8f93"), (.1, 3.1, -.15, .6, "f7ab9c")):
        mesh.ball(x + dx * size, .5 + (y - .5) * size, z + dz * size, r * size, r * .78 * size, r * size, tint, 8, 5)


def garden(mesh, x, z, w, d, rng):
    """A raised bed. Returns its solid box."""
    mesh.box(x, 0, z, w, .42, d, INK).box(x, .42, z, w + .12, .08, d + .12, BRASS, GOLD).box(x, .45, z, w - .3, .1, d - .3, "33465a", "43606a")
    for _ in range(int(w * d * 1.6)):
        a, b = x + rng.uniform(-.42, .42) * w, z + rng.uniform(-.42, .42) * d
        h = rng.uniform(.18, .42)
        mesh.box(a, .55, b, .035, h, .035, "5f8f86")
        crystal(mesh, a, .55 + h, b, .075, .1, rng.choice([["ffc86a", "ffe39b"], ["f08fa8", "ffb7b0"], ["a994e8", "cbbcff"]]))
    return [x, .5, z], [w + .1, 1, d + .1]


def court():
    rng, mesh, solids = random.Random(7), Mesh(), []
    mesh.box(0, -1.3, -3, 23, 1.2, 33, INK)
    for i in range(11):
        for j in range(16):
            tint = shade(linear(rng.choice(STONE)), rng.uniform(.93, 1.05))
            mesh.box(i * 2 - 10, -.1, j * 2 - 18, 1.96, .1, 1.96, INK, tint)
    # Brass lanes in the floor show where the light can go.
    for (ax, az), (bx, bz) in LANES:
        w, d = max(.07, abs(ax - bx)), max(.07, abs(az - bz))
        mesh.box((ax + bx) / 2, .001, (az + bz) / 2, w, .012, d, BRASS, "c18a5c")
    for k in (-1, 1):
        mesh.box(k * 1.5, .001, -2.5, .05, .012, 23, BRASS, GOLD)
        # The rail, open to the sea of clouds, and its columns.
        mesh.box(k * 11, 0, -3, .4, .5, 32, INK).box(k * 11, .5, -3, .5, .07, 32, BRASS, GOLD)
        for z in (11, 5, -1, -7, -13):
            column(mesh, k * 10.4, z)
            solids.append(([k * 10.5, 2, z], [1.1, 4, 1.1]))
        for z in (8, 2, -4, -10, -16):
            mesh.box(k * 11, .57, z, .3, .12, .3, INK)
            if (k, z) not in ((1, 8), (-1, -10)):
                crystal(mesh, k * 11, .95, z, .13, .26, ["ffc55c", "fff3c4", "ff9c59"])
    mesh.box(0, 0, -18.9, 22, .5, .4, INK).box(0, .5, -18.9, 22, .07, .5, BRASS, GOLD)
    # The wall of the hall behind the player.
    for k in (-1, 1):
        mesh.box(k * 6.75, 0, 13.2, 9.1, 6, .6, "3f3668").box(k * 6.75, 6, 13.2, 9.1, .16, .8, BRASS, GOLD)
        mesh.box(k * 2.1, 0, 13, .4, 4.9, .9, INK).box(k * 1.88, 0, 13, .06, 4.8, .96, BRASS, GOLD)
        mesh.box(k * 1, 0, 13.2, 1.96, 4.6, .16, "5a3f6e").box(k * 1, 2.1, 13.1, 1.9, .16, .1, BRASS, GOLD)
        for x in (4, 8):
            mesh.box(k * x, 1.6, 12.86, 1.5, 3.3, .06, CLOTH)
            band(mesh, k * x, 3.7, 12.8, .4, .04, GOLD, sides=8)
    mesh.box(0, 4.6, 13.2, 4.6, 1.4, .6, "3f3668").box(0, 4.6, 13, 4.7, .16, .96, BRASS, GOLD)
    mesh.box(0, 6, 13.2, 4.6, .16, .8, BRASS, GOLD)
    # Gardens fill the squares between the lanes.
    for x, z, w, d in ((-4.4, -4, 4.2, 7), (-4.6, 7, 5, 5.4), (6, -.4, 1.6, 2.4), (6.1, 5, 1.7, 3)):
        solids.append(garden(mesh, x, z, w, d, rng))
    for x, z, size in ((-4.6, -5.6, 1.15), (-4.1, -2.3, .85), (-4.9, 7.2, 1.1)):
        tree(mesh, x, z, size)
    # A broken wall keeps the light of the east mirror away from the lens.
    for x, h in ((6.95, 2.2), (7.65, 2.75), (8.35, 2.5), (9.05, 1.75)):
        mesh.box(x, 0, -2, .72, h, .66, ROCK, "57496c")
    mesh.box(8, 0, -2, 3, .25, .9, INK).box(7.65, 2.75, -2, .84, .1, .78, BRASS, GOLD)
    solids.append(([8, 1.4, -2], [2.9, 2.8, .8]))
    # Shallow steps, the altar and the great ring behind it.
    for r, h in ((3.4, .05), (3, .1), (2.6, .15)):
        mesh.round(0, 0, ALTAR, [(0, r), (h, r)], INK if h == .1 else ROCK, 24)
    for r, tube, tint in ((3.1, .17, "e2a46b"), (2.62, .05, "fff3ac"), (3.5, .04, "fbca8e")):
        band(mesh, 0, 3.2, ALTAR - 2.6, r, tube, tint, sides=48)
    for i in range(24):
        a = i * math.tau / 24
        size = .2 if i % 3 == 0 else .08
        crystal(mesh, 3.5 * math.cos(a), 3.2 + 3.5 * math.sin(a), ALTAR - 2.6, size, size, ["ffecaa", "ffd07a"])
    for k in (-1, 1):
        mesh.box(k * 2.6, 0, ALTAR - 2.6, 1.3, .5, 1.3, INK).box(k * 2.6, .5, ALTAR - 2.6, .9, 1.3, .9, ROCK, BRASS)
        solids.append(([k * 2.6, 1, ALTAR - 2.6], [1.3, 2, 1.3]))
    return mesh, solids


def stand():
    mesh = Mesh().box(0, 0, 0, 1.15, .12, 1.15, INK).box(0, .12, 0, .95, .07, .95, BRASS, GOLD)
    return mesh.box(0, .19, 0, .74, .4, .74, ROCK).box(0, .59, 0, .94, .1, .94, INK, BRASS)


def scene(solids):
    entities = []

    def add(name, position, asset=None, movable=False, **components):
        entity = {"id": name, "position": position}
        if movable:
            entity["movable"] = True
        entity["components"] = {**({"asset": asset} if asset else {}), **components}
        entities.append(entity)

    add("horizon", [0, 0, 0], "horizon")
    add("court", [0, 0, 0], "court-ground")
    add("altar-stone", [0, 0, ALTAR], "artifact-altar")
    add("source", [SOURCE[0], 0, SOURCE[1]], "light-source", True)
    add("source-base", [SOURCE[0], .8, SOURCE[1]], bounds=[.8, 1.6, .8], solid=True)
    for i, (x, z, _) in enumerate(MIRRORS):
        add(f"mirror-{i}", [x, 0, z], "light-mirror", True)
        add(f"mirror-base-{i}", [x, .8, z], bounds=[.8, 1.7, .8], solid=True, properties={"kind": "mirror", "index": i})
    beams = 34
    for i in range(beams):
        add(f"beam-{i}", [0, -5, 0], "light-beam", True)
    for i, (name, x, z) in enumerate(PARTS):
        add(f"shape-{i}", [x, 1.3, z], "artifact-" + name, True)
        add(f"seal-{i}", [x, 1.3, z], "artifact-seal")
        add(f"part-{i}", [x, 1.3, z], bounds=[1.2, 1.3, 1.2], properties={"kind": "part", "index": i})
        add(f"stand-{i}", [x, 0, z], "part-stand", True)
        add(f"part-base-{i}", [x, .5, z], bounds=[1.1, 1, 1.1], solid=True)
    add("whole", [0, 2.1, ALTAR], "artifact-whole", True)
    add("altar", [0, 1.2, ALTAR], bounds=[2.2, 2.2, 1.6], solid=True, properties={"kind": "altar"})
    walls = [([k * 11, 1, -3], [.6, 2, 33]) for k in (-1, 1)]
    walls += [([0, 1, 13.1], [23, 2, .8]), ([0, 1, -18.7], [23, 2, .6])]
    for i, (position, bounds) in enumerate(walls + solids):
        add(f"wall-{i}", position, bounds=bounds, solid=True)
    points = [{"at": [float(x), float(z)], "y": 1.3, "name": name} for name, x, z in PARTS]
    # The ring's stand sinks and clears the lane to the lens.
    points[0]["sinks"] = True
    return {
        "id": "court", "version": 1, "spawn": [0, .9, 11.4], "script": "game/sunwake/scripts/sanctuary.rhai",
        "fixed_camera": False, "min_horizontal_fov": 64, "move_speed": 4.5,
        "music": {"asset": "music-sunwake", "gain": 0.21},
        "required": ["ui-court", "chime", "turn", "light-sound"],
        "data": {
            "source": {"at": [float(v) for v in SOURCE], "way": [0, -1], "yaw": 0.0},
            "mirrors": [{"at": [float(x), float(z)], "turn": turn} for x, z, turn in MIRRORS],
            "walls": [[float(x), float(z)] for x, z in WALLS],
            "beams": beams, "limit": [60.0, 60.0], "targets": points, "altar": [0.0, float(ALTAR)],
        },
        "entities": entities,
    }


if __name__ == "__main__":
    mesh, solids = court()
    mesh.save(SAMPLE, "court")
    stand().save(SAMPLE, "part-stand")
    (GAME / "scenes/court.json").write_text(json.dumps(scene(solids), indent=1) + "\n")
