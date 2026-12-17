"""Generate the two original meshes used by the distance selection probe."""
from pathlib import Path
import struct

root = Path(__file__).resolve().parent
for name, points, rgb in [
    ("detail", [(-1,-1),(1,-1),(1,1),(-1,-1),(1,1),(-1,1)], (.9,.06,.04)),
    ("coarse", [(-1,-1),(1,-1),(0,1)], (.04,.9,.06)),
]:
    (root / (name + ".rgm")).write_bytes(
        b"RGM1" + b"".join(struct.pack("<6f", x, y, 0, *rgb) for x, y in points)
    )
