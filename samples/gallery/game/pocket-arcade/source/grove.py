"""Build the three chapters of Grove Quest from text maps: the land, its foes and the scenes."""
import math
import random
import sys

from pixels import ARCADE, base, write_scene

sys.path.insert(0, str(ARCADE.parent / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

# A cell is two metres wide. # is a tree, W a wall, ~ water, = a bridge and , a path.
# Foes: s slime, r red slime, t spore thrower, K the Slime King. Guardians b, B and D keep
# the keys 1, 2 and 3. @ start, S shrine, E the arch, c chest, o gem, h heart, X and Y gates.
SIZE = 2
CHAPTERS = [
    {"name": "Mushroom Grove", "seed": 3, "gates": {"X": [1]}, "sky": [[.3, .56, .72], [.62, .8, .66]],
     "grass": ("5aa84a", "66b452", "509a46"), "path": ("d8b070", "caa064"), "wall": ("9a94a4", "8a8496"), "trees": ("2a7a52", "348a58", "4a9a50"), "sun": (.62, .56, .42), "shade": (.5, .56, .62), "map": """
############################
######....#####.....########
####..s....###..s.t..####..#
###....o....#........###.c.#
###..s....s..s..o.s..s##.s.#
####....#####........###..##
#####..#######..s...####.###
#####..########....####..###
###......#####..#######.####
##..@..s..####.s#######.####
##....S...,,,,,,,,,X,,,.####
###.........##,.....##,,.###
####..h...###.,o.s..s##,E.##
######..#####...s..b.##...##
#############....t..####..##
############################"""},
    {"name": "Sunken Ruins", "seed": 5, "gates": {"X": [1], "Y": [2]}, "sky": [[.24, .42, .6], [.7, .74, .7]],
     "grass": ("7a9a5a", "86a662", "6c8c52"), "path": ("c8b898", "b8a888"), "wall": ("b0a890", "9c947e"), "trees": ("4a7a4a", "6a8a4a", "3a6a4a"), "sun": (.62, .56, .46), "shade": (.5, .54, .62), "map": """
##############################
####WWWWWWWWWWWW###~~~~~######
####W....W.....W##~~...~~~####
####W.s..W..t..W##~..c..~~~###
####W..s...r...W##~~.o..==s###
####W..B.W..r..W###~~~~~~..s##
####W....W..o..W####~~~~~...##
####WWWWWWWXXWWW#..s.~~~=..###
#####......,,.####....~~=~####
###....o..s,,..,r,....~~=~~###
##..@......,,,,,,,..o..~=~~~##
##...S....,,,,,,...t...,,,..##
###...s..,,###.....r.s..,..b##
####..s..,,##########,,,,..s##
#####....,,Y,...h.####......##
#######..#####..,....####h.###
########o#####..E...##########
##############################"""},
    {"name": "Slime Keep", "seed": 7, "gates": {"X": [1], "Y": [2, 3]}, "sky": [[.12, .1, .26], [.42, .3, .46]],
     "grass": ("4a6a62", "54766a", "425e58"), "path": ("a89ab0", "988aa4"), "wall": ("7a7090", "6a6082"), "trees": ("2a4a5a", "345a62", "3a4a6a"), "sun": (.56, .5, .52), "shade": (.5, .48, .62), "map": """
##############################
#WWWWWWWWWWWWWWWWWWWWWWWWWWWW#
#W....r.W..........W.s......W#
#W..t...W....E.....W...t....W#
#W......W..........W........W#
#W.s..B.W....K.....W..r..s..W#
#W......W..........W........W#
#W..r...W..........W...D....W#
#W......W....,.....W........W#
#WWW..WWWWWWYYWWWWWWWW..WWWWW#
#W.....s....,,......r.......W#
#W..o.......,,........o.....W#
#W..s.WW....,,....WW....t...W#
#W.h..WW.s..,,..s.WW..c..h..W#
#W..........,S..............W#
#WWWWWWWWWWWXXWWWWWWWWWWWWWWW#
####....s...,,.r..s..#########
###..o..b...,,..t.....o.######
####........@,..........######
#########..........###########
##############################"""},
]
FOES = {"s": "slime", "r": "red", "t": "thrower", "b": "guard", "B": "guard", "D": "guard", "K": "king"}


def check(rows, gates, name):
    """Every guardian must be in reach before the gates that its key opens."""
    at = {(c, r): v for r, row in enumerate(rows) for c, v in enumerate(row)}
    keys, seen = set(), set()
    while True:
        front = [next(p for p, v in at.items() if v == "@")]
        seen = set(front)
        while front:
            c, r = front.pop()
            for p in ((c + 1, r), (c - 1, r), (c, r + 1), (c, r - 1)):
                v = at.get(p, "#")
                if p not in seen and v not in "#W~" and (v not in gates or set(gates[v]) <= keys):
                    seen.add(p)
                    front.append(p)
        more = keys | {n for mark, n in (("b", 1), ("B", 2), ("D", 3)) if any(at[p] == mark for p in seen)}
        if not keys and more:
            assert not any(at[p] == "E" for p in seen), name
        if more == keys:
            break
        keys = more
    assert all(p in seen for p, v in at.items() if v not in "#W~"), (name, "out of reach", [p for p, v in at.items() if v not in "#W~" and p not in seen])


def chapter(number, spec):
    rows = spec["map"].split()
    wide, deep, rng = len(rows[0]), len(rows), random.Random(spec["seed"])
    assert all(len(r) == wide for r in rows), [len(r) for r in rows]
    check(rows, spec["gates"], spec["name"])
    at = lambda c, r: rows[r][c] if 0 <= c < wide and 0 <= r < deep else "#"
    mesh, middle = Mesh(), lambda c, r: ((c + .5) * SIZE, (r + .5) * SIZE)
    grass, path, wall = ([linear(v) for v in spec[k]] for k in ("grass", "path", "wall"))
    water = [linear("3a8ac0"), linear("4498cc")]
    margin = 7
    for r in range(-margin, deep + margin):
        for c in range(-margin, wide + margin):
            mark, x, z = at(c, r), c * SIZE, r * SIZE
            near = any(at(c + a, r + b) != "#" for a in (-1, 0, 1) for b in (-1, 0, 1))
            flat = lambda a, b, w, h, y, color: mesh.face([(a, y, b), (a + w, y, b), (a + w, y, b + h), (a, y, b + h)], color, (a, y - 9, b))
            if mark in "~=":
                flat(x, z, SIZE, SIZE, -.55, water[(c + r) % 2])
                if rng.random() < .3:
                    flat(x + rng.random(), z + 1, .7, .12, -.53, linear("9ad8f0"))
                for a, b, p, q in ((0, -1, (x, z), (x + 2, z)), (0, 1, (x, z + 2), (x + 2, z + 2)), (-1, 0, (x, z), (x, z + 2)), (1, 0, (x + 2, z), (x + 2, z + 2))):
                    if at(c + a, r + b) not in "~=":
                        mesh.face([(p[0], 0, p[1]), (q[0], 0, q[1]), (q[0], -.7, q[1]), (p[0], -.7, p[1])], linear("9a7a52"), (x + 1 + a * 5, -.3, z + 1 + b * 5))
                if mark == "=":
                    along = at(c, r - 1) in "=,." and at(c, r + 1) in "=,."
                    for k in range(4):
                        size = (1.8, .44) if along else (.44, 1.8)
                        px, pz = (x + 1, z + .25 + k * .5) if along else (x + .25 + k * .5, z + 1)
                        mesh.box(px, -.14, pz, size[0], .15, size[1], ("b07a48", "a06c40")[k % 2])
            elif mark == "#" and not near:
                flat(x, z, SIZE, SIZE, 0, grass[2])
            else:
                paved = mark in ",XYE@" or number == 2 and mark not in "#W" and r < 15
                for i in range(2):
                    for j in range(2):
                        color = rng.choice(path) if paved else rng.choice(grass)
                        flat(x + i, z + j, 1, 1, 0, shade(color, rng.uniform(.95, 1.04)))
            if mark == "W":
                h = 2.1 + (.35 if (c * 7 + r * 3) % 5 == 0 else 0)
                mesh.box(x + 1, 0, z + 1, SIZE, h, SIZE, shade(rng.choice(wall), rng.uniform(.95, 1.05)), shade(wall[0], 1.22))
                for a, b in ((0, 1), (1, 0), (-1, 0)):
                    if at(c + a, r + b) not in "W#":
                        mesh.box(x + 1 + a * .98, .8, z + 1 + b * .98, 2 if b else .1, .12, 2 if a else .1, shade(wall[1], .7))
                if rng.random() < .2:
                    mesh.box(x + 1, h, z + 1, 1.2, .5, 1.2, wall[1])
            elif mark == "#":
                px, pz = x + 1 + rng.uniform(-.3, .3), z + 1 + rng.uniform(-.3, .3)
                h, tint = rng.uniform(.85, 1.25), linear(rng.choice(spec["trees"]))
                # Trees below a clearing stay low, so that they never hide the fox.
                low = any(at(c, r - k) not in "#W" for k in (1, 2))
                if not near and not low:
                    ring = [(px + 1.5 * math.cos(k * 1.571 + h), 0, pz + 1.5 * math.sin(k * 1.571 + h)) for k in range(4)]
                    for k in range(4):
                        mesh.face([ring[k], ring[k - 1], (px, 3.4 * h, pz)], shade(tint, .8 + .1 * (k % 2)), (px, 0, pz))
                elif low:
                    mesh.ball(px, .35, pz, 1.05, .55 * h, 1.05, shade(tint, 1.05), 7, 4)
                elif rng.random() < .55:
                    mesh.box(px, 0, pz, .34, .8, .34, "7a4a38")
                    for k in range(2):
                        mesh.round(px, .6 + k * 1.1 * h, pz, [(0, (1.2 - .36 * k) * h), (1.8 * h, 0)], shade(tint, .9 + .16 * k), 5)
                else:
                    mesh.box(px, 0, pz, .4, 1.3, .4, "8a5a40")
                    mesh.ball(px, 2 * h, pz, 1.15 * h, 1.05 * h, 1.15 * h, shade(tint, 1.12), 6, 4)
            elif mark in ".," and rng.random() < .34 and at(c, r) == ".":
                px, pz = x + rng.uniform(.3, 1.7), z + rng.uniform(.3, 1.7)
                pick = rng.random()
                if pick < .3 and number < 2:
                    cap = rng.choice(("e8484a", "f0a03a", "c86ad8"))
                    mesh.round(px, 0, pz, [(0, .08), (.24, .07), (.24, .24), (.34, .2), (.44, 0)], ["fff0d8", cap, cap, cap], 6)
                elif pick < .7:
                    for k in range(3):
                        mesh.round(px + rng.uniform(-.25, .25), 0, pz + rng.uniform(-.25, .25), [(0, .06), (.32, 0)], shade(grass[1], 1.2), 3)
                elif pick < .85:
                    mesh.round(px, 0, pz, [(0, .22), (.16, .2), (.26, .08)], "a8a4b0", 5)
                else:
                    for k in range(3):
                        mesh.box(px + rng.uniform(-.3, .3), 0, pz + rng.uniform(-.3, .3), .1, .16, .1, rng.choice(("ffffff", "ffe05a", "ff9ac0")))
    find = lambda mark: [(c, r) for r in range(deep) for c in range(wide) if rows[r][c] == mark]
    spots = lambda marks: [[float(v) for v in middle(*p)] for mark in marks for p in find(mark)]
    ex, ez = middle(*find("E")[0])
    for s in (-1, 1):
        mesh.box(ex + s * 1.15, 0, ez, .5, 2.6, .5, "f4e4c0").box(ex + s * 1.15, 0, ez, .7, .35, .7, "c8b48c").box(ex + s * 1.15, 1.2, ez, .56, .2, .56, "ffc23a")
    mesh.box(ex, 2.6, ez, 3.2, .5, .7, "ffc23a").box(ex, 3.1, ez, 1, .4, .5, "f4e4c0")
    triangles = mesh.save("pocket-arcade", f"grove-{number}")

    foes = [{"kind": FOES[mark], "at": [float(v) for v in middle(*p)], "key": {"b": 1, "B": 2, "D": 3}.get(mark, 0)} for mark in FOES for p in find(mark)]
    gates = []
    for mark, needs in spec["gates"].items():
        cells = find(mark)
        x, z = (sum(v) / len(cells) for v in zip(*(middle(*p) for p in cells)))
        turned = at(cells[0][0], cells[0][1] - 1) in "W#" and at(cells[0][0], cells[-1][1] + 1) in "W#"
        gates.append({"cells": [list(p) for p in cells], "needs": needs, "at": [float(x), float(z)], "yaw": 90. if turned else 0.})
    entities = [{"id": "land", "position": [0, 0, 0], "components": {"asset": f"grove-{number}"}}]
    entity = lambda id, asset, frames=(): entities.append({"id": id, "movable": True, "position": [0, -99, 0], "components": {"asset": asset, **({"frames": list(frames)} if frames else {})}})
    entity("hero", "kit-blade", ["kit-blade-0", "kit-blade-1", "kit-slash-0", "kit-slash-1"])
    entity("arc", "grove-arc-0", ["grove-arc-1", "grove-arc-2"])
    for i in range(5):
        entity(f"shade-{i}", "shade")
    for i, foe in enumerate(foes):
        kind = foe["kind"]
        entity(f"foe-{i}", f"grove-{kind}-0", [f"grove-{kind}-1"])
    for i in range(2 if number == 2 else 0):
        entity(f"foe-{len(foes) + i}", "grove-red-0", ["grove-red-1"])
        entity(f"foe-{len(foes) + 2 + i}", "grove-slime-0", ["grove-slime-1"])
    for i, gate in enumerate(gates):
        for k in range(len(gate["cells"])):
            entity(f"gate-{i}-{k}", "grove-gate")
    for name, marks, asset, frames in (("chest", "c", "grove-chest-0", ["grove-chest-1"]), ("shrine", "S", "grove-shrine-0", ["grove-shrine-1"]), ("gem", "o", "step-gem", ()), ("heart", "h", "temple-heart", ())):
        for i in range(len(spots(marks))):
            entity(f"{name}-{i}", asset, frames)
    entity("key", "key")
    for i in range(10):
        entity(f"seed-{i}", "temple-orb")
    for i in range(6):
        entity(f"dust-{i}", "dust-0", ["dust-1", "dust-2"])
    for i in range(8):
        entity(f"drop-{i}", "grove-star" if i < 6 else "temple-heart")
    entity("glow", "grove-glow")
    id = f"grove-{number + 1}" if number else "grove"
    land = {"name": spec["name"], "wide": wide, "deep": deep, "rows": [sum(1 << c for c in range(wide) if rows[r][c] in "#W~XY") for r in range(deep)],
            "high": [sum(1 << c for c in range(wide) if rows[r][c] in "#WXY") for r in range(deep)], "start": spots("@")[0], "exit": [float(ex), float(ez)],
            "foes": foes, "gates": gates, "chests": spots("c"), "shrines": spots("S"), "gems": spots("o"), "hearts": spots("h")}
    scene = base("grove", "grove", "Grove Quest", "Find the key", "Move • Strike", sounds=["splat", "oops", "coin-sound", "light-sound", "door", "shot", "boom", "awaken", "spin", "swing", "key-ring"],
                 scene={"min_horizontal_fov": 58, "ambient": spec["sky"][1], "sky": spec["sky"], "fog": [22, 60],
                        "lighting": {"ambient": spec["shade"], "sunlight": spec["sun"], "direction": [-.45, .8, .5]}},
                 levels=[{"name": c["name"]} for c in CHAPTERS], scenes=["grove", "grove-2", "grove-3"], index=number, land=land)
    scene["id"] = id
    scene["required"][0] = "ui-" + id
    scene["entities"] = entities
    write_scene(id, scene)
    print(spec["name"], triangles, "triangles", len(foes), "foes", len(entities), "entities")


def slime(body, light, size, flat, crown=False, horns=False):
    w, h = size * (1 + .16 * flat), size * (.78 - .24 * flat)
    mesh = Mesh().round(0, 0, 0, [(0, w * .84), (h * .3, w), (h * .8, w * .86), (h * 1.25, w * .5), (h * 1.42, 0)], [body, body, light, light], 9)
    for s in (-1, 1):
        mesh.box(s * w * .34, h * .62, -w * .84, w * .24, h * .4, w * .16, "ffffff").box(s * w * .34, h * .64, -w * .92, w * .12, h * .24, w * .08, "2a1c3c")
        if horns:
            mesh.add(Mesh().round(0, 0, 0, [(0, w * .16), (h * .5, 0)], "fff0c8", 5).turned((0, 0, 0), z=-s * 24).moved(s * w * .48, h * 1.05, 0))
    if crown:
        mesh.round(0, h * 1.28, 0, [(0, w * .4), (h * .16, w * .44)], "ffc23a", 8)
        for k in range(8):
            a = k * math.tau / 8
            mesh.round(math.cos(a) * w * .38, h * 1.42, math.sin(a) * w * .38, [(0, w * .1), (h * .26, 0)], "ffc23a", 4)
    return mesh


def models():
    save = lambda mesh, name: mesh.save("pocket-arcade", "grove-" + name)
    for i in range(2):
        save(slime("4ab86a", "8af08a", .55, i), f"slime-{i}")
        save(slime("d8443a", "ff9a5a", .6, i, horns=True), f"red-{i}")
        save(slime("3a6ad8", "7ab8ff", .95, i, horns=True), f"guard-{i}")
        save(slime("7a3ac8", "c08aff", 1.75, i, crown=True), f"king-{i}")
        cap = ["f4e4d0", "f4e4d0", "c84a9a", "e86ab8", "e86ab8"]
        thrower = Mesh().round(0, 0, 0, [(0, .3), (.55, .24), (.55, .66 + .06 * i), (.8 - .08 * i, .6), (1.12 - .14 * i, .2)], cap[:4], 8)
        for s in (-1, 1):
            thrower.box(s * .12, .28, -.27, .09, .14, .05, "2a1c3c").ball(s * .3, .84 - .1 * i, -.3, .1, .06, .1, "fff0f8", 5, 3)
        save(thrower.box(0, .16, -.28, .14, .06 + .08 * i, .05, "8a2a4a"), f"thrower-{i}")
        chest = Mesh().box(0, 0, 0, 1, .5, .7, "a8683a").box(0, .2, -.36, .2, .24, .06, "ffc23a").box(0, 0, 0, 1.06, .1, .76, "6a4030")
        lid = Mesh().box(0, 0, -.35, 1.04, .28, .74, "c8844a").box(0, .02, -.35, .2, .28, .78, "ffc23a")
        save(chest.add(lid.turned((0, 0, 0), x=70 * i).moved(0, .5, .35)), f"chest-{i}")
        shrine = Mesh().box(0, 0, 0, 1.2, .25, 1.2, "a8a0b4").box(0, .25, 0, .5, .8, .5, "c8c0d0").box(0, 1.05, 0, .9, .14, .9, "e0d8e4")
        shrine.round(0, 1.24, 0, [(0, .06), (.24, .24), (.5, 0)], "5a5a7a" if not i else "7affd8", 6)
        save(shrine, f"shrine-{i}")
    gate = Mesh().box(0, 1.9, 0, 2, .3, .5, "5a4a3a")
    for k in range(4):
        gate.box(-.75 + k * .5, 0, 0, .22, 1.95, .22, "8a5e3c").box(-.75 + k * .5, .5, 0, .3, .12, .3, "ffc23a").box(-.75 + k * .5, 1.4, 0, .3, .12, .3, "ffc23a")
    save(gate, "gate")
    save(Mesh().round(0, -.15, 0, [(0, 0), (.15, .15), (.3, 0)], ["ffd84a", "fff0a0"], 4), "star")
    glow = Mesh()
    for k in range(10):
        a = k * math.tau / 10
        glow.box(math.cos(a) * .85, 0, math.sin(a) * .85, .1, .5 + .5 * (k % 2), .1, "fff0a0")
    save(glow, "glow")
    for i in range(3):
        # A stroke sweeps from right to left in front of the fox.
        arc, start = Mesh(), -70 + i * 38
        for k in range(8):
            a, b = (math.radians(start + (k + d) * 9) for d in (0, 1))
            r, w = 1.55, .1 + .42 * math.sin((k + .5) / 8 * math.pi)
            ring = [(math.sin(t) * q, .62, -math.cos(t) * q) for t, q in ((a, r), (b, r), (b, r - w), (a, r - w))]
            arc.face(ring, linear(("ffffff", "d8f8ff", "a8e8ff")[i]), (0, -9, 0))
        save(arc, f"arc-{i}")


if __name__ == "__main__":
    models()
    for i, spec in enumerate(CHAPTERS):
        chapter(i, spec)
