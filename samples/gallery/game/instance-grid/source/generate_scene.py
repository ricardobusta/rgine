"""Write the reproducible 256-instance scene used by this sample."""
from pathlib import Path
import json

SAMPLE = Path(__file__).resolve().parents[1]
entities = [{
    "id": "ground",
    "position": [0, -0.6, -12],
    "components": {"bounds": [20, 1, 26], "color": [34, 51, 59]},
}]
for index in range(256):
    column = index % 16
    row = index // 16
    entities.append({
        "id": f"instance-{index}",
        "position": [column * 1.1 - 8.25, 0, -4.0 - row * 1.1],
        "components": {"asset": "marker"},
        "movable": True,
    })

scene = {
    "version": 1,
    "id": "field",
    "script": "game/instance-grid/scripts/field.rhai",
    "presentation_capacity": 8,
    "required": ["marker", "ui-field"],
    "spawn": [0, 1.1, 3.7],
    "fixed_camera": False,
    "ambient": [0.16, 0.20, 0.24],
    "min_horizontal_fov": 82,
    "entities": entities,
}
(SAMPLE / "scenes/field.json").write_text(json.dumps(scene, indent=2) + "\n")
