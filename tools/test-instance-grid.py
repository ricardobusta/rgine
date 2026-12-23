from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sample = Path("samples/gallery/game/instance-grid")
outputs = ("assets/models/marker.rgm", "scenes/field.json")
with tempfile.TemporaryDirectory(prefix="rgine-instance-grid-") as temporary:
    # The generators write into the sample folder that contains them.
    generated = Path(temporary)
    (generated / "source").mkdir()
    for output in outputs:
        (generated / output).parent.mkdir(parents=True)
    for name in ("generate_mesh.py", "generate_scene.py"):
        shutil.copy2(sample / "source" / name, generated / "source" / name)
        subprocess.run([sys.executable, generated / "source" / name], check=True)
    for output in outputs:
        if (generated / output).read_bytes() != (sample / output).read_bytes():
            raise SystemExit(f"{output} is stale; regenerate it from the sample sources")
print("instance-grid generated scene and mesh match their deterministic sources")
