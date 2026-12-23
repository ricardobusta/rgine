"""Generate original geometry and weights for the skinning probe."""
import json
from pathlib import Path
import struct

root = Path(__file__).resolve().parent
# A fixed red base and a blue strip with blended influences in the middle.
points = [(-.75,.1),(-.35,.1),(-.35,.45),(-.75,.45),(-.75,1.15),(-.35,1.15)]
triangles = [(0,1,2),(0,2,3),(3,2,5),(3,5,4)]
vertices = bytearray(b"RGM1")
weights = []
for face, triangle in enumerate(triangles):
    for index in triangle:
        x,y = points[index]
        color = (.85,.10,.035) if face < 2 else (.04,.48,.9)
        vertices.extend(struct.pack("<6f",x,y,0,*color))
        influences = {"root":1} if face < 2 else (
            {"root":.5,"tip":.5} if index in (2,3) else {"tip":1})
        weights.append([dict(joint=joint,weight=weight) for joint,weight in influences.items()])
scene = dict(version=1,id="stage",script="stage.rhai",fixed_camera=True,spawn=[0,.25,3],
    entities=[dict(id="flag",position=[0,0,0],movable=True,components={"asset":"flag"},
                   skin={"skeleton":"flag","weights":weights})],
    skeletons={"flag":{"joints":[{"id":"tip","parent":"root","translation":[0,.45,0]},{"id":"root"}],
               "clip":{"duration_ticks":60,"loop":True,"tracks":[
                   {"joint":"tip","translation":[[0,[0,.45,0]],[30,[1,.45,0]],[60,[0,.45,0]]]}]},
               "clips":{"lean":{"duration_ticks":10,"tracks":[
                   {"joint":"tip","translation":[[0,[0,.45,0]],[10,[-1,.45,0]]]}]}}}})
(root / "stage.json").write_text(json.dumps(scene, indent=2) + "\n")
(root / "flag.rgm").write_bytes(vertices)
