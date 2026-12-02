"""Run with blender -b -P tools/bake_maps.py -- <folder containing the two .blend scenes>."""
from pathlib import Path
import math
import struct
import sys

import bpy

ROOT = Path(__file__).resolve().parents[1]
COLS, ROWS, CELL = 160, 96, 32
source = Path(sys.argv[sys.argv.index("--") + 1])
destination = ROOT / "assets" / "maps"
destination.mkdir(exist_ok=True)


def color(obj, face):
    name = obj.material_slots[face.material_index].material
    def srgb(channel):
        value = 12.92 * channel if channel <= 0.0031308 else 1.055 * channel ** (1 / 2.4) - 0.055
        return round(255 * max(0, min(1, value)))
    return bytes(srgb(c) for c in name.diffuse_color[:3])


def points(obj, face):
    for i in reversed(face.vertices):
        x, y, z = obj.matrix_world @ obj.data.vertices[i].co
        yield (100*x, -100*y, 100*z)


for arena in ("West", "East"):
    bpy.ops.wm.open_mainfile(filepath=str(source / f"Fractured Front - {arena}.blend"))
    objects = bpy.context.scene.objects
    floor = bytearray(3 * COLS * ROWS)
    obj = objects["Floor"]
    for face in obj.data.polygons:
        vertices = list(points(obj, face))
        x = sum(v[0] for v in vertices) / len(vertices)
        y = sum(v[1] for v in vertices) / len(vertices)
        col, row = math.floor(x / CELL), math.floor(y / CELL)
        assert 0 <= col < COLS and 0 <= row < ROWS
        assert all(abs((vx / CELL) - round(vx / CELL)) < 0.001 and
                   abs((vy / CELL) - round(vy / CELL)) < 0.001 for vx, vy, _ in vertices)
        assert max(v[0] for v in vertices)-min(v[0] for v in vertices) < CELL + .01
        assert max(v[1] for v in vertices)-min(v[1] for v in vertices) < CELL + .01
        i = 3 * (row * COLS + col)
        rgb = color(obj, face)
        assert rgb != bytes(3) and floor[i:i+3] == bytes(3)
        floor[i:i+3] = rgb[::-1]
    # Top-down 24-bit Windows bitmap. Black pixels mark unwalkable floor.
    dib = struct.pack("<IiiHHIIiiII", 40, COLS, -ROWS, 1, 24, 0, len(floor), 0, 0, 0, 0)
    header = struct.pack("<2sIHHI", b"BM", 54+len(floor), 0, 0, 54)
    (destination / f"{arena.lower()}.bmp").write_bytes(header + dib + floor)
    details = bytearray()
    for group in ("Backdrop", "Joints", "Walls", "Landmarks"):
        obj = objects[group]
        for face in obj.data.polygons:
            vertices = list(points(obj, face))
            assert len(vertices) in (3, 4)
            details.extend(bytes([len(vertices)]) + color(obj, face))
            for v in vertices:
                details.extend(struct.pack("<fff", *v))
    (destination / f"{arena.lower()}.mesh").write_bytes(details)
    print(arena, len(objects["Floor"].data.polygons), "walkable pixels")
