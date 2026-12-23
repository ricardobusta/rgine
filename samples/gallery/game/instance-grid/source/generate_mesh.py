"""Build the small, original RGM1 mesh used by the instancing workload."""
from pathlib import Path
import struct

SAMPLE = Path(__file__).resolve().parents[1]
vertices = bytearray(b"RGM1")


def triangle(a, b, c, color):
    for point in (a, b, c):
        vertices.extend(struct.pack("<6f", *point, *color))


def box(width, height, depth):
    faces = [
        ((0, 0, -1), (1, 0, 0), (0, 1, 0), 0.70),
        ((0, 0, 1), (-1, 0, 0), (0, 1, 0), 1.00),
        ((-1, 0, 0), (0, 0, 1), (0, 1, 0), 0.76),
        ((1, 0, 0), (0, 0, -1), (0, 1, 0), 0.88),
        ((0, -1, 0), (1, 0, 0), (0, 0, 1), 0.50),
        ((0, 1, 0), (1, 0, 0), (0, 0, -1), 1.15),
    ]
    for normal, u, v, shade in faces:
        corners = []
        for x, y in [(-1, -1), (1, -1), (1, 1), (-1, 1)]:
            corners.append(tuple(
                normal[i] * (width, height, depth)[i] * 0.5
                + u[i] * x * (width, height, depth)[i] * 0.5
                + v[i] * y * (width, height, depth)[i] * 0.5
                for i in range(3)
            ))
        color = (0.12 * shade, 0.62 * shade, 0.38 * shade)
        triangle(corners[0], corners[1], corners[2], color)
        triangle(corners[0], corners[2], corners[3], color)


box(0.62, 1.1, 0.62)
(SAMPLE / "assets/models/marker.rgm").write_bytes(vertices)
