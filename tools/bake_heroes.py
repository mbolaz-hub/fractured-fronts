"""Bake depth sprites: blender -b -P tools/bake_heroes.py -- <source folder>."""
from pathlib import Path
from math import cos, sin, tau, ceil, floor, radians
import struct
import sys
import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path(sys.argv[-1])
DIRECTIONS = 16
DENSITY = 45
WALK_FRAMES = range(1, 31)  # Frame 31 closes the loop with frame 1.
STAB_FRAMES = range(1, 37)


def srgb(value):
    s = 12.92*value if value <= .0031308 else 1.055*value**(1/2.4)-.055
    return round(255*max(0., min(1., s)))


def frame(tree, vertices, colors, overhead, angle):
    # Convert camera axes and the game's directional light to model space.
    c, s = cos(angle), sin(angle)
    def local(x, y, z):
        return Vector((c*x+s*y, -s*x+c*y, z))
    if overhead:
        right, down, front = local(1,0,0), local(0,1,0), local(0,0,1)
    else:
        cx, sx, el, ce = .9510565, .309017, .6691306, .7431448
        right = local(cx,sx,0)
        down = local(-sx*el,cx*el,-ce)
        front = local(-sx*ce,cx*ce,el)
    light = local(.31,-.54,.78)
    xs = [v.dot(right)*DENSITY for v in vertices]
    ys = [v.dot(down)*DENSITY for v in vertices]
    left, top = floor(min(xs)), floor(min(ys))
    w, h = ceil(max(xs))-left, ceil(max(ys))-top
    origin = front*(max(v.dot(front) for v in vertices)+1)
    cast = tree.ray_cast
    ray = -front
    step = right/DENSITY
    pixels = bytearray(w*h*4)
    shaded = {}
    for y in range(h):
        p = origin + down*((top+y+.5)/DENSITY) + right*((left+.5)/DENSITY)
        for x in range(w):
            hit, normal, index, _ = cast(p,ray)
            if index is not None:
                if index not in shaded:
                    k = .85 + .27*light.dot(normal)
                    shaded[index] = bytes(min(255,int(v*k)) for v in reversed(colors[index]))
                i = (y*w+x)*4
                pixels[i:i+3] = shaded[index]
                depth = round(hit.dot(front)*2)+81
                if not 1 <= depth <= 255:
                    raise ValueError("Hero exceeds the sprite depth range")
                pixels[i+3] = depth
            p += step
    return struct.pack("<hhHH",left,top,w,h)+bytes(pixels)


def bake(walk_source, stab_source, frames_out):
    for source, clip in ((walk_source, WALK_FRAMES), (stab_source, STAB_FRAMES)):
        bpy.ops.wm.open_mainfile(filepath=str(source))
        body = bpy.data.objects["Soldier_Body"]
        for pose in clip:
            bpy.context.scene.frame_set(pose)
            deps = bpy.context.evaluated_depsgraph_get()
            evaluated = body.evaluated_get(deps)
            mesh = evaluated.to_mesh()
            vertices = [evaluated.matrix_world @ v.co for v in mesh.vertices]
            mesh.calc_loop_triangles()
            triangles = [tuple(t.vertices) for t in mesh.loop_triangles]
            palette = [tuple(map(srgb, m.diffuse_color[:3])) for m in mesh.materials]
            colors = [palette[t.material_index] for t in mesh.loop_triangles]
            tree = BVHTree.FromPolygons(vertices, triangles, all_triangles=True)
            evaluated.to_mesh_clear()
            for overhead in (False, True):
                # Soldier faces Blender -Y. Game heading zero points along +X.
                for d in range(DIRECTIONS):
                    frames_out.append(frame(tree, vertices, colors, overhead, tau * d / DIRECTIONS + tau / 4))


hero_dir = ROOT / "assets" / "heroes"
for variant in ("Blue", "Red"):
    frames_out = []
    bake(SOURCE / "soldier_walk.blend", SOURCE / "soldier_stab.blend", frames_out)
    offsets = []
    offset = 0
    for f in frames_out:
        offsets.append(offset)
        offset += len(f)
    dest = hero_dir / (variant.lower() + ".sprites")
    dest.write_bytes(b"FFS2" + struct.pack("<" + "I"*len(offsets), *offsets) + b"".join(frames_out))
    print(variant, len(frames_out), "frames", dest.stat().st_size, "bytes", flush=True)
