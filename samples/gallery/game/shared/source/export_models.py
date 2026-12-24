"""Blender 5.0.1: export each named collection as a deterministic RGM mesh.

Run: blender -b GAME/source/GAME.blend --python export_models.py
Each collection needs a triangle_limit property. Animated collections also
need frames and may set frame_start (default 1).

Blender's bevel can change the last bit of a UV between runs. An existing model
stays as it is when every value matches within TOLERANCE.
"""

from array import array
import importlib.util
import json
import math
from pathlib import Path
import sys
import tempfile
import traceback

import bpy


ROOT = Path(__file__).resolve().parents[5]
CONVERTER = ROOT / "crates/rgine/src/model_import.py"
spec = importlib.util.spec_from_file_location("rgine_model_import", CONVERTER)
model_import = importlib.util.module_from_spec(spec)
spec.loader.exec_module(model_import)
TOLERANCE = 1e-6


def same_model(old, new):
    if len(old) != len(new) or old[:4] != new[:4]:
        return False
    return old == new or all(abs(a - b) <= TOLERANCE
                             for a, b in zip(array("f", old[4:]), array("f", new[4:])))


def collection_meshes(collection):
    return sorted((obj for obj in collection.all_objects if obj.type == "MESH"), key=lambda obj: obj.name)


def check_source_uv(meshes):
    has_uv = False
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for obj in meshes:
        mesh = bpy.data.meshes.new_from_object(
            obj.evaluated_get(depsgraph), preserve_all_data_layers=True, depsgraph=depsgraph
        )
        try:
            uv = mesh.uv_layers.active
            if uv is None:
                continue
            has_uv = True
            for loop in uv.data:
                if not all(math.isfinite(value) and 0 <= value <= 1 for value in loop.uv):
                    raise ValueError(f"{obj.name}: atlas UV outside 0..1")
        finally:
            bpy.data.meshes.remove(mesh)
    return has_uv


def evaluated_copies(meshes):
    temp = bpy.data.collections.new("_rgine_export")
    bpy.context.scene.collection.children.link(temp)
    copies = []
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for obj in meshes:
        evaluated = obj.evaluated_get(depsgraph)
        mesh = bpy.data.meshes.new_from_object(evaluated, preserve_all_data_layers=True, depsgraph=depsgraph)
        copy = bpy.data.objects.new(obj.name, mesh)
        copy.matrix_world = obj.matrix_world.copy()
        temp.objects.link(copy)
        copies.append(copy)
    return temp, copies


def export_frame(collection, name, limit, output):
    meshes = collection_meshes(collection)
    if not meshes:
        raise ValueError(f"{collection.name}: collection has no meshes")
    has_uv = check_source_uv(meshes)
    temp, copies = evaluated_copies(meshes)
    try:
        bpy.ops.object.select_all(action="DESELECT")
        for obj in copies:
            obj.select_set(True)
        bpy.context.view_layer.objects.active = copies[0]
        with tempfile.TemporaryDirectory(prefix="rgine-art-") as scratch:
            glb = Path(scratch) / "model.glb"
            rgm = Path(scratch) / "model.rgm"
            result = bpy.ops.export_scene.gltf(
                filepath=str(glb), export_format="GLB", use_selection=True,
                export_apply=True, export_animations=False, export_skins=False,
                export_morph=False, export_cameras=False, export_lights=False,
                export_yup=True, export_vertex_color="ACTIVE", export_all_vertex_colors=False,
            )
            if "FINISHED" not in result:
                raise ValueError(f"{name}: GLB export failed")
            warnings = set()
            report = model_import.convert_mesh(glb, rgm, warnings)
            if report["triangles"] > limit:
                raise ValueError(f"{name}: {report['triangles']} triangles exceed {limit}")
            if has_uv and not report["atlasUVs"]:
                raise ValueError(f"{name}: atlas UVs were lost during conversion")
            output.mkdir(parents=True, exist_ok=True)
            destination = output / f"{name}.rgm"
            payload = rgm.read_bytes()
            if not destination.exists() or not same_model(destination.read_bytes(), payload):
                destination.write_bytes(payload)
            return {"file": destination.name, **report, "bytes": len(payload)}
    finally:
        bpy.ops.object.select_all(action="DESELECT")
        for obj in copies:
            bpy.data.objects.remove(obj, do_unlink=True)
        bpy.data.collections.remove(temp)


def main():
    if tuple(bpy.app.version) != (5, 0, 1):
        raise ValueError(f"Expected Blender 5.0.1, got {bpy.app.version_string}")
    source = Path(bpy.data.filepath)
    if not source.is_file() or source.parent.name != "source":
        raise ValueError("Open a saved GAME/source/GAME.blend before exporting")
    output = source.parent.parent / "assets/models"
    scene = bpy.context.scene
    reports = []
    for collection in sorted(bpy.data.collections, key=lambda item: item.name):
        if "triangle_limit" not in collection:
            continue
        limit = collection["triangle_limit"]
        frames = collection.get("frames", 1)
        start = collection.get("frame_start", 1)
        if type(limit) is not int or limit < 1 or type(frames) is not int or frames < 1 or type(start) is not int:
            raise ValueError(f"{collection.name}: invalid export properties")
        for index in range(frames):
            scene.frame_set(start + index)
            name = f"{collection.name}-{index}" if "frames" in collection else collection.name
            reports.append(export_frame(collection, name, limit, output))
    if not reports:
        raise ValueError("No collections have a triangle_limit property")
    print(json.dumps(reports, sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        traceback.print_exc()
        sys.exit(1)
