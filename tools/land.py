"""Convertit les terres émergées de Natural Earth (domaine public, paquet npm world-atlas)
en un petit fichier binaire lu par `globe.rs`.

    python3 tools/land.py land-110m.json crates/motion-core/assets/land.bin
"""
import json, struct, sys

topo = json.load(open(sys.argv[1]))
(sx, sy), (tx, ty) = topo["transform"]["scale"], topo["transform"]["translate"]
arcs = []
for arc in topo["arcs"]:
    x = y = 0
    pts = []
    for dx, dy in arc:
        x += dx
        y += dy
        pts.append((x * sx + tx, y * sy + ty))
    arcs.append(pts)

def ring(ids):
    out = []
    for i in ids:
        pts = arcs[i] if i >= 0 else arcs[~i][::-1]
        out += pts if not out else pts[1:]
    return out

rings = []
for g in topo["objects"]["land"]["geometries"]:
    polys = g["arcs"] if g["type"] == "MultiPolygon" else [g["arcs"]]
    rings += [ring(r) for p in polys for r in p]

with open(sys.argv[2], "wb") as f:
    f.write(struct.pack("<H", len(rings)))
    for r in rings:
        f.write(struct.pack("<H", len(r)))
        for lon, lat in r:
            f.write(struct.pack("<hh", round(lon * 100), round(lat * 100)))
print(len(rings), "contours,", sum(map(len, rings)), "points")
