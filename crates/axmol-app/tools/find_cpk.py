#!/usr/bin/env python3
"""Hunt for PyMOL's element/CPK colour palette inside _cmd.so.

PyMOL stores colours as three floats in 0..1. This scans the module for runs of
float triples that look like a colour table (all in 0..1, plausible RGB), and
additionally searches for a handful of canonical CPK triples written as literal
float bytes. A hit list is a lead, not proof: the same bytes can occur by chance.
"""
import struct
import sys

BIN = ("/Volumes/albert_xin/Applications/Open-Source-PyMOL.app"
       "/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so")

data = open(BIN, "rb").read()
print("module size", len(data))


def pack3(vals):
    return b"".join(struct.pack("<f", v) for v in vals)


CANON = {
    "C grey  .75 .75 .75": (0.75, 0.75, 0.75),
    "N blue  .20 .20 .85": (0.20, 0.20, 0.85),
    "N blue  .12 .12 .78": (0.12, 0.12, 0.78),
    "O red   .85 .20 .20": (0.85, 0.20, 0.20),
    "O red   .78 .08 .08": (0.78, 0.08, 0.08),
    "S yellow .75 .75 .20": (0.75, 0.75, 0.20),
    "S yellow .90 .78 .12": (0.90, 0.78, 0.12),
    "H white 1.0 1.0 1.0": (1.0, 1.0, 1.0),
    "P orange .90 .45 .05": (0.90, 0.45, 0.05),
}

print("\n== canonical CPK triples, exact bytes ==")
for name, tri in CANON.items():
    pat = pack3(tri)
    hits = []
    i = data.find(pat)
    while i != -1 and len(hits) < 8:
        hits.append(i)
        i = data.find(pat, i + 1)
    print(f"{name:22s} {len(hits):2d}  {['0x%x' % h for h in hits]}")

# A CPK table would be many consecutive triples all inside 0..1 with one channel
# dominant. Scan 4-byte-aligned positions for runs of >= 12 such triples.
print("\n== runs of >=12 plausible RGB float triples ==")
n = len(data)
pos = 0
runs = []
while pos + 12 <= n:
    count = 0
    q = pos
    while q + 12 <= n:
        vals = struct.unpack_from("<3f", data, q)
        if all(0.0 <= v <= 1.0 for v in vals) and max(vals) > 0.05:
            count += 1
            q += 12
        else:
            break
    if count >= 12:
        runs.append((pos, count))
        pos = q
    else:
        pos += 4

print(f"{len(runs)} candidate runs")
for off, count in runs[:25]:
    sample = struct.unpack_from("<%df" % (min(count, 5) * 3), data, off)
    print(f"  file 0x{off:x}  {count:3d} triples  first: "
          + " ".join(f"{v:.3f}" for v in sample[:9]))
