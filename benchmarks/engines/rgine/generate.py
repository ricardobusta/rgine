"""Write the RGine project of one shared workload.

Usage: generate.py SCENE COUNT TICKS FOLDER
Scenes: empty, moving, native (moving in a Rust module), physics and crowd.
"""
from pathlib import Path
import json
import math
import shutil
import struct
import sys

MOVING = """fn update(state, event) {
    if event.phase == "enter" { state = #{tick: 0}; }
    if event.phase == "step" { state.tick += 1; }
    let poses = #{};
    for i in 0..COUNT {
        let bob = sin(state.tick.to_float() * 0.035 + i.to_float() * 0.13) * 0.12;
        let yaw = (state.tick * 2 + i * 17) % 360;
        poses["m" + i] = [(i % COLUMNS).to_float() * 1.1 - HALF, bob,
            HALF - (i / COLUMNS).to_float() * 1.1, yaw.to_float()];
    }
    #{state: state, poses: poses, camera: CAMERA}
}
"""
PHYSICS = """fn update(state, event) {
    let poses = #{};
    if event.phase == "step" {
        let bodies = event.physics.bodies;
        for i in 0..COUNT {
            let id = "m" + i;
            let at = bodies[id].position;
            poses[id] = [at[0], at[1], at[2], 0.0];
        }
    }
    #{state: state, poses: poses, camera: CAMERA}
}
"""
MODULE = """
[[modules]]
id = "mover"
crate = "mover"
interface = "v1"
state_version = 1
scenes = ["work"]
capabilities = ["presentation"]
"""
IDLE = "fn update(state, event) { #{state: state, camera: CAMERA} }\n"


def drop_position(index):
    """Layers of 16 by 16 boxes, each layer a little off the one below."""
    layer, cell = divmod(index, 256)
    shift = layer % 3 * 0.2
    return [cell % 16 * 1.3 - 9.75 + shift, 1 + layer * 1.5, cell // 16 * 1.3 - 9.75 + shift]


def box(size, color):
    """An RGM1 mesh: position and colour of 36 vertices."""
    out = bytearray(b"RGM1")
    faces = [((0, 0, -1), (1, 0, 0), (0, 1, 0)), ((0, 0, 1), (-1, 0, 0), (0, 1, 0)),
             ((-1, 0, 0), (0, 0, 1), (0, 1, 0)), ((1, 0, 0), (0, 0, -1), (0, 1, 0)),
             ((0, -1, 0), (1, 0, 0), (0, 0, 1)), ((0, 1, 0), (1, 0, 0), (0, 0, -1))]
    for normal, u, v in faces:
        corners = [[(normal[i] + u[i] * x + v[i] * y) * size[i] / 2 for i in range(3)]
                   for x, y in [(-1, -1), (1, -1), (1, 1), (-1, 1)]]
        for corner in (0, 1, 2, 0, 2, 3):
            out += struct.pack("<6f", *corners[corner], *color)
    return bytes(out)


def main():
    name, count, ticks, folder = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), Path(sys.argv[4])
    folder.mkdir(parents=True, exist_ok=True)
    physics = name == "physics"
    count = 0 if name == "empty" else count
    columns = math.ceil(math.sqrt(count)) or 1
    half = (columns - 1) * 0.55
    entities = [{"id": "ground", "position": [0, -1.1, 0],
                 "components": {"bounds": [200, 1, 200], "color": [34, 51, 59]}}]
    if name in ("moving", "native", "physics"):
        entities += [{"id": f"m{i}", "movable": True, "components": {"asset": "marker"},
                      "position": drop_position(i) if physics else [0, 0, 0]} for i in range(count)]
    scene = {"version": 1, "id": "work", "script": "work.rhai", "required": ["marker"],
             "spawn": [0, 30, 45], "fixed_camera": True, "vertical_fov": 50,
             "ambient": [0, 0, 0], "entities": entities,
             "lighting": {"ambient": [0.3] * 3, "sunlight": [0.7] * 3, "direction": [3, 9, 4]}}
    if physics:
        bodies = {f"m{i}": {"desc": {"body_type": "dynamic", "position": drop_position(i),
                                     "shape": {"kind": "box", "half_extents": [0.5] * 3}, "friction": 0.5}}
                  for i in range(count)}
        bodies["ground"] = {"desc": {"body_type": "fixed", "position": [0, -1.1, 0],
                                     "shape": {"kind": "box", "half_extents": [100, 0.5, 100]}, "friction": 0.5}}
        scene["physics"] = {"dimension": "3d", "gravity": [0, -9.81, 0], "bodies": bodies}
    if name == "crowd":
        scene["crowds"] = {"people": {
            "count": count, "speed": [1.0, 1.7], "stride": 1.4, "members": [{"asset": "marker"}],
            "paths": [{"points": [[-20, 0, 15], [20, 0, 15], [20, 0, -15], [-20, 0, -15]],
                       "width": 12}]}}
    script = {"moving": MOVING, "physics": PHYSICS}.get(name, IDLE)
    for key, value in [("COUNT", count), ("COLUMNS", columns), ("HALF", float(half)),
                       ("CAMERA", [0.0, 30.0, 45.0, 0.0, -math.degrees(math.atan2(30, 45))])]:
        script = script.replace(key, str(value))
    (folder / "game.toml").write_text(
        'version = 1\nname = "Workload"\ndescription = "A shared benchmark workload"\nentry = "work"\nactions = []\n\n[scenes]\n'
        'work = "work.json"\n\n[assets]\nmarker = { path = "marker.rgm" }\n\n[tests]\n'
        'work = "replay.json"\n'
        + (MODULE if name == "native" else ""))
    if name == "native":
        shutil.copytree(Path(__file__).parent / "mover", folder / "mover", dirs_exist_ok=True)
    (folder / "work.json").write_text(json.dumps(scene))
    (folder / "work.rhai").write_text(script)
    (folder / "marker.rgm").write_bytes(
        box((1, 1, 1) if physics else (0.62, 1.1, 0.62), (0.12, 0.62, 0.38)))
    (folder / "replay.json").write_text(json.dumps(
        {"seed": 1, "steps": [{"input": {"actions": []}, "ticks": ticks, "expect": {"/scene": "work"}}]}))


if __name__ == "__main__":
    main()
