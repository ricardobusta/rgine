"""Rebuild the simple stand-in meshes of Ember Depths. level.py writes the level."""
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "shared/source"))
from shapes import Mesh, linear, shade  # noqa: E402

SAMPLE = "ember-depths"
METAL, DARK, BONE = "6c7078", "2b2a30", "e8dcc0"
KEYS = {"blue": "4a9dff", "gold": "ffc83d", "red": "ff4b3a"}


def lit(mesh, glow=()):
    """The scene has no sun, so shade each triangle by its direction."""
    for i in range(0, len(mesh.vertices), 3):
        a, b, c = (p for p, _ in mesh.vertices[i:i + 3])
        u, v = [q - p for p, q in zip(a, b)], [q - p for p, q in zip(a, c)]
        n = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
        size = math.hypot(*n) or 1
        k = .62 + .3 * n[1] / size + .16 * abs(n[2]) / size
        for j in range(i, i + 3):
            point, color = mesh.vertices[j]
            if color not in glow:
                mesh.vertices[j] = (point, shade(color, k))
    return mesh


EYE = linear("fff04a")


def limb(x, top, length, width, tint, swing, z=0., foot=True):
    leg = Mesh().box(x, top - length, z, width, length, width, tint)
    if foot:
        leg.box(x, top - length, z - .06, width * 1.15, .1, width * 1.6, DARK)
    return leg.turned((x, top, z), x=swing)


def gunner(swing=0., aim=70, lean=0., flash=False):
    mesh = Mesh()
    for side in (-1, 1):
        mesh.add(limb(side * .16, .75, .75, .2, "5b4a3a", side * swing))
    mesh.box(0, .7, 0, .56, .3, .36, "4b3c33").box(0, .98, 0, .7, .5, .42, "a2452f").box(0, 1.05, -.2, .44, .34, .08, METAL)
    mesh.box(0, 1.5, 0, .36, .34, .36, "8c9a5a").box(0, 1.62, -.02, .42, .24, .42, METAL)
    for side in (-1, 1):
        mesh.box(side * .09, 1.55, -.19, .1, .06, .04, EYE, EYE)
        mesh.box(side * .42, 1.28, 0, .22, .22, .3, METAL)
        mesh.add(Mesh().box(side * .4, .78, 0, .15, .55, .16, "8c9a5a").turned((side * .4, 1.33, 0), x=-aim if side > 0 else -aim * .85, z=0 if side > 0 else 14))
    mesh.box(.3, 1.12, -.62, .14, .16, .8, DARK).box(.3, 1.16, -1.02, .09, .09, .2, METAL)
    if flash:
        mesh.ball(.3, 1.2, -1.2, .16, .16, .2, EYE, 6, 4)
    return mesh.turned((0, .1, 0), x=-lean)


def hound(stride=0., jaw=8, crouch=0.):
    mesh = Mesh()
    a, b = math.sin(stride * math.tau) * 38, math.cos(stride * math.tau) * 38
    for x, z, swing in ((-.2, -.42, a), (.2, -.42, b), (-.2, .4, -b), (.2, .4, -a)):
        mesh.add(limb(x, .55, .55, .13, "6d2b2b", swing, z))
    mesh.box(0, .48, 0, .44, .4, 1.1, "9c3b30", "b84a36").box(0, .55, -.3, .54, .42, .45, "8a332c")
    for i in range(4):
        mesh.add(Mesh().round(0, .86, i * .24 - .38, [(0, .07), (.2, 0)], BONE, 4))
    head = Mesh().box(0, .72, -.78, .36, .3, .44, "b84a36").box(0, .74, -1.08, .24, .13, .24, "9c3b30")
    head.add(Mesh().box(0, .64, -1.02, .22, .08, .32, "6d2b2b").turned((0, .68, -.86), x=-jaw))
    for side in (-1, 1):
        head.box(side * .13, .9, -1.0, .07, .07, .04, EYE, EYE).box(side * .08, .67, -1.18, .03, .09, .03, BONE)
        head.add(Mesh().round(side * .15, .98, -.72, [(0, .07), (.24, 0)], BONE, 4).turned((side * .15, .98, -.72), x=30))
    mesh.add(head, Mesh().round(0, .7, .5, [(0, .06), (.5, .02)], "6d2b2b", 5).turned((0, .75, .52), x=65))
    return mesh.moved(y=abs(math.sin(stride * math.tau)) * .12 - crouch)


def brute(swing=0., raised=20, lean=0., flash=False):
    mesh = Mesh()
    for side in (-1, 1):
        mesh.add(limb(side * .36, .95, .95, .4, "4d3a5c", side * swing))
        mesh.add(Mesh().box(side * .88, .75, 0, .36, .95, .38, "7a5a92").box(side * .88, .45, 0, .44, .36, .46, METAL).box(side * .88, .4, -.02, .26, .08, .28, EYE if flash else "5a2a20").turned((side * .88, 1.75, 0), x=-raised))
        mesh.box(side * .86, 1.68, 0, .5, .34, .56, METAL)
        mesh.add(Mesh().round(side * .22, 2.4, -.05, [(0, .1), (.4, 0)], BONE, 5).turned((side * .22, 2.4, 0), z=-side * 34))
    mesh.box(0, .88, 0, 1.1, .5, .7, "4d3a5c").box(0, 1.3, 0, 1.36, .75, .84, "7a5a92").box(0, 1.35, -.42, .7, .5, .1, METAL)
    mesh.ball(0, 1.6, -.5, .15, .15, .08, "ff6a2a", 8, 4)
    mesh.box(0, 2.0, -.08, .56, .46, .52, "8f6ba8").box(0, 2.02, -.36, .4, .14, .08, DARK)
    for side in (-1, 1):
        mesh.box(side * .13, 2.24, -.35, .13, .08, .05, EYE, EYE)
    return mesh.turned((0, .1, 0), x=-lean)


def fallen(mesh, step, tall):
    """Tip over backwards and break up."""
    return mesh.turned((0, .15, .2), x=(18, 48, 78, 88)[step]).moved(y=(0, .02, .05, 0)[step], scale=(1, (1, .95, .8, .6)[step], 1))


def boom(step):
    mesh = Mesh()
    size = (.35, .8, 1.15, 1.35)[step]
    mesh.ball(0, 0, 0, size * .6, size * .6, size * .6, ("fffbd0", "bff6ff", "5cc8ff", "2a5a9a")[step], 9, 6)
    for i in range(14):
        a, b = i * 2.4, math.sin(i * 1.9)
        r = (.13, .16, .13, .07)[step]
        mesh.ball(math.cos(a) * size, b * size, math.sin(a) * size, r, r, r, ("ffffff", "9beaff", "4aa8ff")[i % 3], 5, 3)
    return mesh


def build():
    def save(mesh, name, plain=False):
        (mesh if plain else lit(mesh, (EYE, shade(EYE, 1.15)))).save(SAMPLE, name)
    for i in range(8):
        wave = math.sin(i * math.tau / 8)
        save(gunner(wave * 34).moved(y=abs(wave) * .05), f"gunner-walk-{i}")
        save(hound(i / 8), f"hound-walk-{i}")
        save(brute(wave * 24, 20 + wave * 8).moved(y=abs(wave) * .06), f"brute-walk-{i}")
    for i in range(2):
        save(gunner(0, 84, 6 - i * 10, i == 1), f"gunner-attack-{i}")
        save(hound(.1 + i * .2, 26 + i * 14).moved(y=.1 * i, z=-.2 * i), f"hound-attack-{i}")
        save(brute(0, 88, 4 - i * 6, i == 1), f"brute-attack-{i}")
    save(gunner(12, 30, -16), "gunner-hurt-0")
    save(hound(.4, 30, .08), "hound-hurt-0")
    save(brute(8, 5, -10), "brute-hurt-0")
    for i in range(4):
        save(fallen(gunner(20, 40), i, 1.8), f"gunner-die-{i}")
        save(hound(.15, 34).turned((0, .4, 0), z=(25, 70, 95, 100)[i]).moved(y=(-.05, -.15, -.12, -.16)[i]), f"hound-die-{i}")
        save(fallen(brute(14, 50), i, 2.4), f"brute-die-{i}")
        save(boom(i), f"boom-{i}", True)
    for color, code in KEYS.items():
        door = Mesh().box(0, 0, 0, 6, 4, .5, "4a4a52")
        for i in range(6):
            door.box(i - 2.5, .2, -.27, .8, 3.5, .06, "5c5d66").box(i - 2.5, .2, .27, .8, 3.5, .06, "5c5d66")
        for z in (-.33, .33):
            door.box(0, 1.5, z, 6, .5, .05, code, code).box(0, 1.15, z, 1.1, 1.2, .1, DARK).box(0, 1.4, z * 1.2, .5, .7, .08, code, code)
        save(door, "depths-door-" + color)
        key = Mesh().box(0, .75, 0, .62, .4, .06, code).box(0, .82, -.04, .42, .26, .03, DARK).box(-.12, .88, -.07, .14, .14, .02, code, code)
        save(key.box(0, .5, 0, .1, .25, .05, METAL), "item-key-" + color)
    gate = Mesh()
    for i in range(13):
        gate.box(i * .48 - 2.88, 0, 0, .1, 4, .1, METAL)
    save(gate.box(0, 1, 0, 6, .14, .14, "ffb03a").box(0, 2.6, 0, 6, .14, .14, "ffb03a"), "depths-lift-gate")
    save(Mesh().box(0, .3, 0, .56, .5, .4, "e9e9ea").box(0, .44, -.21, .34, .1, .03, "e53a35").box(0, .32, -.21, .1, .34, .03, "e53a35").box(0, .8, 0, .3, .02, .1, "e53a35", "e53a35"), "item-health")
    save(Mesh().box(0, .3, 0, .62, .66, .3, "4fae5c").box(0, .42, -.17, .4, .4, .06, "7fe08a").box(-.4, .74, 0, .24, .18, .34, "3d8a49").box(.4, .74, 0, .24, .18, .34, "3d8a49"), "item-armor")
    for name, code, count in (("bolts", "e0a83a", 5), ("shells", "d9423a", 4), ("cells", "4ac8ff", 3)):
        box = Mesh().box(0, .3, 0, .62, .22, .4, "4a4f42")
        for i in range(count):
            box.round((i - (count - 1) / 2) * .5 / count * 1.1, .5, 0, [(0, .05 + .1 / count), (.26, .05 + .1 / count), (.32, .02)], code, 6)
        save(box, "item-" + name)
    bolt = Mesh().box(0, -.05, -.2, .1, .13, .5, METAL).box(0, 0, -.52, .055, .055, .3, DARK).box(0, -.2, .02, .08, .18, .11, "6a4a34").box(0, .08, -.3, .03, .04, .2, "ffb03a", "ffb03a")
    scatter = Mesh().box(0, -.06, -.1, .13, .15, .4, "6a4a34").box(-.045, 0, -.55, .08, .08, .7, METAL).box(.045, 0, -.55, .08, .08, .7, METAL).box(0, -.07, -.5, .15, .08, .24, "8a5f40").box(0, -.22, .08, .09, .2, .12, "6a4a34")
    plasma = Mesh().box(0, -.08, -.2, .2, .22, .6, "3d4658")
    for i in range(4):
        plasma.box(0, -.06, -.3 - i * .11, .24, .2, .04, "4ac8ff", "bff6ff")
    plasma.box(0, -.02, -.74, .13, .13, .14, DARK).box(0, -.24, .04, .09, .18, .12, DARK)
    for name, gun in (("bolt", bolt), ("scatter", scatter), ("plasma", plasma)):
        # On the floor the same gun is larger and lies higher.
        if name != "bolt":
            save(Mesh().add(gun).moved(y=.35, scale=(1.5, 1.5, 1.5)).moved(z=.3, y=.2), "item-" + name)
        save(gun.moved(scale=(.5, .5, .5)), "gun-" + name)
    flash = Mesh()
    for i in range(5):
        flash.add(Mesh().round(0, 0, 0, [(0, .035), (.2, 0)], "fff2a0" if i % 2 else "ffb03a", 4).turned((0, 0, 0), z=i * 72))
    save(flash.ball(0, 0, 0, .06, .06, .06, "ffffff", 6, 4).moved(scale=(.6, .6, .6)), "gun-flash", True)
    fire = Mesh().ball(0, 0, 0, .17, .17, .17, "ffd24a", 7, 5)
    for i in range(6):
        fire.add(Mesh().round(0, .1, 0, [(0, .08), (.2, 0)], "ff6a2a", 4).turned((0, 0, 0), x=i * 60, z=i * 40))
    save(fire, "shot-fire", True)
    save(Mesh().ball(0, 0, 0, .16, .16, .26, "e8fdff", 7, 5).ball(0, 0, .2, .1, .1, .3, "4ac8ff", 6, 4), "shot-plasma", True)


if __name__ == "__main__":
    build()
