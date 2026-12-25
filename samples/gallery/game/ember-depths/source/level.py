"""Build the level mesh with its baked light, and the scene, from one text map."""
import json
import math
from pathlib import Path
import random
import sys

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE.parent / "shared/source"))
from shapes import Mesh, linear  # noqa: E402

# A cell is three metres wide. Walls are #. X, Y and Z are the blue, gold and
# red doors, and x, y and z their keys. E is the lift and @ the start.
# Enemies: g gunner, h hound, b brute. Weapons: S scatter gun, P plasma gun.
# Supplies: H health, A armour, 1 bolts, 2 shells, 3 cells.
MAP = """
############################
#z.....b.####EE####.2...P..#
#..##....###....###..##..3.#
#..##..g.###.bb.###..##....#
#....A...####..####....g...#
#.2.....g...#..####....h..H#
#..h....h...#..####.3......#
##########YY#ZZ#######..####
#..1....##........##.......#
#..g....##.g....g.##..g....#
#..##...##..#..#..##...##..#
#..##.......#..#..X....##..#
#....h............X..h.....#
#...S...##........##.......#
#.......##.h....h.##..##.g.#
#..##...##..1.....##..##...#
#..##.g.#####..#####.......#
#...h...#####..#####.h...h.#
#.......####....####..b..y.#
#x..H...####....####.A..2..#
#..2..h.####.@..####...H...#
############################
""".split()
SIZE, HEIGHT = 3, 4
WIDE, DEEP = len(MAP[0]), len(MAP)
rng = random.Random(12)


def wall(c, r):
    return not (0 <= c < WIDE and 0 <= r < DEEP) or MAP[r][c] == "#"


def zone(c, r):
    """Each wing has its own stone and lamp colours."""
    if c in (13, 14) and r < 8 or 11 < c < 16 and r < 4:
        return ("6b4446", "5a3a3e", (1, .3, .16))
    if r < 7 and c < 12:
        return ("6a5a48", "544a40", (1, .72, .26))
    if c > 17:
        return ("47586e", "3c4a5c", (.36, .66, 1))
    if c < 9:
        return ("56614c", "46503f", (.62, 1, .42))
    return ("625a58", "4c4644", (1, .6, .3))


LAMPS = [(c, r) for r in range(DEEP) for c in range(WIDE)
         if not wall(c, r) and (c % 4 == 2 and r % 4 == 1 or (c, r) in ((13, 17), (14, 9), (13, 5), (13, 2), (13, 13), (22, 7), (10, 6)))]


def clear(ax, az, bx, bz):
    """Whether light passes between two points of the map."""
    steps = int(math.dist((ax, az), (bx, bz)) / .4) + 1
    return not any(wall(int((ax + (bx - ax) * i / steps) // SIZE), int((az + (bz - az) * i / steps) // SIZE)) for i in range(1, steps))


memory = {}


def light(point, normal, c, r):
    """The light of all lamps near a point. (c, r) is the open cell in front of it."""
    key = (*[round(v, 2) for v in point], normal, c, r)
    if key in memory:
        return memory[key]
    x, y, z = point
    # Step off the surface, so that a wall does not hide the lamp from itself.
    inside = lambda v, k: min(max(v, k * SIZE + .06), k * SIZE + SIZE - .06)
    ex, ez = inside(x, c), inside(z, r)
    total = [.055, .05, .065]
    for lc, lr in LAMPS:
        lx, ly, lz = (lc + .5) * SIZE, HEIGHT - .35, (lr + .5) * SIZE
        away = math.dist(point, (lx, ly, lz))
        if away > 11:
            continue
        facing = sum(n * (q - p) for n, p, q in zip(normal, point, (lx, ly, lz))) / max(away, .01)
        if normal[1] < 0:
            facing = .35
        if facing <= 0 or not clear(ex, ez, lx, lz):
            continue
        power = 1.9 * (1 - away / 11) ** 2 * (.25 + .75 * facing)
        for i, tint in enumerate(zone(lc, lr)[2]):
            total[i] += power * tint
    memory[key] = total
    return total


def build():
    mesh = Mesh()

    def tile(points, normal, color, c, r):
        lit = [tuple(min(1, a * b * 2.2) for a, b in zip(color, light(p, normal, c, r))) for p in points]
        for i in (1, 2):
            mesh.vertices += [(points[0], lit[0]), (points[i], lit[i]), (points[i + 1], lit[i + 1])]

    def tint(code, spread=.13):
        k = rng.uniform(1 - spread, 1 + spread)
        return tuple(v * k for v in linear(code))
    parts = 4
    step = SIZE / parts
    for r in range(DEEP):
        for c in range(WIDE):
            if wall(c, r):
                continue
            stone, floor, glow = zone(c, r)
            x0, z0 = c * SIZE, r * SIZE
            for i in range(parts):
                for j in range(parts):
                    x, z = x0 + i * step, z0 + j * step
                    lift = MAP[r][c] == "E"
                    tone = "a8743a" if lift and (i + j) % 2 else floor
                    tile([(x, 0, z), (x, 0, z + step), (x + step, 0, z + step), (x + step, 0, z)], (0, 1, 0), tint(tone), c, r)
            half = SIZE / 2
            for i in range(2):
                for j in range(2):
                    x, z = x0 + i * half, z0 + j * half
                    tile([(x, HEIGHT, z), (x + half, HEIGHT, z), (x + half, HEIGHT, z + half), (x, HEIGHT, z + half)], (0, -1, 0), tint(floor, .06), c, r)
            for dc, dr in ((0, -1), (0, 1), (-1, 0), (1, 0)):
                if not wall(c + dc, r + dr):
                    continue
                normal = (-dc, 0, -dr)
                # Walk along the wall so that its front faces the room.
                sx, sz = {(0, -1): (x0, z0), (0, 1): (x0 + SIZE, z0 + SIZE), (-1, 0): (x0, z0 + SIZE), (1, 0): (x0 + SIZE, z0)}[dc, dr]
                ux, uz = -dr, dc
                rows = [0, .3, 1.1, 1.9, 2.7, 3.4, HEIGHT]
                for k, (low, high) in enumerate(zip(rows, rows[1:])):
                    band = k in (0, 5)
                    shift = .5 if k % 2 else 0
                    cuts = [0, 1, 2, 3, 4] if band or not shift else [0, .5, 1.5, 2.5, 3.5, 4]
                    for a, b in zip(cuts, cuts[1:]):
                        p, q = (sx + ux * a * step, sz + uz * a * step), (sx + ux * b * step, sz + uz * b * step)
                        tile([(p[0], low, p[1]), (q[0], low, q[1]), (q[0], high, q[1]), (p[0], high, p[1])], normal,
                             tint("3a3436" if band else stone, .05 if band else .2), c, r)
    for c, r in LAMPS:
        glow = tuple(min(1, .45 + v * .75) for v in zone(c, r)[2])
        x, z = (c + .5) * SIZE, (r + .5) * SIZE
        mesh.box(x, HEIGHT - .14, z, 1.1, .14, 1.1, "241f22").box(x, HEIGHT - .2, z, .8, .07, .8, glow, glow)
    mesh.save("ember-depths", "depths-level")

    entities = [{"id": "level", "position": [0, 0, 0], "components": {"asset": "depths-level"}}]
    entity = lambda id, at, asset, movable=False, **more: entities.append(
        {"id": id, "position": at, **({"movable": True} if movable else {}), "components": {"asset": asset, **more}})
    solid = lambda id, at, bounds: entities.append({"id": id, "position": at, "components": {"bounds": bounds, "solid": True}})
    # Join walls into long boxes. Only cells beside a room need one.
    edge = lambda c, r: wall(c, r) and any(not wall(c + a, r + b) for a in (-1, 0, 1) for b in (-1, 0, 1))
    done, count = set(), 0
    for r in range(DEEP):
        for c in range(WIDE):
            if (c, r) in done or not edge(c, r):
                continue
            w = h = 1
            while edge(c + w, r) and c + w < WIDE and (c + w, r) not in done:
                w += 1
            if w == 1:
                while r + h < DEEP and edge(c, r + h) and (c, r + h) not in done:
                    h += 1
            done |= {(c + i, r + j) for i in range(w) for j in range(h)}
            solid(f"wall-{count}", [(c + w / 2) * SIZE, 2, (r + h / 2) * SIZE], [w * SIZE, HEIGHT, h * SIZE])
            count += 1
    names = {"g": "gunner", "h": "hound", "b": "brute"}
    items = {"S": "scatter", "P": "plasma", "H": "health", "A": "armor", "1": "bolts", "2": "shells", "3": "cells", "x": "key-blue", "y": "key-gold", "z": "key-red"}
    doors = {"X": "blue", "Y": "gold", "Z": "red"}
    foes, supplies, gates, start = [], [], {}, None
    for r in range(DEEP):
        for c in range(WIDE):
            mark = MAP[r][c]
            at = [(c + .5) * SIZE, 0, (r + .5) * SIZE]
            if mark in names:
                kind = names[mark]
                frames = [f"{kind}-walk-{i}" for i in range(1, 8)] + [f"{kind}-attack-0", f"{kind}-attack-1", f"{kind}-hurt-0"] + [f"{kind}-die-{i}" for i in range(4)]
                entity(f"foe-{len(foes)}", at, f"{kind}-walk-0", True, frames=frames)
                foes.append({"kind": kind, "at": [at[0], at[2]]})
            elif mark in items:
                entity(f"item-{len(supplies)}", at, "item-" + items[mark], True)
                supplies.append({"kind": items[mark], "at": [at[0], at[2]]})
            elif mark in doors:
                gates.setdefault(doors[mark], []).append((c, r))
            elif mark == "@":
                start = [at[0], .9, at[2]]
    data_doors = []
    for color, cells in gates.items():
        x = sum(c + .5 for c, _ in cells) / 2 * SIZE
        z = sum(r + .5 for _, r in cells) / 2 * SIZE
        turned = cells[0][0] == cells[1][0]
        entity(f"door-{color}", [x, 0, z], f"depths-door-{color}", True)
        solid(f"lock-{color}", [x, 2, z], [SIZE, HEIGHT, 2 * SIZE] if turned else [2 * SIZE, HEIGHT, SIZE])
        data_doors.append({"color": color, "at": [x, z], "yaw": 90. if turned else 0., "cells": [list(cell) for cell in cells]})
    entity("lift-gate", [42, -5, 6.2], "depths-lift-gate", True)
    solid("lift-lock", [42, 2, 6.2], [6, 4, .3])
    for name in ("bolt", "scatter", "plasma"):
        entity("gun-" + name, [0, -9, 0], "gun-" + name, True)
    entity("flash", [0, -9, 0], "gun-flash", True)
    for i in range(20):
        entity(f"shot-{i}", [0, -9, 0], "shot-fire", True)
    for i in range(6):
        entity(f"plasma-{i}", [0, -9, 0], "shot-plasma", True)
    for i in range(5):
        entity(f"boom-{i}", [0, -9, 0], "boom-0", True, frames=["boom-1", "boom-2", "boom-3"])
    decimals = lambda v: [decimals(x) for x in v] if isinstance(v, (list, tuple)) else float(v)
    for group in (foes, supplies, data_doors):
        for thing in group:
            thing["at"] = decimals(thing["at"])
    scene = {
        "version": 1, "id": "depths", "script": "game/ember-depths/scripts/depths.rhai",
        "music": {"asset": "music-depths", "gain": 0.18},
        "required": ["ui-depths", "bolt-a", "bolt-b", "bolt-hit", "blast", "zap", "boom", "splat", "oops", "coin-sound", "key-ring", "door", "lift", "awaken"],
        "spawn": start, "fixed_camera": False, "move_speed": 7.5, "min_horizontal_fov": 92,
        "ambient": [.05, .03, .04], "sky": [[.02, .012, .02], [.05, .025, .03]], "fog": [14, 60],
        "data": {
            # Bit c of row r is set for a wall. Doors start as walls.
            "rows": [sum(1 << c for c in range(WIDE) if MAP[r][c] in "#XYZ") for r in range(DEEP)],
            "wide": WIDE, "foes": foes, "items": supplies, "doors": data_doors,
        },
        "entities": entities,
    }
    (HERE / "scenes/depths.json").write_text(json.dumps(scene, indent=1) + "\n")
    print(len(mesh.vertices) // 3, "triangles", len(entities), "entities", len(foes), "enemies")


if __name__ == "__main__":
    build()
