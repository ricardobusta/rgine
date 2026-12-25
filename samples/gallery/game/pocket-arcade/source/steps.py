"""Build the three towers of Sky Steps, their pads and the scenes."""
import math
import random
import sys

from pixels import ARCADE, base, write_scene
import foxes

sys.path.insert(0, str(ARCADE.parent / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

# Pads circle the tower at this distance. Lengths along the circle are in the same units.
RADIUS, CORE = 5, 3.2
JUMP, FALL, SPEED = .245, .0125, .085
STONE, MOVE, CRUMBLE, SPRING, FLAG, GOAL, BLINK = range(7)
# How often each kind comes up, from the first pad to the last.
TOWERS = [
    {"name": "Garden Spire", "seed": 11, "pads": 34, "kinds": {STONE: 10, CRUMBLE: 2, SPRING: 1, MOVE: 1}, "birds": 2, "rise": (.7, 1.5),
     "sky": [[.12, .4, .82], [.72, .88, .95]], "tower": ("e8dcc8", "d8c8b0", "c8b49c"), "roof": "e8604a", "top": ("6cc05a", "82d068"), "rock": ("a87a5a", "8a6048"), "sun": (.62, .58, .48), "shade": (.5, .54, .66)},
    {"name": "Copper Clock", "seed": 23, "pads": 40, "kinds": {STONE: 6, MOVE: 5, CRUMBLE: 3, SPRING: 1}, "birds": 4, "rise": (.8, 1.7),
     "sky": [[.3, .16, .42], [1, .56, .34]], "tower": ("c87a5a", "b0644c", "9a5446"), "roof": "3a8a8a", "top": ("e8b04a", "f4c868"), "rock": ("7a4a52", "643a48"), "sun": (.7, .5, .36), "shade": (.52, .42, .56)},
    {"name": "Star Needle", "seed": 41, "pads": 46, "kinds": {STONE: 4, MOVE: 4, CRUMBLE: 3, BLINK: 4, SPRING: 1}, "birds": 6, "rise": (.9, 1.8),
     "sky": [[.015, .02, .09], [.16, .12, .36]], "tower": ("5a5a92", "4c4a80", "686aa4"), "roof": "e86aa8", "top": ("7ae0e0", "a0f0ea"), "rock": ("4a4a7a", "3c3a66"), "sun": (.5, .52, .7), "shade": (.42, .4, .6)},
]


def reach(rise):
    """How far a jump goes before it is back down at this height."""
    return SPEED * (JUMP + math.sqrt(JUMP * JUMP - 2 * FALL * rise)) / FALL


def plan(spec):
    """Each pad is [place along the circle, height, half length, kind, swing]."""
    rng = random.Random(spec["seed"])
    pads, count = [[0, 0, 2.2, STONE, 0]], spec["pads"]
    bag = [k for k, n in spec["kinds"].items() for _ in range(n)]
    for i in range(1, count):
        p, y, half, last, swing = pads[-1]
        part = i / count
        kind = STONE if i < 3 else FLAG if i % 11 == 0 else rng.choice(bag)
        if kind == SPRING and last == SPRING or kind in (MOVE, BLINK, CRUMBLE) and last == kind and rng.random() < .5:
            kind = STONE
        if i == count - 1:
            kind = GOAL
        size = 1.7 if kind in (FLAG, GOAL) else 1.3 - .4 * part * rng.random() if kind in (STONE, SPRING) else 1.15
        move = rng.uniform(1, 1.7) if kind == MOVE else 0
        rise = rng.uniform(*spec["rise"])
        gap = reach(rise) * (rng.uniform(.3, .46) + .12 * part)
        if last == SPRING:
            rise, gap = rng.uniform(3.4, 4.2), 1.6
        pads.append([p + half + swing * .5 + gap + size + move * .5, y + rise, size, kind, move])
    return [[round(v, 2) for v in p[:3]] + [p[3], round(p[4], 2)] for p in pads]


def slab(mesh, place, height, half, top, under, lip=None, inner=3.95, outer=6.05):
    """A piece of a ring with a rocky bottom."""
    n = max(2, round(half * 2))
    at = lambda k, r, y: (lambda a: (math.sin(a) * r, y, math.cos(a) * r))((place + half * (2 * k / n - 1)) / RADIUS)
    middle = lambda y: (math.sin(place / RADIUS) * RADIUS, y, math.cos(place / RADIUS) * RADIUS)
    for k in range(n):
        inside = (lambda a, b: tuple((p + q) / 2 for p, q in zip(a, b)))(at(k, RADIUS, height - .4), at(k + 1, RADIUS, height - .4))
        mesh.face([at(k, inner, height), at(k + 1, inner, height), at(k + 1, outer, height), at(k, outer, height)], shade(top, 1 if k % 2 else .94), inside)
        for r in (inner, outer):
            mesh.face([at(k, r, height), at(k + 1, r, height), at(k + 1, r, height - .24), at(k, r, height - .24)], shade(lip or top, .8), inside)
            low = RADIUS + (r - RADIUS) * .55
            mesh.face([at(k, r, height - .24), at(k + 1, r, height - .24), at(k + 1, low, height - .95), at(k, low, height - .95)], under[k % 2], inside)
        mesh.face([at(k, RADIUS - .55, height - .95), at(k + 1, RADIUS - .55, height - .95), at(k + 1, RADIUS + .55, height - .95), at(k, RADIUS + .55, height - .95)], under[1], middle(height))
    for k in (0, n):
        mesh.face([at(k, inner, height), at(k, outer, height), at(k, outer, height - .24), at(k, inner, height - .24)], shade(lip or top, .7), middle(height - .3))
        mesh.face([at(k, inner, height - .24), at(k, outer, height - .24), at(k, RADIUS + .55, height - .95), at(k, RADIUS - .55, height - .95)], under[0], middle(height - .3))


def tower(number, spec):
    rng, mesh, pads = random.Random(number + 70), Mesh(), plan(spec)
    top = pads[-1][1]
    stones, sides = [linear(c) for c in spec["tower"]], 14
    levels = [-14 + k * 1.5 for k in range(int((top + 14) / 1.5) + 2)]
    ring = lambda y, r, turn=0.: [(math.sin((k + turn) * math.tau / sides) * r, y, math.cos((k + turn) * math.tau / sides) * r) for k in range(sides)]
    for j, y in enumerate(levels):
        band = j % 6 == 0
        r = CORE + (.18 if band else 0)
        low, high = ring(y, r), ring(y + 1.5, r)
        for k in range(sides):
            q = (k + 1) % sides
            mesh.face([low[k], low[q], high[q], high[k]], stones[2] if band else shade(rng.choice(stones), rng.uniform(.94, 1.04)), (0, y, 0))
            if not band and (k * 3 + j) % 11 == 0:
                # A lit window
                mix_ = lambda a, b, t: tuple(u + (v - u) * t for u, v in zip(a, b))
                push = lambda p: (p[0] * 1.012, p[1], p[2] * 1.012)
                a, b, c, d = mix_(low[k], low[q], .3), mix_(low[k], low[q], .7), mix_(high[k], high[q], .7), mix_(high[k], high[q], .3)
                rows = [push(mix_(a, d, .15)), push(mix_(b, c, .15)), push(mix_(b, c, .8)), push(mix_(a, d, .8))]
                mesh.face(rows, linear("ffe08a" if number != 1 else "ffd060"), (0, y + .7, 0))
    last = levels[-1] + 1.5
    mesh.round(0, last, 0, [(0, CORE + .7), (.5, CORE + .9), (.9, CORE + .5)], spec["tower"][2], sides).round(0, last + .9, 0, [(0, CORE + .5), (2.6, 1.5), (5.4, 0)], spec["roof"], sides)
    mesh.box(0, last + 6, 0, .14, 2, .14, "fff0d0").box(.7, last + 7.2, 0, 1.3, .7, .06, "ffd04a")
    grass, rock = [linear(c) for c in spec["top"]], [linear(c) for c in spec["rock"]]
    for i, (p, y, half, kind, _) in enumerate(pads):
        if kind in (STONE, SPRING, FLAG, GOAL):
            slab(mesh, p, y, half, linear("ffe0a0") if kind in (FLAG, GOAL) else grass[i % 2], rock)
            spot = lambda place, r: (math.sin(place / RADIUS) * r, math.cos(place / RADIUS) * r)
            if kind == STONE:
                for _ in range(3):
                    x, z = spot(p + rng.uniform(-half * .8, half * .8), rng.choice((4.15, 5.85)))
                    color = rng.choice(("ffffff", "ffd84a", "ff8ab0")) if number == 0 else rng.choice(("c86a4a", "8a5a4a")) if number == 1 else "e8b0ff"
                    mesh.round(x, y, z, [(0, .04), (.16, .1), (.26, 0)], color, 4)
            if kind == SPRING:
                x, z = spot(p, RADIUS)
                mesh.round(x, y, z, [(0, .5), (.1, .5), (.14, .3), (.3, .3), (.32, .62), (.42, .62)], ["4a3a5a", "4a3a5a", "ffd04a", "e8445a", "e8445a"], 10)
            if kind == GOAL:
                # A door into the tower
                a = p / RADIUS
                for s in (-1, 1):
                    x, z = spot(p + s * .8, 4.1)
                    mesh.box(x, y, z, .3, 2.2, .3, "fff0d8")
                x, z = spot(p, 4.1)
                door = Mesh().box(0, 0, 0, 1.4, 2, .1, "ffd86a").box(0, 2, 0, 2.1, .4, .4, "e8604a").round(0, 2.4, 0, [(0, .5), (.6, 0)], "ffd04a", 4)
                mesh.add(door.turned((0, 0, 0), y=math.degrees(a)).moved(x, y, z))
    for k in range(26):
        # Clouds, and small islands far away
        a, r, y = rng.uniform(0, math.tau), rng.uniform(26, 46), rng.uniform(-16, top + 8)
        x, z = math.sin(a) * r, math.cos(a) * r
        if k % 4:
            tint = ("ffffff", "ffd8b8", "5a5490")[number]
            for q in range(3):
                mesh.ball(x + q * 1.8 - 1.8, y + (.3 if q == 1 else 0), z, 1.9 - abs(q - 1) * .5, .8 - abs(q - 1) * .2, 1.4, tint, 7, 4)
        else:
            mesh.round(x, y, z, [(-3, .3), (-1.2, 1.9), (0, 2.6)], [spec["rock"][0], spec["rock"][1]], 7).round(x, y, z, [(0, 2.6), (.3, 2.3)], spec["top"][0], 7)
            mesh.round(x + .5, y + .3, z, [(0, .8), (2, 0)], spec["roof"] if number else "2f8a58", 6)
    if number == 2:
        for _ in range(150):
            a, b = rng.uniform(0, math.tau), rng.uniform(-.5, 1.1)
            r = 90
            x, y, z = math.sin(a) * math.cos(b) * r, top / 2 + math.sin(b) * r, math.cos(a) * math.cos(b) * r
            mesh.box(x, y, z, .5, .5, .5, (1, 1, .92))
    triangles = mesh.save("pocket-arcade", f"spire-{number}")
    for kind, name, tint in ((MOVE, "move", "ffb04a"), (CRUMBLE, "crumble", "d0a080"), (BLINK, "blink", "d08aff")):
        part = Mesh()
        slab(part, 0, 0, 1.15, linear(tint), [shade(linear(tint), .5), shade(linear(tint), .4)])
        if kind == CRUMBLE:
            for q in (-.6, 0, .5):
                x, z = math.sin(q / RADIUS), math.cos(q / RADIUS)
                part.box(x * 5, .005, z * (5 + q * .4), .1, .02, 1.5, "6a4a44")
        if kind == MOVE:
            for q in (-.7, .7):
                part.box(math.sin(q / RADIUS) * 5, 0, math.cos(q / RADIUS) * 5, .3, .04, .3, "fff0c8")
        part.save("pocket-arcade", "step-" + name)

    # Gems hang over the way, and birds fly beside it.
    middle = [i for i in range(3, len(pads) - 1)]
    gems = [[pads[i][0] + (0 if n % 2 else (pads[i + 1][0] - pads[i][0]) / 2), pads[i][1] + (1 if n % 2 else 2.1)] for n, i in enumerate(rng.sample(middle, 12))]
    slow = [i for i in middle if pads[i][3] in (STONE, CRUMBLE) and i > 5]
    birds = [[pads[i][0], pads[i][1] + .75, 2.4, rng.uniform(.012, .02)] for i in sorted(rng.sample(slow, min(len(slow), spec["birds"])))]
    entities = [{"id": "spire", "position": [0, 0, 0], "components": {"asset": f"spire-{number}"}}]
    entity = lambda id, asset, frames=(): entities.append({"id": id, "movable": True, "position": [0, -99, 0], "components": {"asset": asset, **({"frames": list(frames)} if frames else {})}})
    entity("hero", "kit-stand", ["kit-run-0", "kit-run-1", "kit-run-2", "kit-run-3", "kit-jump", "kit-fall"])
    entity("shade", "shade")
    for i, pad in enumerate(pads):
        if pad[3] in (MOVE, CRUMBLE, BLINK):
            entity(f"pad-{i}", "step-" + {MOVE: "move", CRUMBLE: "crumble", BLINK: "blink"}[pad[3]])
        if pad[3] == FLAG:
            entity(f"flag-{i}", "step-flag-0", ["step-flag-1"])
    for i in range(len(gems)):
        entity(f"gem-{i}", "step-gem")
    for i in range(len(birds)):
        entity(f"bird-{i}", "step-bird-0", ["step-bird-1"])
    for i in range(4):
        entity(f"dust-{i}", "dust-0", ["dust-1", "dust-2"])
    numbers = lambda rows: [[round(float(v), 3) for v in row] for row in rows]
    id = f"leap-{number + 1}" if number else "leap"
    scene = base("leap", "steps", "Sky Steps", "Climb to the door", "Move • Jump, hold for higher", sounds=["hop", "boing", "oops", "coin-sound", "light-sound", "crumble", "wood"],
                 scene={"min_horizontal_fov": 64, "ambient": spec["sky"][1], "sky": spec["sky"], "fog": [30, 110],
                        "lighting": {"ambient": spec["shade"], "sunlight": spec["sun"], "direction": [.5, .8, .6]}},
                 levels=[{"name": t["name"]} for t in TOWERS], scenes=["leap", "leap-2", "leap-3"], index=number,
                 tower={"name": spec["name"], "pads": [[float(p[0]), float(p[1]), float(p[2]), p[3], float(p[4])] for p in pads], "gems": numbers(gems), "birds": numbers(birds)})
    scene["id"] = id
    scene["required"][0] = "ui-" + id
    scene["entities"] = entities
    write_scene(id, scene)
    print(spec["name"], len(pads), "pads", round(top), "high", triangles, "triangles", len(birds), "birds")


def models():
    foxes.save()
    for i, tint in enumerate(("b0a8c0", "ff7a2c")):
        flag = Mesh().box(0, 0, 0, .1, 1.9, .1, "fff0d8").box(.42, 1.2 if i else .5, 0, .8, .55, .06, tint)
        flag.save("pocket-arcade", f"step-flag-{i}")
    gem = Mesh().round(0, -.3, 0, [(0, 0), (.32, .26), (.6, 0)], ["2ab8a0", "6affe0"], 5)
    gem.save("pocket-arcade", "step-gem")
    for i, lift in enumerate((.32, -.24)):
        bird = Mesh().ball(0, 0, 0, .3, .28, .36, "6a4ac0", 8, 5).ball(0, .06, -.3, .17, .16, .16, "8a6ae0", 6, 4).round(0, .02, -.44, [(0, .07), (.18, 0)], "ffc04a", 4)
        for s in (-1, 1):
            bird.face([(s * .2, .05, -.2), (s * .2, .05, .22), (s * .95, .05 + lift, .1)], linear("b09aff"), (0, -1, 0))
            bird.box(s * .1, .12, -.43, .06, .08, .03, "ffffff")
        bird.save("pocket-arcade", f"step-bird-{i}")


if __name__ == "__main__":
    models()
    for i, spec in enumerate(TOWERS):
        tower(i, spec)
