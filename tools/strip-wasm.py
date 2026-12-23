#!/usr/bin/env python3
"""Copy a WebAssembly module without its function names and debug sections."""
from pathlib import Path
import sys

CODE = 10


def read_size(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        at += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if byte < 0x80:
            return value, at


def strip(data):
    assert data[:4] == b"\0asm", "expected a WebAssembly module"
    kept, at, code = bytearray(data[:8]), 8, None
    while at < len(data):
        start, kind = at, data[at]
        size, body = read_size(data, at + 1)
        at = body + size
        if kind == 0:
            length, name = read_size(data, body)
            name = data[name:name + length].decode()
            if name == "name" or name.startswith((".debug", "external_debug_info", "sourceMappingURL")):
                # A browser reports byte offsets, so the code must stay in place.
                assert code is not None, f"section {name} precedes the code"
                continue
        if kind == CODE:
            code = start
        kept += data[start:at]
    return bytes(kept)


if __name__ == "__main__":
    source, output = map(Path, sys.argv[1:])
    output.write_bytes(strip(source.read_bytes()))
