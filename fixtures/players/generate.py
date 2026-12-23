"""Generate the original square mesh of both players."""
from pathlib import Path
import struct

points = [(-.4,-.4),(.4,-.4),(.4,.4),(-.4,-.4),(.4,.4),(-.4,.4)]
Path(__file__).resolve().with_name("box.rgm").write_bytes(
    b"RGM1" + b"".join(struct.pack("<6f", x, y, 0, .85, .45, .1) for x, y in points)
)
