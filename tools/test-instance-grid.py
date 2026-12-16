from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

project = Path("samples/instance-grid")
with tempfile.TemporaryDirectory(prefix="rgine-instance-grid-") as temporary:
    generated = Path(temporary)
    for name in ("generate_mesh.py", "generate_scene.py"):
        shutil.copy2(project / name, generated / name)
    for name in ("generate_mesh.py", "generate_scene.py"):
        subprocess.run([sys.executable, name], cwd=generated, check=True)
    for name in ("marker.rgm", "field.json"):
        if (generated / name).read_bytes() != (project / name).read_bytes():
            raise SystemExit(f"{name} is stale; regenerate it from the sample sources")
print("instance-grid generated scene and mesh match their deterministic sources")
