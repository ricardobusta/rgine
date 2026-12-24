"""Read a text Unity prefab. Retain local file IDs, GUIDs and instance overrides."""
import json
import math
from pathlib import Path
import re
import sys

if "__file__" in globals():
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / ".toolchain/python"))
else:
    sys.path.insert(0, sys.argv[1])
import yaml

HEADER = re.compile(r"^--- !u!(\d+) &(-?\d+)( stripped)?\s*$", re.M)
GUID = re.compile(r"^[a-fA-F0-9]{32}$")


def read_document(text):
    # Unity uses document header anchors for IDs. Object bodies use fileID
    # records for references and have no need for YAML aliases.
    if any(isinstance(token, (yaml.AliasToken, yaml.AnchorToken)) for token in yaml.scan(text)):
        raise ValueError("Unexpected YAML anchor or alias in object fields")
    return yaml.safe_load(text)


def parse(text):
    headers = list(HEADER.finditer(text))
    if not headers:
        raise ValueError("Expected a text Unity prefab")
    objects = {}
    for index, header in enumerate(headers):
        end = headers[index + 1].start() if index + 1 < len(headers) else len(text)
        doc = read_document(text[header.end():end])
        key = int(header[2])
        if key in objects:
            raise ValueError(f"Duplicate fileID {key}")
        if not isinstance(doc, dict) or len(doc) != 1:
            raise ValueError(f"Expected one object with fields at fileID {key}")
        [(kind, fields)] = doc.items()
        if not isinstance(fields, dict) or not all(isinstance(name, str) for name in fields):
            raise ValueError(f"Expected one object with fields at fileID {key}")
        # A script may serialize fields with the names used here. "fields" lists the originals.
        objects[key] = dict(fields, kind=kind, stripped=bool(header[3]), fields=sorted(fields))
    return objects


def instances(objects):
    for key, obj in objects.items():
        if obj["kind"] != "PrefabInstance":
            continue
        data = obj["m_Modification"]
        changes = data["m_Modifications"]
        props = {c["propertyPath"]: c["value"] for c in changes}
        yield key, dict(guid=obj["m_SourcePrefab"]["guid"], parent=data["m_TransformParent"]["fileID"],
                        properties=props, overrides=changes)


def translation(properties):
    return [float(properties.get("m_LocalPosition." + axis) or 0) for axis in "xyz"]


def file_id(reference):
    key = reference["fileID"]
    if type(key) is not int or not -(2**63) <= key < 2**63:
        raise ValueError("Invalid fileID")
    return key


def vector(fields, axes):
    values = [fields[axis] for axis in axes]
    if any(type(value) not in (int, float) or not math.isfinite(value) for value in values):
        raise ValueError("Invalid transform coordinate")
    return values


def scene_mapping(text, metadata):
    objects = parse(text)
    guid = None
    if metadata is not None:
        matches = re.findall(r"^guid:\s*(\S+)\s*$", metadata, re.M)
        if len(matches) != 1 or not GUID.fullmatch(matches[0]):
            raise ValueError("Expected one asset GUID in .meta sidecar")
        guid = matches[0].lower()
    findings = []
    nodes = []
    transforms = {}
    owners = set()

    def unsupported(key, source, action):
        findings.append(dict(location=str(key), source=source, action=action))

    def unmapped_fields(key, obj, mapped):
        for field in obj["fields"]:
            if field in mapped:
                continue
            unsupported(key, field, "Review this serialized field and map its effect to Rgine content.")

    for key, obj in sorted(objects.items()):
        kind = obj["kind"]
        if obj["stripped"] or kind not in ("GameObject", "Transform", "RectTransform"):
            source = kind
            if kind == "PrefabInstance":
                reference = obj.get("m_SourcePrefab", {})
            else:
                reference = obj.get("m_Script", obj.get("m_CorrespondingSourceObject", {}))
            if isinstance(reference, dict) and (reference_guid := reference.get("guid")):
                source = f"{source} GUID {reference_guid}"
            unsupported(key, source, "Resolve the source component or prefab and map it to Rgine content.")
            unmapped_fields(key, obj, set())
            continue
        if kind == "GameObject":
            if obj.get("m_IsActive", 1) != 1:
                unsupported(key, "m_IsActive", "Implement the initial inactive state in the Rgine scene script.")
            for component in obj.get("m_Component", []):
                component_id = file_id(component["component"])
                if component_id not in objects:
                    unsupported(key, f"m_Component fileID {component_id}",
                                "Resolve this missing component before relying on the imported entity.")
            unmapped_fields(key, obj, {"m_Name", "m_Component", "m_IsActive"})
            continue
        owner = file_id(obj["m_GameObject"])
        if owner in owners or not owner or objects.get(owner, {}).get("kind") != "GameObject":
            raise ValueError(f"Invalid or repeated GameObject reference {owner} on Transform {key}")
        owners.add(owner)
        transforms[key] = owner
        if kind == "RectTransform":
            unsupported(key, kind, "Recreate anchors and responsive layout in the Rgine HUD.")
        if vector(obj["m_LocalRotation"], "xyzw") not in ([0, 0, 0, 1], [0, 0, 0, -1]):
            unsupported(key, "m_LocalRotation", "Apply the rotation when rebuilding the node geometry or behavior.")
        if vector(obj["m_LocalScale"], "xyz") != [1, 1, 1]:
            unsupported(key, "m_LocalScale", "Apply the scale when rebuilding the node geometry.")
        unmapped_fields(key, obj, {"m_GameObject", "m_Father", "m_LocalPosition",
                                   "m_LocalRotation", "m_LocalScale"})

    for key, owner in transforms.items():
        obj = objects[key]
        game_object = objects[owner]
        name = game_object["m_Name"]
        if not isinstance(name, str) or not name:
            raise ValueError(f"Invalid name on GameObject {owner}")
        parent = file_id(obj["m_Father"])
        mapped_parent = transforms.get(parent)
        if parent and mapped_parent is None:
            if objects.get(parent, {}).get("stripped") is not True:
                raise ValueError(f"Unknown parent Transform {parent} on Transform {key}")
            unsupported(key, f"m_Father fileID {parent}",
                        "Resolve the stripped prefab parent before placing this node in world space.")
        properties = {}
        if isinstance(game_object.get("m_TagString"), str):
            properties["sourceTag"] = game_object["m_TagString"]
        layer = game_object.get("m_Layer")
        if type(layer) is int and 0 <= layer <= 31:
            properties["sourceLayer"] = layer
        nodes.append(dict(name=name, key=str(owner), parent=None if mapped_parent is None else str(mapped_parent),
                          position=vector(obj["m_LocalPosition"], "xyz"), properties=properties))

    for key, obj in objects.items():
        if obj["kind"] == "GameObject" and not obj["stripped"] and key not in owners:
            unsupported(key, "GameObject without a mapped Transform", "Resolve its Transform and re-import.")
    if any(node["position"][2] for node in nodes):
        unsupported("document", "Left-handed coordinates",
                    "The values are unchanged. Unity's Z axis points the opposite way, so mirror Z or the scene is reversed.")
    if not nodes:
        raise ValueError("No importable Unity transforms")
    return dict(nodes=nodes, findings=findings, guid=guid)


if __name__ == "__main__":
    try:
        request = json.load(sys.stdin)
        print(json.dumps(scene_mapping(request["source"], request["metadata"]), allow_nan=False))
    except (ValueError, KeyError, AttributeError, TypeError, OverflowError, RecursionError, yaml.YAMLError) as error:
        sys.exit(f"Unity text parser: {error}")
