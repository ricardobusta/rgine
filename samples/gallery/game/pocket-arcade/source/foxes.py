"""The small 3D fox of Sky Steps and Grove Quest, with a walk, a jump and a sword stroke."""
import sys

from pixels import ARCADE

sys.path.insert(0, str(ARCADE.parent / "shared/source"))
from shapes import Mesh  # noqa: E402

COAT, CREAM, DARK, SCARF = "fa7a2c", "fff0cc", "3a2438", "2ac0d8"


def fox(legs=(0, 0), arms=(0, 0), hop=0., tail=0., sword=None):
    """Legs and arms swing forward by degrees. The fox looks to -Z and is 1.2 units tall."""
    body = Mesh()
    for i, side in enumerate((-1, 1)):
        leg = Mesh().box(0, 0, 0, .17, .24, .2, COAT).box(0, -.02, -.03, .19, .12, .27, DARK)
        body.add(leg.turned((0, .24, 0), x=legs[i]).moved(.13 * side, 0, 0))
        arm = Mesh().box(0, -.27, 0, .12, .28, .14, COAT).box(0, -.33, 0, .13, .1, .15, CREAM)
        if i == 1 and sword is not None:
            arm.box(0, -.32, -.1, .16, .06, .1, "8a5a3a").box(0, -.31, -.55, .05, .05, .85, "e8f4ff", "ffffff").box(0, -.36, -.14, .2, .14, .05, "ffc84a")
        body.add(arm.turned((0, 0, 0), x=arms[i], z=8 * side).moved(.27 * side, .56, 0))
    body.box(0, .2, 0, .4, .4, .3, COAT).box(0, .24, -.13, .24, .3, .06, CREAM)
    body.box(0, .54, 0, .44, .1, .36, SCARF).box(.13, .4, .19, .12, .2, .05, SCARF)
    head = Mesh().box(0, .62, 0, .56, .4, .44, COAT).box(0, .64, -.24, .26, .16, .16, CREAM).box(0, .76, -.32, .09, .07, .06, DARK)
    for side in (-1, 1):
        head.box(.2 * side, .62, -.2, .15, .18, .08, CREAM).box(.14 * side, .82, -.225, .07, .11, .03, DARK)
        head.round(.2 * side, 1, .02, [(0, .13), (.26, 0)], COAT, 4).round(.2 * side, 1.01, -.03, [(0, .07), (.17, 0)], DARK, 4)
    body.add(head)
    tip = Mesh().round(0, 0, 0, [(0, .05), (.2, .15), (.42, .14)], COAT, 6).round(0, .42, 0, [(0, .14), (.2, 0)], CREAM, 6)
    body.add(tip.turned((0, 0, 0), x=62 + tail).moved(0, .3, .13))
    return body.moved(0, hop, 0)


def save():
    frames = {
        "stand": fox(), "run-0": fox((38, -38), (-34, 34), .03, 8), "run-1": fox((6, -6), (-6, 6), .07), "run-2": fox((-38, 38), (34, -34), .03, 8), "run-3": fox((-6, 6), (6, -6), .07),
        "jump": fox((-30, 24), (150, 150), 0, 26), "fall": fox((18, -12), (110, 110), 0, -30),
        "blade": fox(sword=1), "blade-0": fox((38, -38), (-34, 20), .03, 8, 1), "blade-1": fox((-38, 38), (34, -20), .03, 8, 1),
        "slash-0": fox((-14, 18), (-20, 130), 0, 0, 1), "slash-1": fox((-24, 24), (-30, 50), 0, 0, 1),
    }
    for name, mesh in frames.items():
        mesh.save("pocket-arcade", "kit-" + name)
    return list(frames)


if __name__ == "__main__":
    print(save())
