"""Blender-side static mesh conversion. Invoked only by the local cooker."""
import json
import math
from pathlib import Path
import struct
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector


def verify_external_files(source_root):
    def verify(path):
        resolved = Path(path).resolve()
        if not resolved.is_relative_to(source_root) or not resolved.is_file():
            raise ValueError(f"Missing or undeclared Blender dependency: {Path(path).name}")

    for library in bpy.data.libraries:
        verify(bpy.path.abspath(library.filepath, library=library.parent))
    for image in bpy.data.images:
        if image.source == "FILE" and not image.packed_file and image.filepath:
            verify(bpy.path.abspath(image.filepath, library=image.library))
        if image.source in {"MOVIE", "SEQUENCE", "TILED"}:
            raise ValueError(f"Unsupported image source: {image.name} ({image.source})")


def glb_parts(path):
    data = memoryview(path.read_bytes())
    magic, version, size = struct.unpack_from("<4sII", data)
    if (magic, version, size) != (b"glTF", 2, len(data)):
        raise ValueError("Invalid GLB header")
    chunks = {}
    cursor = 12
    while cursor < len(data):
        size, kind = struct.unpack_from("<I4s", data, cursor)
        cursor += 8
        if cursor + size > len(data) or kind in chunks:
            raise ValueError("Invalid or repeated GLB chunk")
        chunks[kind] = data[cursor:cursor + size]
        cursor += size
    return json.loads(bytes(chunks[b"JSON"])), chunks[b"BIN\0"]


def read_accessor(doc, binary, index):
    accessor = doc["accessors"][index]
    view = doc["bufferViews"][accessor["bufferView"]]
    if "sparse" in accessor or view["buffer"] != 0:
        raise ValueError("Expected a dense accessor from the GLB exporter")
    width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[accessor["type"]]
    component = accessor["componentType"]
    fmt = struct.Struct("<" + {5121: "B", 5123: "H", 5125: "I", 5126: "f"}[component] * width)
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    step = view.get("byteStride", fmt.size)
    count = accessor["count"]
    end = start + max(0, count - 1) * step + (fmt.size if count else 0)
    if start < 0 or step < fmt.size or count < 0 or end > min(len(binary), view.get("byteOffset", 0) + view["byteLength"]):
        raise ValueError("GLB accessor exceeds its buffer view")
    scale = {5121: 255, 5123: 65535}.get(component) if accessor.get("normalized") else None
    values = [fmt.unpack_from(binary, start + step * n) for n in range(count)]
    return [tuple(value / scale for value in row) for row in values] if scale else values


def local_transform(node):
    if "matrix" in node:
        return Matrix(tuple(zip(*[iter(node["matrix"])] * 4))).transposed()
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    return Matrix.LocRotScale(Vector(node.get("translation", [0, 0, 0])),
                              Quaternion((w, x, y, z)), Vector(node.get("scale", [1, 1, 1])))


def convert_mesh(glb, mesh, warnings):
    doc, binary = glb_parts(glb)
    if doc.get("extensionsRequired"):
        raise ValueError("Unexpected required GLB extensions")
    materials = doc.get("materials", [])
    nodes = doc["nodes"]
    stack = [(index, Matrix.Identity(4)) for index in reversed(doc["scenes"][doc.get("scene", 0)]["nodes"])]
    seen = set()
    primitives = []
    all_uv = True
    while stack:
        index, parent = stack.pop()
        if index in seen:
            raise ValueError("Repeated node in GLB scene")
        seen.add(index)
        node = nodes[index]
        world = parent @ local_transform(node)
        stack.extend((child, world) for child in reversed(node.get("children", [])))
        if "mesh" not in node:
            continue
        reverse = world.to_3x3().determinant() < 0
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            if primitive.get("mode", 4) != 4:
                raise ValueError("Model conversion requires GLB triangle primitives")
            attributes = primitive["attributes"]
            positions = read_accessor(doc, binary, attributes["POSITION"])
            colors = read_accessor(doc, binary, attributes["COLOR_0"]) if "COLOR_0" in attributes else None
            uv = read_accessor(doc, binary, attributes["TEXCOORD_0"]) if "TEXCOORD_0" in attributes else None
            if uv is not None and not all(0 <= value <= 1 for pair in uv for value in pair):
                warnings.add("RGM omits tiling UVs outside the normalized atlas range")
                uv = None
            all_uv = all_uv and uv is not None
            material = materials[primitive["material"]] if "material" in primitive else {}
            pbr = material.get("pbrMetallicRoughness", {})
            if ("baseColorTexture" in pbr or "metallicRoughnessTexture" in pbr or any(
                    field in material for field in ("normalTexture", "occlusionTexture", "emissiveTexture"))):
                warnings.add("Material textures remain in the GLB; RGM uses color and optional atlas UVs")
            if material.get("alphaMode", "OPAQUE") != "OPAQUE":
                warnings.add("Material transparency is flattened to opaque RGM geometry")
            factor = pbr.get("baseColorFactor", (1, 1, 1, 1))
            indices = ([item[0] for item in read_accessor(doc, binary, primitive["indices"])]
                       if "indices" in primitive else range(len(positions)))
            if len(indices) % 3 or any(i < 0 or i >= len(positions) for i in indices):
                raise ValueError("Invalid GLB triangle indices")
            if colors is not None and len(colors) != len(positions) or uv is not None and len(uv) != len(positions):
                raise ValueError("GLB attribute vertex counts disagree")
            points = [tuple(world @ Vector(position)) for position in positions]
            primitives.append((points, colors, uv, factor, indices, reverse))
    if not primitives:
        raise ValueError("The active Blender scene has no mesh triangles")
    if not all_uv and any(item[2] is not None for item in primitives):
        warnings.add("RGM omits UVs when only some primitives have supported atlas coordinates")
    vertex = struct.Struct("<8f" if all_uv else "<6f")
    count = 0
    with mesh.open("wb") as stream:
        stream.write(b"RGM2" if all_uv else b"RGM1")
        for positions, colors, uv, factor, indices, reverse in primitives:
            for start in range(0, len(indices), 3):
                subset = indices[start:start + 3]
                if reverse:
                    subset = [subset[0], subset[2], subset[1]]
                for index in subset:
                    rgb = colors[index][:3] if colors is not None else (1, 1, 1)
                    values = (*positions[index], *(value * base for value, base in zip(rgb, factor)))
                    if all_uv:
                        values += tuple(uv[index])
                    if not all(math.isfinite(value) for value in values):
                        raise ValueError("GLB contains non-finite vertex data")
                    stream.write(vertex.pack(*values))
                    count += 1
    if not count:
        raise ValueError("The GLB has no mesh triangles")
    return {"triangles": count // 3, "atlasUVs": all_uv, "warnings": sorted(warnings)}


def main():
    source, source_root, output = map(Path, sys.argv[-4:-1])
    pin = sys.argv[-1]
    version = ".".join(map(str, bpy.app.version))
    if version != pin:
        raise ValueError(f"Expected Blender {pin}, found {version}")
    if source.suffix == ".blend":
        result = bpy.ops.wm.open_mainfile(filepath=str(source), load_ui=False, use_scripts=False)
    else:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        result = bpy.ops.import_scene.fbx(filepath=str(source), use_image_search=False)
    if "FINISHED" not in result:
        raise ValueError("Blender could not open the model")
    verify_external_files(source_root)
    if not any(obj.type == "MESH" for obj in bpy.context.scene.objects):
        raise ValueError("The active Blender scene contains no mesh objects")
    warnings = set()
    if bpy.data.actions or bpy.data.armatures or bpy.data.shape_keys:
        warnings.add("Animation, armatures and shape keys are excluded from static mesh conversion")
    glb = output / "model.glb"
    result = bpy.ops.export_scene.gltf(
        filepath=str(glb), export_format="GLB", use_active_scene=True,
        export_apply=True, export_animations=False, export_skins=False,
        export_morph=False, export_cameras=False, export_lights=False,
        export_yup=True, export_vertex_color="ACTIVE", export_all_vertex_colors=False,
    )
    if "FINISHED" not in result:
        raise ValueError("Blender could not export GLB")
    report = convert_mesh(glb, output / "model.rgm", warnings)
    report["blenderVersion"] = version
    report["blenderBuild"] = bpy.app.build_hash.decode("ascii")
    (output / "report.json").write_text(json.dumps(report, sort_keys=True), encoding="utf-8")


if __name__ == "__main__":
    main()
