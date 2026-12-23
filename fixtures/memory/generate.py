"""Generate the original textures, mesh and sound of the memory rooms."""
from pathlib import Path
import math
import struct
import zlib

root = Path(__file__).resolve().parent


def png(name, size, rgb):
    """A checkerboard with a gradient, so each room is easy to tell apart."""
    rows = bytearray()
    for y in range(size):
        rows.append(0)
        for x in range(size):
            shade = (0.6 if (x // 8 + y // 8) % 2 else 1.0) * (0.5 + 0.5 * y / size)
            rows += bytes(int(channel * shade) for channel in rgb)
    chunk = lambda kind, data: (struct.pack(">I", len(data)) + kind + data
                                + struct.pack(">I", zlib.crc32(kind + data)))
    header = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    (root / name).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                              + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b""))


png("north.png", 64, (90, 150, 230))
png("south.png", 64, (230, 120, 80))
png("vault.png", 128, (120, 200, 120))
png("banner.png", 32, (220, 200, 90))
png("map.png", 64, (200, 180, 220))

points = []
for side in range(8):
    a, b = (math.tau * (side + step) / 8 for step in (0, 1))
    corners = [(0.4 * math.cos(t), y, 0.4 * math.sin(t), t / math.tau, y / 2)
               for t, y in ((a, 0), (b, 0), (b, 2), (a, 2))]
    points += [corners[i] for i in (0, 2, 1, 0, 3, 2)]
(root / "column.rgm").write_bytes(
    b"RGM2" + b"".join(struct.pack("<8f", x, y, z, .8, .8, .8, u, v) for x, y, z, u, v in points)
)

samples = [round(9000 * math.sin(i * math.tau * 660 / 8000) * (1 - i / 1200)) for i in range(1200)]
data = struct.pack(f"<{len(samples)}h", *samples)
(root / "chime.wav").write_bytes(
    b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 8000, 16000, 2, 16)
    + b"data" + struct.pack("<I", len(data)) + data
)
