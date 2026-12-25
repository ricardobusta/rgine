"""Closed race lines and their small maps, for Pine Circuit and Ridge Rush."""
import math

from pixels import CREAM, NIGHT, mix

CARS = (("e8443c", "fa863b"), ("3f7ae0", "c8ccdc"), ("f0b83a", "8a5ac8"), ("3fae5a", "e8e0d0"))


def curve(points, step, soften=0):
    """A smooth closed line through `points`, sampled about every `step` units.
    Each pass of `soften` rounds the corners a little more."""
    n, dense = len(points), []
    for i in range(n):
        p, q, r, s = (points[(i + k) % n] for k in (-1, 0, 1, 2))
        for k in range(60):
            t = k / 60
            dense.append(tuple(.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - a - 3 * c + d) * t ** 3)
                               for a, b, c, d in zip(p, q, r, s)))
    out = spread(dense, step)
    for _ in range(soften):
        out = [tuple((a + 2 * b + c) / 4 for a, b, c in zip(p, q, r)) for p, q, r in zip(out[-1:] + out, out, out[1:] + out[:1])]
    return spread(out, step)


def spread(dense, step):
    lengths = [0]
    for a, b in zip(dense, dense[1:] + dense[:1]):
        lengths.append(lengths[-1] + math.dist(a[:2], b[:2]))
    count = round(lengths[-1] / step)
    out, at = [], 0
    for k in range(count):
        want = lengths[-1] * k / count
        while lengths[at + 1] < want:
            at += 1
        t = (want - lengths[at]) / (lengths[at + 1] - lengths[at])
        a, b = dense[at], dense[(at + 1) % len(dense)]
        out.append(tuple(u + (v - u) * t for u, v in zip(a, b)))
    return out


def turning(line, reach=3):
    """How sharply the line turns at each point, in radians per unit. Right is positive."""
    n, out = len(line), []
    for i in range(n):
        a, b, c = line[i - reach], line[i], line[(i + reach) % n]
        first, second = math.atan2(b[1] - a[1], b[0] - a[0]), math.atan2(c[1] - b[1], c[0] - b[0])
        bend = (second - first + math.pi) % math.tau - math.pi
        out.append(bend / math.dist(a[:2], b[:2]))
    return out


def gap(line, apart):
    """The smallest distance between two parts of the line that are `apart` samples away."""
    n = len(line)
    return min(math.dist(line[i][:2], line[j][:2]) for i in range(n) for j in range(i + apart, n) if n - j + i >= apart)


def overlay(sheet, x0, y0, lines, tones):
    """Dots for the cars, four start lights, and one map of 72 x 64 for each line in 0..64 x 0..56."""
    for i, (color, _) in enumerate(CARS):
        sheet.area(x0 + 48 + i * 8, y0, 8, 8)
        sheet.rect(1, 1, 5, 5, NIGHT)
        sheet.rect(2, 2, 3, 3, color)
    for i in range(4):
        sheet.area(x0 + 96 + i * 64, y0, 64, 24)
        sheet.rect(0, 0, 64, 24, NIGHT)
        sheet.rect(2, 2, 60, 20, "3a3654")
        for k in range(3):
            lit = i == 3 or k <= i
            sheet.oval(13 + k * 19, 11, 7, 7, NIGHT)
            sheet.oval(13 + k * 19, 11, 6, 6, "5af07a" if i == 3 else "ff5a4a" if lit else "201c38")
            if lit:
                sheet.oval(11 + k * 19, 9, 1, 1, CREAM)
    for i, line in enumerate(lines):
        sheet.area(x0 + i * 72, y0 + 32, 72, 64)
        sheet.rect(1, 0, 70, 64, NIGHT)
        sheet.rect(0, 1, 72, 62, NIGHT)
        sheet.rect(1, 1, 70, 62, mix(tones[i], NIGHT, .55))
        for r, tint in ((2, NIGHT), (1, "f4f0ff")):
            for x, y in line:
                sheet.rect(5 + round(x) - r, 5 + round(y) - r, r * 2, r * 2, tint)
