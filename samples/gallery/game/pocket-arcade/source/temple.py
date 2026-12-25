"""Build the three temples of Prism Rush with their baked light, the prisms and the scenes."""
import math
import random
import sys

from pixels import ARCADE, base, write_scene

sys.path.insert(0, str(ARCADE.parent / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

# A cell is three metres wide. Walls are #, @ is the start and G the Great Prism.
# Prisms: p stands, o circles, v goes up and down. s is a sentry and h a heart.
# Gates A to D open one after another, each when every prism before it is broken.
SIZE, HEIGHT = 3, 4.2
TEMPLES = [
    {"name": "Sun Court", "open": True, "sky": [[.12, .3, .66], [.82, .72, .52]], "fog": [40, 130], "seed": 4,
     "stone": ("c89a62", "b8854e"), "floor": ("d8b888", "c8a474"), "trim": "8a4a38", "lamp": (1, .74, .4), "sun": (.95, .82, .6), "shadow": (.27, .28, .4), "map": """
###############
#......#......#
#.p..s.#..p...#
#......#.s.##.#
#.s##..B...##.#
#..##..B..s...#
#p.....#.....p#
#...h..#.p....#
####AA####CC###
#......#......#
#p....p#..s...#
#......#.o..o.#
#..@...#...s..#
#....p.#..G.h.#
###############"""},
    {"name": "Tide Vault", "open": False, "sky": [[.01, .03, .06], [.02, .07, .1]], "fog": [18, 60], "seed": 8,
     "stone": ("4a7a88", "3a6474"), "floor": ("3c5a6c", "34505f"), "trim": "1e3444", "lamp": (.35, .95, 1), "map": """
#################
#.....#....#....#
#..o..#.o..#.v..#
#.....A..s.B..s.#
#.@...A....B....#
#..v..#.o..#.os.#
#.p..s#.hv.#..v.#
#############CC##
#.......#.......#
#.......#.o...s.#
#...G...D....##.#
#.......D.v..##.#
#..#.#..#..s.o..#
#.....h.#hs...v.#
#################"""},
    {"name": "Star Spire", "open": False, "sky": [[.02, .01, .05], [.07, .03, .11]], "fog": [18, 60], "seed": 12,
     "stone": ("6a4a88", "583c74"), "floor": ("4a3a64", "403258"), "trim": "2a1c44", "lamp": (1, .5, .9), "map": """
###################
#.....#.....#.....#
#.o.s.#.v.v.#.s.o.#
#.....A..#..B.....#
#..v..A..#..B..##.#
#.....#.s.s.#s.##.#
#.p.p.#.oho.#.v.so#
###..#########CC###
#.....#.......#...#
#.....#..#.#..D.s.#
#..@..#...G...D...#
#.....#..#.#..#.oh#
#.....#.......#s..#
#.....#h.....h#.v.#
###################"""},
]


def temple(number, spec):
    rows = spec["map"].split()
    wide, deep, rng = len(rows[0]), len(rows), random.Random(spec["seed"])
    assert all(len(r) == wide for r in rows)
    wall = lambda c, r: not (0 <= c < wide and 0 <= r < deep) or rows[r][c] == "#"
    find = lambda mark: [(c, r) for r in range(deep) for c in range(wide) if rows[r][c] == mark]
    # The rooms in the order in which their gates open.
    room, order, front = {}, 0, find("@")
    gates = [g for g in "ABCD" if find(g)]
    while front:
        for cell in front:
            room[cell] = order
        while front:
            c, r = front.pop()
            for a, b in ((c + 1, r), (c - 1, r), (c, r + 1), (c, r - 1)):
                if not wall(a, b) and (a, b) not in room and rows[b][a] not in gates:
                    room[a, b] = order
                    front.append((a, b))
        if order < len(gates):
            for c, r in find(gates[order]):
                room[c, r] = order
                front += [(a, b) for a, b in ((c + 1, r), (c - 1, r), (c, r + 1), (c, r - 1)) if not wall(a, b) and (a, b) not in room and rows[b][a] not in gates]
        order += 1
    assert order == len(gates) + 1 and all((c, r) in room for r in range(deep) for c in range(wide) if not wall(c, r)), spec["name"]
    lamps = [(c, r) for c, r in room if c % 3 == 1 and r % 3 == 1 and rows[r][c] not in "ABCD"]

    def clear(ax, az, bx, bz):
        steps = int(math.dist((ax, az), (bx, bz)) / .4) + 1
        return not any(wall(int((ax + (bx - ax) * i / steps) // SIZE), int((az + (bz - az) * i / steps) // SIZE)) for i in range(1, steps))
    memory = {}
    sun = (-.5, .72, -.48)

    def light(point, normal, c, r):
        key = (*[round(v, 2) for v in point], normal, c, r)
        if key in memory:
            return memory[key]
        x, y, z = point
        inside = lambda v, k: min(max(v, k * SIZE + .06), k * SIZE + SIZE - .06)
        ex, ez = inside(x, c), inside(z, r)
        total = list(spec.get("shadow", (.07, .07, .1)))
        if spec["open"]:
            facing = sum(a * b for a, b in zip(normal, sun))
            if facing > 0:
                reach = (HEIGHT - y) / sun[1]
                if clear(ex, ez, ex + sun[0] * reach, ez + sun[2] * reach):
                    total = [t + s * facing * .85 for t, s in zip(total, spec["sun"])]
        else:
            for lc, lr in lamps:
                lx, ly, lz = (lc + .5) * SIZE, HEIGHT - .5, (lr + .5) * SIZE
                away = math.dist(point, (lx, ly, lz))
                if away > 11:
                    continue
                facing = .35 if normal[1] < 0 else sum(n * (q - p) for n, p, q in zip(normal, point, (lx, ly, lz))) / max(away, .01)
                if facing > 0 and clear(ex, ez, lx, lz):
                    power = 1.5 * (1 - away / 11) ** 2 * (.25 + .75 * facing)
                    total = [t + power * v for t, v in zip(total, spec["lamp"])]
        memory[key] = total
        return total
    mesh = Mesh()

    def tile(points, normal, color, c, r, glow=None):
        lit = [glow or tuple(min(1, a * b * 1.9) for a, b in zip(color, light(p, normal, c, r))) for p in points]
        for i in (1, 2):
            mesh.vertices += [(points[0], lit[0]), (points[i], lit[i]), (points[i + 1], lit[i + 1])]
    tint = lambda code, spread=.1: shade(linear(code), rng.uniform(1 - spread, 1 + spread))
    tones = ("38e0e8", "ff6ab8", "ffc83a", "9a7aff", "ff5a4a")
    parts = 3
    step = SIZE / parts
    for (c, r), group in room.items():
        x0, z0 = c * SIZE, r * SIZE
        for i in range(parts):
            for j in range(parts):
                x, z = x0 + i * step, z0 + j * step
                gate = rows[r][c] in gates
                tile([(x, 0, z), (x, 0, z + step), (x + step, 0, z + step), (x + step, 0, z)], (0, 1, 0),
                     tint(spec["trim"] if gate or i == j == 1 and (c + r) % 2 else spec["floor"][(c + r) % 2]), c, r)
        if not spec["open"]:
            tile([(x0, HEIGHT, z0), (x0 + SIZE, HEIGHT, z0), (x0 + SIZE, HEIGHT, z0 + SIZE), (x0, HEIGHT, z0 + SIZE)], (0, -1, 0), tint(spec["trim"]), c, r)
        for dc, dr in ((0, -1), (0, 1), (-1, 0), (1, 0)):
            if not wall(c + dc, r + dr):
                continue
            normal = (-dc, 0, -dr)
            sx, sz = {(0, -1): (x0, z0), (0, 1): (x0 + SIZE, z0 + SIZE), (-1, 0): (x0, z0 + SIZE), (1, 0): (x0 + SIZE, z0)}[dc, dr]
            ux, uz = -dr, dc
            levels = [0, .4, 1.4, 1.56, 2.6, 3.7, HEIGHT]
            for k, (low, high) in enumerate(zip(levels, levels[1:])):
                band, line = k in (0, 5), k == 2
                cuts = [0, 3] if line else [0, 1, 2, 3] if band or k % 2 else [0, .5, 1.5, 2.5, 3]
                for a, b in zip(cuts, cuts[1:]):
                    p, q = (sx + ux * a * step, sz + uz * a * step), (sx + ux * b * step, sz + uz * b * step)
                    # A glowing line in the colour of the room.
                    tile([(p[0], low, p[1]), (q[0], low, q[1]), (q[0], high, q[1]), (p[0], high, p[1])], normal,
                         tint(spec["trim"] if band else rng.choice(spec["stone"]), .04 if band else .13), c, r, shade(linear(tones[group % 5]), .8) if line else None)
    for (c, r) in lamps if not spec["open"] else []:
        x, z = (c + .5) * SIZE, (r + .5) * SIZE
        mesh.box(x, HEIGHT - .16, z, 1, .16, 1, spec["trim"]).round(x, HEIGHT - .62, z, [(0, .04), (.24, .26), (.46, .16)], "e8ffff" if number == 1 else "ffd8f4", 6)
    if spec["open"]:
        # Battlements, and pyramids on the horizon.
        for r in range(deep):
            for c in range(wide):
                if wall(c, r) and any(not wall(c + a, r + b) for a in (-1, 0, 1) for b in (-1, 0, 1)):
                    x, z = (c + .5) * SIZE, (r + .5) * SIZE
                    mesh.face([(x - 1.5, HEIGHT, z - 1.5), (x + 1.5, HEIGHT, z - 1.5), (x + 1.5, HEIGHT, z + 1.5), (x - 1.5, HEIGHT, z + 1.5)], linear("d0a468"), (x, 0, z))
                    if (c + r) % 2:
                        mesh.box(x, HEIGHT, z, 1.6, .7, 1.6, "c8945a", "f0cc90")
        for a, far, size in ((.3, 78, 26), (1.2, 92, 34), (2.4, 84, 22), (3.3, 74, 30), (4.4, 90, 26), (5.4, 80, 36)):
            x, z = wide * 1.5 + far * math.cos(a), deep * 1.5 + far * math.sin(a)
            ring = [(x + i * size, -3, z + j * size) for i, j in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
            for k in range(4):
                mesh.face([ring[k], ring[(k + 1) % 4], (x, size * 1.1, z)], linear(("a87a5a", "e8c088", "d8a870", "b88a64")[k]), (x, 0, z))
        x, z, e = wide * 1.5, deep * 1.5, 150
        mesh.face([(x - e, -.3, z - e), (x + e, -.3, z - e), (x + e, -.3, z + e), (x - e, -.3, z + e)], linear("e0bc84"), (x, -9, z))
    triangles = mesh.save("pocket-arcade", f"temple-{number}")

    middle = lambda cell: [(cell[0] + .5) * SIZE, (cell[1] + .5) * SIZE]
    prisms = [[*middle(cell), "pov".index(mark), room[cell]] for mark in "pov" for cell in find(mark)]
    prisms.sort(key=lambda p: p[3])
    sentries, hearts = [middle(cell) + [room[cell]] for cell in find("s")], [middle(cell) for cell in find("h")]
    entities = [{"id": "temple", "position": [0, 0, 0], "components": {"asset": f"temple-{number}"}}]
    entity = lambda id, asset, frames=(): entities.append({"id": id, "movable": True, "position": [0, -9, 0], "components": {"asset": asset, **({"frames": list(frames)} if frames else {})}})
    solid = lambda id, at, bounds: entities.append({"id": id, "position": at, "components": {"bounds": bounds, "solid": True}})
    edge = lambda c, r: 0 <= c < wide and 0 <= r < deep and wall(c, r)
    done, count = set(), 0
    for r in range(deep):
        for c in range(wide):
            if (c, r) in done or not edge(c, r):
                continue
            w = h = 1
            while edge(c + w, r) and (c + w, r) not in done:
                w += 1
            if w == 1:
                while edge(c, r + h) and (c, r + h) not in done:
                    h += 1
            done |= {(c + i, r + j) for i in range(w) for j in range(h)}
            solid(f"wall-{count}", [(c + w / 2) * SIZE, 2, (r + h / 2) * SIZE], [w * SIZE, 5, h * SIZE])
            count += 1
    doors = []
    for i, gate in enumerate(gates):
        cells = find(gate)
        x, z = sum(c + .5 for c, _ in cells) / 2 * SIZE, sum(r + .5 for _, r in cells) / 2 * SIZE
        turned = cells[0][0] == cells[1][0]
        entity(f"gate-{i}", f"temple-gate-{i}")
        solid(f"lock-{i}", [x, 2, z], [SIZE, 5, 2 * SIZE] if turned else [2 * SIZE, 5, SIZE])
        doors.append({"at": [x, z], "yaw": 90. if turned else 0., "cells": [list(cell) for cell in cells]})
    for i, prism in enumerate(prisms):
        entity(f"prism-{i}", f"prism-{prism[3] % 4}")
    for i in range(len(sentries)):
        entity(f"sentry-{i}", "sentry-0", ["sentry-1"])
    for i in range(len(hearts)):
        entity(f"heart-{i}", "temple-heart")
    entity("great", "great-0", ["great-1", "great-2"])
    for i in range(3):
        entity(f"guard-{i}", "prism-3")
    for i in range(20):
        entity(f"orb-{i}", "temple-orb")
    for i in range(6):
        entity(f"burst-{i}", "burst-0", ["burst-1", "burst-2"])
    entity("wand", "wand")
    entity("spark", "wand-spark")
    start = middle(find("@")[0])
    floats = lambda v: [floats(x) for x in v] if isinstance(v, (list, tuple)) else float(v)
    level = {"name": spec["name"], "rows": [sum(1 << c for c in range(wide) if rows[r][c] in "#ABCD") for r in range(deep)],
             "prisms": [[*floats(p[:2]), *p[2:]] for p in prisms], "sentries": [[*floats(p[:2]), p[2]] for p in sentries], "hearts": floats(hearts),
             "gates": [{**d, "at": floats(d["at"])} for d in doors], "great": floats(middle(find("G")[0]))}
    id = f"aim-{number + 1}" if number else "aim"
    scene = base("aim", "prism", "Prism Rush", "Break every prism", "Move • Aim • Fire", sounds=["zap", "shot", "splat", "boom", "oops", "door", "light-sound", "awaken", "shatter"],
                 scene={"spawn": [start[0], .9, start[1]], "move_speed": 6.6, "min_horizontal_fov": 88, "ambient": spec["sky"][1], "sky": spec["sky"], "fog": spec["fog"]},
                 levels=[{"name": t["name"]} for t in TEMPLES], scenes=["aim", "aim-2", "aim-3"], index=number, temple=level)
    scene.update(id=id, fixed_camera=False)
    scene["required"][0] = "ui-" + id
    scene["entities"] = entities
    write_scene(id, scene)
    print(spec["name"], triangles, "triangles", len(prisms), "prisms", len(sentries), "sentries", len(entities), "entities")


def gem(radius, height, color, sides=6, waist=.12):
    """A crystal whose faces catch the light one by one."""
    mesh, color = Mesh(), linear(color)
    ring = [(radius * math.cos(k * math.tau / sides), radius * math.sin(k * math.tau / sides)) for k in range(sides)]
    for k in range(sides):
        a, b = ring[k], ring[(k + 1) % sides]
        light = (1.25, .75, 1, .6, .9, 1.4)[k % 6]
        mesh.face([(a[0], waist, a[1]), (b[0], waist, b[1]), (0, height, 0)], tuple(min(1, v * light + .1) for v in color), (0, 0, 0))
        mesh.face([(a[0], -waist, a[1]), (b[0], -waist, b[1]), (0, -height, 0)], shade(color, light * .55), (0, 0, 0))
        mesh.face([(a[0], -waist, a[1]), (b[0], -waist, b[1]), (b[0], waist, b[1]), (a[0], waist, a[1])], tuple(min(1, v * .6 + .4) for v in color), (0, 0, 0))
    return mesh


def models():
    save = lambda mesh, name: mesh.save("pocket-arcade", name)
    for i, color in enumerate(("38e0e8", "ff6ab8", "ffc83a", "9a7aff")):
        save(gem(.42, .78, color), f"prism-{i}")
        slab = Mesh().box(0, 0, 0, 5.98, 4.2, .5, "4a4058").box(0, .5, 0, 5.4, 3, .6, "5c5070")
        for x in (-1.5, 1.5):
            for s in (-1, 1):
                slab.add(gem(.5, .95, color).moved(x, 2, s * .3, (1, 1, .3)))
            slab.box(x, .7, 0, 2, .12, .66, color).box(x, 3.2, 0, 2, .12, .66, color)
        save(slab, f"temple-gate-{i}")
    for i, color in enumerate(("b05aff", "ff5ab0", "ff4a3a")):
        save(gem(1.05, 1.75, color, 8, .3), f"great-{i}")
        burst = Mesh()
        for k in range(14):
            a, b = k * 2.4, math.acos(1 - 2 * (k + .5) / 14)
            r = .25 + i * .42
            burst.add(gem(.13 - .03 * i, .24 - .05 * i, ("ffffff", "bff8ff", "8ad0ff")[i], 4, .02).moved(r * math.sin(b) * math.cos(a), r * math.cos(b), r * math.sin(b) * math.sin(a)))
        save(burst, f"burst-{i}")
    for i, eye in enumerate(("ffb03a", "ff3a2a")):
        sentry = Mesh().ball(0, 0, 0, .46, .46, .46, "3c4460", 8, 6).box(0, -.1, 0, 1.5, .16, .3, "8a94b8").box(0, .4, 0, .2, .4, .2, "8a94b8")
        sentry.box(-.76, -.32, 0, .12, .62, .5, "c8d0e8").box(.76, -.32, 0, .12, .62, .5, "c8d0e8")
        sentry.ball(0, 0, -.32, .26 + i * .05, .26 + i * .05, .2, eye, 8, 5).ball(0, .02, -.48, .09, .12, .06, "fff4d0", 6, 4)
        save(sentry, f"sentry-{i}")
    save(Mesh().ball(0, 0, 0, .2, .2, .2, "ff6a3a", 6, 4).ball(0, 0, 0, .13, .32, .13, "ffe08a", 5, 4), "temple-orb")
    heart = Mesh().ball(-.15, .12, 0, .2, .2, .13, "ff4a6a", 7, 5).ball(.15, .12, 0, .2, .2, .13, "ff4a6a", 7, 5)
    heart.round(0, -.34, 0, [(0, 0), (.4, .33)], "ff4a6a", 8, .4)
    save(heart, "temple-heart")
    wand = Mesh().box(0, 0, 0, .05, .05, .3, "7a4a3a").box(0, -.09, .1, .045, .1, .06, "5a3428").box(0, -.005, -.13, .075, .065, .06, "ffc84a")
    save(wand.add(gem(.05, .1, "5af0ff", 5, .012).turned((0, 0, 0), x=90).moved(0, .03, -.2)).moved(scale=(.55, .55, .8)), "wand")
    spark = Mesh()
    for k in range(5):
        spark.add(gem(.03, .16, "d0ffff", 4, .01).turned((0, 0, 0), z=k * 36))
    save(spark, "wand-spark")


if __name__ == "__main__":
    for i, spec in enumerate(TEMPLES):
        temple(i, spec)
    models()
