"""Proposed public import boundary for deterministic text and interchange adapters."""
import json
import struct
from project import ProjectCase

UNITY = """%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1 &10
GameObject:
  m_Component:
  - component: {fileID: 11}
  m_Name: Anchor
--- !u!4 &11
Transform:
  m_GameObject: {fileID: 10}
  m_LocalPosition: {x: 1, y: 2, z: 0}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 0}
  m_Children:
  - {fileID: 21}
--- !u!1 &20
GameObject:
  m_Component:
  - component: {fileID: 21}
  - component: {fileID: 22}
  m_Name: Child
--- !u!4 &21
Transform:
  m_GameObject: {fileID: 20}
  m_LocalPosition: {x: 3, y: 0, z: 0}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 11}
  m_Children: []
--- !u!114 &22
MonoBehaviour:
  m_GameObject: {fileID: 20}
  m_Script: {fileID: 11500000, guid: 789abcdef0123456789abcdef0123456, type: 3}
"""

GODOT = """[gd_scene format=3]

[node name="Anchor" type="Node3D"]
position = Vector3(1, 2, 0)

[node name="Child" type="Node3D" parent="."]
position = Vector3(3, 0, 0)
metadata/unsupported_behavior = "scripted
second line"
"""

GLTF = json.dumps({
    "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0]}],
    "nodes":[{"name":"Anchor","translation":[1,2,0],"children":[1]},
             {"name":"Child","translation":[3,0,0]}]
})


class Import(ProjectCase):
    def check_import(self, adapter, name, text, marker):
        self.write()
        source = self.root / "originals" / name
        source.parent.mkdir()
        source.write_text(text, encoding="utf8")
        if adapter == "unity":
            source.with_suffix(".prefab.meta").write_text(
                "fileFormatVersion: 2\nguid: 0123456789abcdef0123456789abcdef\n")
        if adapter == "unreal":
            source.with_suffix(".json").write_text(json.dumps({
                "version":1, "nodes":[{"node":1,"sourceId":"child-01","blueprint":"OpenDoor"}]
            }))
        args = ("import", "--adapter", adapter, "--source", "originals/" + name,
                "--adapter-version", "1", "--scene", "converted")
        plan = self.invoke(*args, "--plan")
        self.assertEqual(plan["adapterVersion"], 1)
        self.assertEqual(plan["adapter"], adapter)
        self.assertEqual(json.loads((self.root / "stage.json").read_text()), self.scene)
        self.assertTrue(any(marker in json.dumps(issue) and issue["action"]
                            for issue in plan["findings"]), "missing actionable fidelity report")
        self.assertEqual(plan["sourceHash"], self.invoke(*args, "--plan")["sourceHash"])
        result = self.invoke(*args, "--apply")
        output = (self.root / result["scenePath"]).resolve()
        self.assertTrue(output.is_relative_to(self.root.resolve()))
        self.assertNotEqual(output, source)
        baseline = output.read_bytes()
        entities = json.loads(baseline)["entities"]
        ids = result["ids"]
        self.assertNotEqual(ids["Anchor"], ids["Child"])
        by_id = {e["id"]: e for e in entities}
        self.assertEqual(len(by_id), len(entities))
        self.assertEqual(by_id[ids["Child"]]["parent"], ids["Anchor"])
        self.assertEqual(by_id[ids["Anchor"]]["position"], [1, 2, 0])
        self.assertEqual(by_id[ids["Child"]]["position"], [3, 0, 0])
        self.assertEqual(self.invoke("validate")["scenes"], 2)
        self.assertEqual(self.invoke(*args, "--apply")["ids"], ids)
        self.assertEqual(output.read_bytes(), baseline)
        self.assertEqual(source.read_text(encoding="utf8"), text)
        if adapter == "unity":
            sidecar = source.with_suffix(".prefab.meta")
            metadata = sidecar.read_text()
            self.assertEqual(plan["sourceGuid"], "0123456789abcdef0123456789abcdef")
            self.assertEqual(set(result["sourceIds"]), {"10", "20"})
            sidecar.write_text(metadata + "# edited since plan\n")
            self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                        reject="source changed since plan")
            sidecar.write_text(metadata.replace("0123456789abcdef", "fedcba9876543210"))
            self.invoke(*args, "--apply", reject="belongs to a different source")
            self.assertEqual(output.read_bytes(), baseline)
            sidecar.write_text(metadata)
        source.write_bytes(b"truncated")
        self.invoke(*args, "--apply", reject=name)
        self.assertEqual(output.read_bytes(), baseline)
        self.assertEqual(self.invoke("validate")["scenes"], 2)

    def test_m2_4_unity_text(self):
        self.check_import("unity", "scene.prefab", UNITY, "MonoBehaviour")

    def test_m2_4_godot_text(self):
        self.check_import("godot", "scene.tscn", GODOT, "unsupported_behavior")

    def test_m2_4_godot_common_nodes_keep_positions_on_refresh(self):
        self.write()
        source = self.root / "common.tscn"
        original = '''[gd_scene format=3]
[node name="Root" type="Node2D"]
[node name="Visual" type="Sprite2D" parent="."]
position = Vector2(12, -3)
texture = ExtResource("1")
[node name="Camera" type="Camera3D" parent="."]
position = Vector3(2, 4, 6)
'''
        source.write_text(original)
        args = ("import", "--adapter", "godot", "--source", source.name,
                "--adapter-version", "1", "--scene", "common")
        plan = self.invoke(*args, "--plan")
        self.assertIn("Sprite2D", json.dumps(plan["findings"]))
        self.assertIn("texture", json.dumps(plan["findings"]))
        result = self.invoke(*args, "--apply")
        path = self.root / result["scenePath"]
        entities = json.loads(path.read_text())["entities"]
        self.assertEqual(entities[1]["position"], [12, -3, 0])
        self.assertEqual(entities[2]["position"], [2, 4, 6])
        source.write_text(original.replace("Vector2(12, -3)", "Vector2(15, -3)"))
        refreshed = self.invoke(*args, "--apply")
        self.assertEqual(refreshed["sourceIds"], result["sourceIds"])
        self.assertEqual(json.loads(path.read_text())["entities"][1]["position"], [15, -3, 0])

    def test_m2_4_reports_unmapped_source_fields(self):
        self.write()
        godot = self.root / "inventory.tscn"
        godot.write_text('''[gd_scene format=3 load_steps=2]
[ext_resource type="Texture2D" path="res://icon.png" id="1"]
metadata = "source-only"
[node name="Root" type="Node2D"]
''')
        unity = self.root / "inventory.prefab"
        unity.write_text(UNITY.replace("  m_Name: Anchor", "  m_Name: Anchor\n  m_TagString: Player")
                         .replace("  m_Father: {fileID: 0}",
                                  "  m_Father: {fileID: 0}\n  m_LocalEulerAnglesHint: {x: 0, y: 30, z: 0}"))
        unreal = self.root / "inventory.gltf"
        export = json.loads(GLTF)
        export["asset"]["generator"] = "fixture"
        export["scenes"][0]["name"] = "First"
        export["nodes"].append({"name": "Unselected"})
        unreal.write_text(json.dumps(export))
        for adapter, source, expected in (
            ("godot", godot, ("load_steps", "metadata")),
            ("unity", unity, ("m_TagString", "m_LocalEulerAnglesHint")),
            ("unreal", unreal, ("generator", "scene name", "Unselected")),
        ):
            with self.subTest(adapter=adapter):
                report = self.invoke("import", "--adapter", adapter, "--source", source.name,
                                     "--adapter-version", "1", "--scene", adapter, "--plan")
                findings = json.dumps(report["findings"])
                for marker in expected:
                    self.assertIn(marker, findings)
                self.assertTrue(all(row["location"] and row["source"] and row["action"]
                                    for row in report["findings"]))

    def test_m2_4_imports_source_metadata_and_refreshes_it(self):
        self.write()
        godot = GODOT.replace('[node name="Anchor" type="Node3D"]',
                              '[node name="Anchor" type="Node3D" groups=["interactive"]]')
        unity = UNITY.replace("  m_Name: Anchor", "  m_Name: Anchor\n  m_TagString: Interactive\n  m_Layer: 4")
        unreal = json.loads(GLTF)
        unreal["nodes"][0]["extras"] = {"category": "interactive"}
        cases = (
            ("godot", "groups.tscn", godot, {"sourceGroups": ["interactive"]},
             godot.replace('"interactive"', '"updated"'), {"sourceGroups": ["updated"]}),
            ("unity", "tags.prefab", unity, {"sourceTag": "Interactive", "sourceLayer": 4},
             unity.replace("Interactive", "Updated"), {"sourceTag": "Updated", "sourceLayer": 4}),
            ("unreal", "extras.gltf", json.dumps(unreal), {"sourceExtras": {"category": "interactive"}},
             json.dumps(dict(unreal, nodes=[dict(unreal["nodes"][0], extras={"category": "updated"}),
                                           unreal["nodes"][1]])),
             {"sourceExtras": {"category": "updated"}}),
        )
        for adapter, name, original, expected, changed, refreshed in cases:
            with self.subTest(adapter=adapter):
                source = self.root / name
                source.write_text(original)
                args = ("import", "--adapter", adapter, "--source", name,
                        "--adapter-version", "1", "--scene", adapter)
                first = self.invoke(*args, "--apply")
                path = self.root / first["scenePath"]
                properties = json.loads(path.read_text())["entities"][0]["components"]["properties"]
                self.assertEqual({key: properties[key] for key in expected}, expected)
                source.write_text(changed)
                second = self.invoke(*args, "--apply")
                self.assertEqual(second["sourceIds"], first["sourceIds"])
                properties = json.loads(path.read_text())["entities"][0]["components"]["properties"]
                self.assertEqual({key: properties[key] for key in refreshed}, refreshed)
                # Metadata edited in the project is kept and reported as a conflict.
                document = json.loads(path.read_text())
                document["entities"][0]["components"]["properties"].update(dict.fromkeys(refreshed, "mine"))
                path.write_text(json.dumps(document))
                source.write_text(original)
                self.invoke(*args, "--apply", reject="contains edits")
                self.assertEqual(json.loads(path.read_text()), document)

    def plan_source(self, adapter, name, text, reject=None):
        (self.root / name).write_text(text)
        return self.invoke("import", "--adapter", adapter, "--source", name, "--adapter-version", "1",
                           "--scene", "probe", "--plan", reject=reject)

    def test_m2_4_godot_editor_transforms_and_placement_report(self):
        self.write()
        plan = self.plan_source("godot", "placed.tscn", '''[gd_scene format=3]
[node name="Root" type="Node3D"]
transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, 10, 2, -4)
[node name="Turned" type="MeshInstance3D" parent="."]
transform = Transform3D(0, 0, 1, 0, 1, 0, -1, 0, 0, 1, 2, 3)
[node name="Logic" type="Node" parent="."]
[node name="Detached" type="Marker3D" parent="Logic"]
[node name="Flat" type="Node2D" parent="Logic"]
position = Vector2(5, 7)
''')
        entities = plan["batch"]["changes"][0]["document"]["entities"]
        self.assertEqual([entity["position"] for entity in entities],
                         [[10, 2, -4], [1, 2, 3], [0, 0, 0], [0, 0, 0], [5, 7, 0]])
        found = [(row["location"], row["source"]) for row in plan["findings"]]
        self.assertEqual([location for location, source in found if source.startswith("transform")], ["Turned"])
        self.assertEqual([location for location, source in found if "ancestors" in source],
                         ["Logic/Detached", "Logic/Flat"])
        self.assertEqual([location for location, source in found if "Y pointing down" in source], ["document"])
        self.plan_source("godot", "placed.tscn", '''[gd_scene format=3]
[node name="Root" type="Node3D"]
transform = Transform3D(1, 0, 0)
''', reject="missing position coordinate")

    def test_m2_4_report_size_is_bounded(self):
        self.write()
        text = '[gd_scene format=3]\n[node name="' + "x" * 40000 + '" type="Node"]\n' + (
            '[node name="' + "y" * 40000 + '" type="Node" parent="."]\n' + "a=1\n" * 2000)
        self.plan_source("godot", "wide.tscn", text, reject="import report exceeds 64 MiB")

    def test_m2_4_unity_object_bodies_and_axes(self):
        self.write()
        script = "--- !u!114 &50\nMonoBehaviour:\n  kind: 3\n  stripped: 1\n  fields: 2\n  m_Script:\n"
        moved = UNITY.replace("x: 3, y: 0, z: 0", "x: 3, y: 0, z: 5")
        found = [(row["location"], row["source"])
                 for row in self.plan_source("unity", "body.prefab", moved + script)["findings"]]
        for name in ("MonoBehaviour", "kind", "stripped", "fields", "m_Script"):
            self.assertIn(("50", name), found)
        self.assertIn(("document", "Left-handed coordinates"), found)
        for body in ("", "MonoBehaviour: 3\n", "MonoBehaviour:\n  a: 1\nExtra:\n  b: 2\n"):
            with self.subTest(body=body):
                self.plan_source("unity", "body.prefab", UNITY + "--- !u!114 &50\n" + body,
                                 reject="Expected one object with fields at fileID 50")

    def test_m2_4_godot_reimport_and_recover(self):
        self.write()
        manifest = self.root / "game.toml"
        manifest.write_text("# preserve this comment\n" + self.manifest)
        original_manifest = manifest.read_text()
        source = self.root / "stage.tscn"
        source.write_text(GODOT)
        args = ("import", "--adapter", "godot", "--source", source.name,
                "--adapter-version", "1", "--scene", "converted")
        plan = self.invoke(*args, "--plan")
        self.assertTrue(any("scripted\nsecond line" in issue["source"]
                            for issue in plan["findings"]))

        # Simulate an interrupted batch after creating only the new scene.
        batch_file = self.root / "batch.json"
        batch_file.write_text(json.dumps(plan["batch"]))
        report = self.invoke("plan", batch_file)
        change, = plan["batch"]["changes"]
        output = self.root / plan["scenePath"]
        output.write_text(json.dumps(change["document"], indent=2, ensure_ascii=False) + "\n")
        transactions = self.root / ".rgine" / "transactions"
        transactions.mkdir(parents=True)
        (transactions / "edit.lock").touch()
        request = dict(batch=plan["batch"], operation="interrupted-import",
                       revision=report["revision"], nextRevision=report["nextRevision"])
        pending = dict(operation=request["operation"], request=request, result=report,
                       batch=plan["batch"], originals={"game.toml": original_manifest,
                           output.name: None, "import-converted.rhai": None})
        (transactions / "pending.json").write_text(json.dumps(pending))
        self.assertEqual(self.invoke("recover")["status"], "rolledBack")
        self.assertFalse(output.exists())
        self.assertEqual(manifest.read_text(), original_manifest)

        first = self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                            "--revision", plan["revision"])
        self.assertIn("# preserve this comment\n", manifest.read_text())
        source.write_text(GODOT.replace("Vector3(3, 0, 0)", "Vector3(6, 0, 0)"))
        self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                    reject="source changed since plan")
        update = self.invoke(*args, "--apply")
        self.assertEqual(update["ids"], first["ids"])
        document = json.loads(output.read_text())
        self.assertEqual(document["entities"][1]["position"], [6, 0, 0])
        document["entities"][1]["position"] = [8, 0, 0]
        output.write_text(json.dumps(document))
        self.invoke(*args, "--apply", reject="contains edits")
        self.assertEqual(json.loads(output.read_text()), document)

    def test_m2_4_unreal_interchange(self):
        self.check_import("unreal", "scene.gltf", GLTF, "OpenDoor")

    def test_m2_4_unreal_binary_reimport(self):
        self.write()
        source = self.root / "export.glb"
        sidecar = source.with_suffix(".json")
        args = ("import", "--adapter", "unreal", "--adapter-version", "1",
                "--source", source.name, "--scene", "converted")
        document = {
            "asset": {"version": "2.0"}, "scene": 1,
            "scenes": [{"nodes": [0]}, {"nodes": [1]}],
            "nodes": [{"name": "Unselected"}, {"name": "Anchor", "children": [2]},
                      {"name": "Child", "matrix": [1, 0, 0, 0, 0, 1, 0, 0,
                                                   0, 0, 1, 0, 3, 4, 5, 1]}],
        }
        metadata = {"version": 1, "nodes": [{"node": 1, "sourceId": "anchor-01"},
                                             {"node": 2, "sourceId": "child-01"}]}

        def save_source():
            payload = json.dumps(document).encode()
            payload += b" " * (-len(payload) % 4)
            chunks = struct.pack("<I4s", len(payload), b"JSON") + payload
            source.write_bytes(struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks)
            sidecar.write_text(json.dumps(metadata))

        save_source()
        plan = self.invoke(*args, "--plan")
        first = self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                            "--revision", plan["revision"])
        self.assertEqual(set(first["sourceIds"]), {"anchor-01", "child-01"})
        path = self.root / first["scenePath"]
        self.assertEqual(json.loads(path.read_text())["entities"][1]["position"], [3, 4, 5])

        # An export may reorder the node array. Stable sidecar IDs retain identity.
        old_nodes = document["nodes"]
        document["scenes"] = [{"nodes": [2]}, {"nodes": [0]}]
        document["nodes"] = [dict(old_nodes[1], children=[1]), old_nodes[2], old_nodes[0]]
        metadata["nodes"][0]["node"] = 0
        metadata["nodes"][1]["node"] = 1
        save_source()
        self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                    reject="source changed since plan")
        updated = self.invoke(*args, "--apply")
        self.assertEqual(updated["sourceIds"], first["sourceIds"])
        good_bytes = path.read_bytes()

        # Changing just the sidecar after planning invalidates the digest.
        plan = self.invoke(*args, "--plan")
        metadata["nodes"][1]["blueprint"] = "OpenDoor"
        sidecar.write_text(json.dumps(metadata))
        self.invoke(*args, "--apply", "--source-hash", plan["sourceHash"],
                    reject="source changed since plan")
        metadata["nodes"][1]["sourceId"] = "anchor-01"
        sidecar.write_text(json.dumps(metadata))
        self.invoke(*args, "--apply", reject="duplicate sidecar sourceId")
        metadata["nodes"][1]["sourceId"] = "child-01"
        document["nodes"][1]["children"] = [0]
        save_source()
        self.invoke(*args, "--apply", reject="glTF scene root 0 is missing or has a parent")
        source.write_bytes(source.read_bytes()[:-1])
        self.invoke(*args, "--apply", reject="GLB length mismatch")
        self.assertEqual(path.read_bytes(), good_bytes)
        self.assertEqual(self.invoke("validate")["scenes"], 2)
