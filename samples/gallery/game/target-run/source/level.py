"""Write the waves, the covers and the monsters of Target Run into its scene."""
import json
from pathlib import Path

SCENE = Path(__file__).resolve().parents[1] / "scenes/range.json"
RAILS = [-4.0, -10.0, -16.0]
COUNTS = {"blob": 4, "imp": 4, "brute": 2, "moth": 3, "owl": 2}

# Each monster is (tick, kind, rail, side it comes from, place where it stops).
# At most three are in the open at a time, and every wave adds one idea.
WAVES = [
    ("Blobs are slow", [(0, "blob", 0, -1, 0), (150, "blob", 0, 1, 3), (330, "blob", 0, -1, -2.6), (400, "blob", 1, 1, 2),
                        (600, "blob", 0, 1, .8), (660, "blob", 1, -1, -2)]),
    ("Imps run", [(0, "imp", 0, 1, -1.5), (170, "imp", 1, -1, 1.5), (330, "blob", 0, -1, 2.6), (390, "imp", 1, 1, -2),
                  (570, "imp", 0, -1, 0), (630, "imp", 1, 1, 3.4), (690, "blob", 0, 1, -3)]),
    ("Look up, and spare the owls", [(0, "moth", 0, -1, 1), (180, "owl", 0, 1, 0), (260, "moth", 1, 1, -2.4), (430, "blob", 0, -1, -1),
                                     (480, "moth", 1, -1, 3), (660, "owl", 1, -1, 2), (700, "imp", 0, 1, -2), (850, "moth", 0, 1, 0)]),
    ("Brutes take three hits", [(0, "brute", 0, -1, -1), (260, "imp", 1, 1, 2), (430, "brute", 1, 1, 0), (560, "blob", 0, -1, 2.8),
                                (760, "moth", 1, -1, -3), (820, "brute", 0, 1, 1.5)]),
    ("Everyone at once", [(0, "imp", 0, -1, 1), (70, "blob", 1, 1, -2), (220, "moth", 1, -1, 2.4), (300, "owl", 0, 1, -1.5),
                          (340, "imp", 2, 1, 4), (500, "brute", 0, -1, 0), (620, "imp", 1, 1, 3), (760, "moth", 0, 1, -2),
                          (820, "blob", 2, -1, -4), (960, "brute", 1, 1, -1), (1040, "imp", 0, -1, 2.6), (1180, "moth", 1, 1, 0)]),
]
SIZE = {"plank": (.9, 2.0), "tree": (.8, 2.3), "wagon": (1.45, 1.8)}
# Only the middle rail moves. The covers of the others stand still.
COVERS = [(0, "wagon", -5.8, 0), (0, "plank", 5.2, 0), (1, "tree", -5.2, .012), (1, "wagon", 4, .012), (1, "plank", 13, .012),
          (2, "tree", -7.5, 0), (2, "wagon", .4, 0), (2, "tree", 8, 0)]


def main():
    scene = json.loads(SCENE.read_text())
    moving = tuple(kind + "-" for kind in COUNTS) + ("obstacle-", "bullseye-")
    entities = [entity for entity in scene["entities"] if not entity["id"].startswith(moving)]
    monsters, obstacles = [], []

    def add(name, position, asset, frames=()):
        parts = {"asset": asset}
        if frames:
            parts["frames"] = list(frames)
        entities.append({"id": name, "position": position, "movable": True, "components": parts})

    for kind, count in COUNTS.items():
        base, end = ("friend-owl", "fly") if kind == "owl" else ("monster-" + kind, "fall")
        frames = [f"{base}-{i}" for i in range(1, 8)] + [f"{base}-{end}-{i}" for i in range(8)]
        for i in range(count):
            add(f"{kind}-{i}", [0, 0, -30], base + "-0", frames)
            monsters.append({"id": f"{kind}-{i}", "kind": kind})
    for i, (rail, kind, x, speed) in enumerate(COVERS):
        half, high = SIZE[kind]
        add(f"obstacle-{i}", [x, 0, RAILS[rail]], "obstacle-" + kind)
        obstacles.append({"id": f"obstacle-{i}", "x": float(x), "speed": float(speed), "y": 0.0, "z": RAILS[rail], "half": half, "low": -1.0, "high": high})
        if kind == "plank":
            add(f"bullseye-{i}", [x, 1.02, RAILS[rail] + .1], "bullseye-0", [f"bullseye-{n}" for n in range(1, 4)])
            obstacles[-1]["bullseye"] = f"bullseye-{i}"
    waves = [{"title": title, "monsters": [[tick, kind, rail, side, float(stop)] for tick, kind, rail, side, stop in monsters_]}
             for title, monsters_ in WAVES]
    scene["data"] = {"rails": RAILS, "monsters": monsters, "obstacles": obstacles, "waves": waves}
    scene["entities"] = entities
    SCENE.write_text(json.dumps(scene, indent=1) + "\n")


if __name__ == "__main__":
    main()
