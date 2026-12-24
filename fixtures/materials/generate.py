#!/usr/bin/env python3
"""Regenerate the fixture's sheet, two units wide and four high, that faces +Z."""
from pathlib import Path
import struct

corners = [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)]
data = b"RGM2" + b"".join(
    struct.pack("<8f", x, y * 2, 0, 1, 1, 1, (x + 1) / 2, (1 - y) / 2) for x, y in corners)
Path(__file__).with_name("sheet.rgm").write_bytes(data)
