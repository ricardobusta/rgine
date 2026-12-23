"""Convert the sample's authored vault layout into scene JSON and a door mesh."""
import argparse
import json
from pathlib import Path
import struct

SOURCE = Path(__file__).resolve().parent
SAMPLE = SOURCE.parent


def box(entity_id, position, bounds, color=None, solid=False, label=None):
    components = {"bounds": bounds}
    if color:
        components["color"] = color
    if solid:
        components["solid"] = True
    if label:
        components["properties"] = {"label": label}
    return {"id": entity_id, "position": position, "components": components}


def gate_mesh(size):
    data = bytearray(b"RGM1")
    faces = [
        ((0, 0, 1), (1, 0, 0), (0, 1, 0)),
        ((0, 0, -1), (-1, 0, 0), (0, 1, 0)),
        ((0, 1, 0), (1, 0, 0), (0, 0, -1)),
        ((0, -1, 0), (1, 0, 0), (0, 0, 1)),
        ((1, 0, 0), (0, 0, -1), (0, 1, 0)),
        ((-1, 0, 0), (0, 0, 1), (0, 1, 0)),
    ]
    for normal, u, v in faces:
        # Split the two broad sides into inset bands so lift motion reads at a glance.
        bands = [-1, -.76, -.63, .63, .76, 1] if normal[2] else [-1, 1]
        for index, (bottom, top) in enumerate(zip(bands, bands[1:])):
            color = (0.65, 0.27, 0.045) if index in (1, 3) else (0.085, 0.18, 0.25)
            corners = [
                [(normal[i] + x * u[i] + y * v[i]) * size[i] / 2 for i in range(3)]
                for x, y in [(-1, bottom), (1, bottom), (1, top), (-1, top)]
            ]
            for corner in (0, 1, 2, 0, 2, 3):
                data.extend(struct.pack("<6f", *corners[corner], *color))
    return data


def generate():
    source = json.loads((SOURCE / "layout.json").read_text(encoding="utf-8"))
    if source["version"] != 1:
        raise ValueError("expected layout version 1")
    entities = []
    for name, low, high, color in source["shell"]:
        center = [(a + b) / 2 for a, b in zip(low, high)]
        bounds = [b - a for a, b in zip(low, high)]
        entities.append(box(name, center, bounds, color, name != "deck"))
    for name, label, center, size, color in source["stations"]:
        entities.append(box(name, center, size, color, label=label))
    gate = source["gate"]
    entities.extend([
        box(gate["id"], gate["center"], gate["size"], solid=True, label="Vault gate"),
        {"id": gate["visual_id"], "position": gate["center"], "movable": True,
         "components": {"asset": "gate"}},
    ])
    scene = {
        "version": 1, "id": "vault", "script": "game/signal-vault/scripts/vault.rhai",
        "spawn": [0, .9, 1.8], "move_speed": 3, "min_horizontal_fov": 72,
        "lighting": {"ambient": [.28, .34, .43], "direction": [-.3, -1, .4],
                     "sunlight": [1.0, .9, .8]},
        "data": {"gate": gate}, "entities": entities,
    }
    return {"scenes/vault.json": (json.dumps(scene, indent=2) + "\n").encode(),
            "assets/models/gate.rgm": gate_mesh(gate["size"])}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for name, data in generate().items():
        path = SAMPLE / name
        if args.check:
            if path.read_bytes() != data:
                raise SystemExit(f"{name} needs regeneration")
        else:
            path.write_bytes(data)


if __name__ == "__main__":
    main()
