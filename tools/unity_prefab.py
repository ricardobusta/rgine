"""Read a text Unity prefab. Retain local file IDs, GUIDs and instance overrides."""
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / ".toolchain/python"))
import yaml

HEADER = re.compile(r"^--- !u!(\d+) &(-?\d+)( stripped)?\s*$", re.M)


def parse(text):
    headers = list(HEADER.finditer(text))
    if not headers:
        raise ValueError("Expected a text Unity prefab")
    objects = {}
    for index, header in enumerate(headers):
        end = headers[index + 1].start() if index + 1 < len(headers) else len(text)
        doc = yaml.load(text[header.end():end], Loader=getattr(yaml, "CSafeLoader", yaml.SafeLoader))
        key = int(header[2])
        if key in objects:
            raise ValueError(f"Duplicate fileID {key}")
        kind, fields = next(iter(doc.items()))
        objects[key] = dict(kind=kind, stripped=bool(header[3]), **fields)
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
