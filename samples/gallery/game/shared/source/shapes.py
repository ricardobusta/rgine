"""Build small vertex-colour meshes for the samples with the standard library."""
import math
from pathlib import Path
import struct

GAME = Path(__file__).resolve().parents[2]


def linear(code):
    return tuple(((v / 255 + .055) / 1.055) ** 2.4 if v > 10 else v / 255 / 12.92
                 for v in bytes.fromhex(code))


def shade(color, amount):
    return tuple(min(1, channel * amount) for channel in color)


class Mesh:
    folder = "assets/models"

    """Triangles with Y up. Models face negative Z and stand on Y = 0."""

    def __init__(self):
        self.vertices = []

    def face(self, points, color, center=None):
        """A flat polygon. It faces away from `center`."""
        a, b, c = points[:3]
        u, v = ([q[i] - a[i] for i in range(3)] for q in (b, c))
        normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        if center and sum(n * (p - q) for n, p, q in zip(normal, a, center)) < 0:
            points = points[::-1]
        for i in range(1, len(points) - 1):
            self.vertices += [(points[0], color), (points[i], color), (points[i + 1], color)]

    def loft(self, rings, color, caps=(True, True)):
        """Join rings of points from bottom to top. `color` can be one per band."""
        count = len(rings[0])
        colors = color if isinstance(color, list) else [color] * (len(rings) - 1)
        for low, high, tint in zip(rings, rings[1:], colors):
            both = low + high
            center = [sum(p[i] for p in both) / len(both) for i in range(3)]
            for i in range(count):
                j = (i + 1) % count
                quad = [low[i], low[j], high[j], high[i]]
                # Rings that shrink to a point leave triangles.
                quad = [p for k, p in enumerate(quad) if math.dist(p, quad[k - 1]) > 1e-6]
                if len(quad) > 2:
                    self.face(quad, tint, center)
        inside = [sum(p[i] for ring in rings for p in ring) / count / len(rings) for i in range(3)]
        for cap, ring, tint in zip(caps, (rings[0], rings[-1]), (colors[0], colors[-1])):
            if cap and math.dist(ring[0], ring[1]) > 1e-6:
                self.face(ring, tint, inside)
        return self

    def box(self, x, y, z, w, h, d, color, top=None):
        """`y` is the bottom."""
        color = linear(color) if isinstance(color, str) else color
        top = linear(top) if isinstance(top, str) else top or shade(color, 1.15)
        ring = [(x + a * w / 2, z + b * d / 2) for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
        low, high = [(a, y, b) for a, b in ring], [(a, y + h, b) for a, b in ring]
        self.loft([low, high], color, (True, False))
        self.face(high, top, (x, y, z))
        return self

    def round(self, x, y, z, profile, color, sides=10, squash=1):
        """A solid of revolution. `profile` lists (height, radius) from the bottom."""
        if isinstance(color, str):
            color = linear(color)
        elif isinstance(color, list):
            color = [linear(tint) for tint in color]
        rings = [[(x + r * math.cos(i * math.tau / sides), y + h,
                   z + r * squash * math.sin(i * math.tau / sides)) for i in range(sides)]
                 for h, r in profile]
        return self.loft(rings, color)

    def ball(self, x, y, z, w, h, d, color, sides=10, bands=6):
        """`y` is the centre. Sizes are radii."""
        profile = [(-h * math.cos(i * math.pi / bands), w * math.sin(i * math.pi / bands))
                   for i in range(bands + 1)]
        return self.round(x, y, z, profile, color, sides, d / w)

    def turned(self, pivot, x=0., y=0., z=0.):
        """Rotate everything so far around `pivot`, in degrees."""
        def spin(p):
            p = [a - b for a, b in zip(p, pivot)]
            for angle, (i, j) in ((x, (1, 2)), (y, (2, 0)), (z, (0, 1))):
                s, c = math.sin(math.radians(angle)), math.cos(math.radians(angle))
                p[i], p[j] = p[i] * c - p[j] * s, p[i] * s + p[j] * c
            return tuple(a + b for a, b in zip(p, pivot))
        self.vertices = [(spin(p), color) for p, color in self.vertices]
        return self

    def moved(self, x=0., y=0., z=0., scale=(1, 1, 1)):
        self.vertices = [((p[0] * scale[0] + x, p[1] * scale[1] + y, p[2] * scale[2] + z), color)
                         for p, color in self.vertices]
        return self

    def add(self, *others):
        for other in others:
            self.vertices += other.vertices
        return self

    def save(self, sample, name):
        path = GAME / sample / self.folder / (name + ".rgm")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"RGM1" + b"".join(
            struct.pack("<6f", *point, *color) for point, color in self.vertices))
        return len(self.vertices) // 3
