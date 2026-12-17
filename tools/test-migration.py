"""Standalone text import contracts. No source editor or game installation required."""
import unittest
from unity_prefab import instances, parse, translation

TEXT = """%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!4 &-12 stripped
Transform:
  m_GameObject: {fileID: 35}
--- !u!1 &35
GameObject:
  m_Name: Anchor
--- !u!1001 &8000000000000000123
PrefabInstance:
  m_SourcePrefab: {fileID: 100100000, guid: e0123456789abcdef0123456789abcde, type: 3}
  m_Modification:
    m_TransformParent: {fileID: -12}
    m_Modifications:
    - target: {fileID: 17}
      propertyPath: m_LocalPosition.x
      value: -2.125
    - target: {fileID: 17}
      propertyPath: m_LocalPosition.z
      value: 3
    - target: {fileID: 17}
      propertyPath: m_Material
      value:
      objectReference: {fileID: 88, guid: abcdefabcdefabcdefabcdefabcdefab}
    - target: {fileID: 23}
      propertyPath: m_Material
      value:
      objectReference: {fileID: 91, guid: abcdefabcdefabcdefabcdefabcdefab}
--- !u!114 &7
MonoBehaviour:
  customState: {counter: 46}
"""


class TextPrefab(unittest.TestCase):
    def test_stable_ids_hierarchy_and_unknown_component_data(self):
        objects = parse(TEXT)
        self.assertEqual(objects, parse(TEXT.replace("\n", "\r\n")))
        self.assertEqual(set(objects), {-12, 35, 8000000000000000123, 7})
        self.assertTrue(objects[-12]["stripped"])
        self.assertEqual(objects[objects[-12]["m_GameObject"]["fileID"]]["m_Name"], "Anchor")
        self.assertEqual(objects[7]["customState"], {"counter": 46})
        [(key, instance)] = instances(objects)
        self.assertEqual(key, 8000000000000000123)
        self.assertEqual(instance["parent"], -12)
        self.assertEqual(instance["guid"], "e0123456789abcdef0123456789abcde")
        self.assertEqual(translation(instance["properties"]), [-2.125, 0., 3.])

    def test_same_property_on_two_targets_preserves_both_references(self):
        [(_, obj)] = instances(parse(TEXT))
        bindings = [(change["target"]["fileID"], change["objectReference"]["fileID"])
                    for change in obj["overrides"] if change["propertyPath"] == "m_Material"]
        self.assertEqual(bindings, [(17, 88), (23, 91)])

    def test_invalid_inputs_are_rejected(self):
        for text, reason in [("no objects", "Expected a text"),
                             (TEXT.replace("&35", "&-12"), "Duplicate fileID -12")]:
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                parse(text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
