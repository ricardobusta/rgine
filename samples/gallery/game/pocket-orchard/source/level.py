"""Write the scene of Pocket Orchard: the island, its rules and the orders of the guests."""
import json
from pathlib import Path

SCENE = Path(__file__).resolve().parents[1] / "scenes/orchard.json"
# Name, seconds for each fruit, price of a fruit, price of a seed, orders until it is known.
FRUITS = [("apple", 8, 3, 5, 0), ("pear", 14, 7, 20, 3), ("orange", 22, 13, 45, 8), ("cherry", 34, 22, 90, 13)]
A, P, O, C = range(4)
GUESTS = ["rabbit", "bear", "cat", "pig", "fox", "mouse"]
# Who comes, what they say and what they want. New fruits appear two orders after they are known.
ORDERS = [
    ("mouse", "A snack for the road", [(A, 2)]), ("bear", "Breakfast, please", [(A, 3)]), ("pig", "Apple pie tonight", [(A, 5)]),
    ("cat", "Jam for two", [(A, 6)]), ("fox", "A gift for grandma", [(A, 8)]), ("mouse", "I smell pears!", [(P, 2)]),
    ("bear", "Fruit salad", [(A, 4), (P, 3)]), ("pig", "Second breakfast", [(P, 5)]), ("cat", "Pear cake", [(P, 6)]),
    ("fox", "A picnic basket", [(A, 6), (P, 5)]), ("bear", "Fresh juice", [(O, 3)]), ("mouse", "Party for ten mice", [(A, 9), (O, 2)]),
    ("pig", "Marmalade season", [(O, 6)]), ("cat", "Sweet and sour", [(P, 6), (O, 4)]), ("fox", "For the whole den", [(A, 8), (O, 6)]),
    ("mouse", "One cherry on top", [(C, 2)]), ("bear", "The big feast", [(P, 8), (O, 6)]), ("cat", "Cherry tart", [(C, 5)]),
    ("pig", "Prize-winning pie", [(A, 10), (C, 4)]), ("fox", "Opening the fair", [(O, 6), (C, 6)])]
PLOTS = [(x, z) for z in (4.9, 1., -2.9) for x in (0, -4.4, 4.4)]
CLEAR = [0, 0, 0, 15, 35, 60, 100, 150, 220]  # Price to clear each plot.
HIVES = [40, 130, 300]


def main():
    entities, trees = [], [f"orchard-{name}-{stage}" for name, *_ in FRUITS for stage in range(6)]

    def add(name, asset, position, frames=(), movable=True):
        parts = {"asset": asset, **({"frames": list(frames)} if frames else {})}
        entities.append({"id": name, "position": list(position), **({"movable": True} if movable else {}), "components": parts})

    add("island", "orchard-island", (0, 0, 0), movable=False)
    add("clouds", "orchard-clouds", (0, 0, 0), movable=False)
    add("house", "orchard-house", (-8.7, 0, -2.6), movable=False)
    add("can", "orchard-can", (-7.9, 0, .1), movable=False)
    for i, (x, z) in enumerate(PLOTS):
        add(f"tree-{i}", trees[0], (x, 0, z), trees[1:])
        add(f"soil-{i}", "orchard-soil", (x, 0, z))
        add(f"wild-{i}", "orchard-wild", (x, 0, z))
    for i in range(3):
        add(f"hive-{i}", "orchard-hive", (8.8, 0, -3.4 + i * 1.7))
        add(f"bee-{i}", "orchard-bee", (8.8, 1, -3.4 + i * 1.7))
        frames = [f"guest-{name}-{step}" for name in GUESTS for step in range(6)]
        add(f"guest-{i}", frames[0], (0, 0, -6.5), frames[1:])
    add("gardener", "guest-rabbit-0", (2.2, 0, 6.4), [f"guest-rabbit-{i}" for i in range(1, 6)])
    add("crow", "crow-0", (0, 9, 0), [f"crow-{i}" for i in range(1, 5)])
    add("ring", "orchard-ring", (0, 0, 0))
    add("drops", "orchard-drops", (0, 0, 0))
    flying = [f"orchard-fly-{name}" for name, *_ in FRUITS] + ["orchard-fly-coin"]
    for i in range(9):
        add(f"fly-{i}", flying[0], (0, 0, 0), flying[1:])
    add("flags", "orchard-flags", (0, 0, 0))
    add("fair", "orchard-fair", (0, 0, 0))
    add("balloon", "orchard-balloon", (11.5, -3.5, -15))
    orders = []
    for who, text, wants in ORDERS:
        worth = sum(FRUITS[kind][2] * count for kind, count in wants)
        orders.append({"who": GUESTS.index(who), "text": text, "wants": [list(want) for want in wants], "coins": worth + max(4, worth // 4)})
    scene = {
        "version": 1, "id": "orchard", "script": "game/pocket-orchard/scripts/orchard.rhai", "fixed_camera": True, "free_mouse": True,
        "vertical_fov": 34, "min_horizontal_fov": 32,
        "music": {"asset": "music-orchard", "gain": 0.2},
        "required": ["ui-orchard", "light-sound", "oops", "turn", "water-sound", "caw", "awaken",
                     *(f"fruit-{name}" for name, *_ in FRUITS), "fruit-coin", "fruit-water",
                     "orchard-pick-a", "orchard-pick-b", "orchard-pick-c", "water-short", "plant-seed", "sale"],
        "ambient": [.85, .92, 1], "sky": [[.3, .62, .92], [.66, .87, .96]], "fog": [40, 130],
        "lighting": {"ambient": [.55, .57, .62], "sunlight": [1, .88, .66], "direction": [-.55, .8, .45],
                     "shadows": {"center": [0, 0, -.5], "radius": 13, "resolution": 2048, "strength": .6}},
        "data": {"fruits": [{"time": time, "price": price, "seed": seed, "orders": known} for _, time, price, seed, known in FRUITS],
                 "plots": [[float(x), float(z)] for x, z in PLOTS], "clear": CLEAR, "hives": HIVES, "orders": orders, "fakeReward": 40},
        "entities": entities}
    SCENE.write_text(json.dumps(scene, indent=1) + "\n")


if __name__ == "__main__":
    main()
