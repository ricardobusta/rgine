"""Generate the original mesh used by the outline probe."""
from pathlib import Path
import struct

corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
(Path(__file__).resolve().parent / "panel.rgm").write_bytes(
    b"RGM1" + b"".join(struct.pack("<6f", x, y, 0, .5, 0, 0) for x, y in corners)
)
