#!/usr/bin/env python3
"""Find PyMOL's per-element colour table inside the _cmd Mach-O module.

Strategy: PyMOL's default (CPK-style) element colours are stored as float RGB
triples.  Search every mapped section for a float triple matching the documented
colour of a "reference" element (nitrogen 0.19/0.31/0.97, oxygen 0.94/0.16/0.16),
print the surrounding float array, and decode it as an indexed colour table.

usage: python3 tools/find_colors.py [binary]
"""
import re
import struct
import subprocess
import sys

BIN = sys.argv[1] if len(sys.argv) > 1 else (
    "/Volumes/albert_xin/Applications/Open-Source-PyMOL.app"
    "/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so")

data = open(BIN, "rb").read()
sections = []
hdr = struct.unpack_from("<8I", data, 0)
off = 32
for _ in range(hdr[4]):
    cmd, cmdsize = struct.unpack_from("<2I", data, off)
    if cmd == 0x19:
        vmaddr, vmsize, fileoff, filesize = struct.unpack_from("<4Q", data, off + 24)
        n = struct.unpack_from("<I", data, off + 64)[0]
        so = off + 72
        for _s in range(n):
            sn = data[so:so + 16].split(b"\0")[0].decode()
            sg = data[so + 16:so + 32].split(b"\0")[0].decode()
            addr, size = struct.unpack_from("<2Q", data, so + 32)
            foff = struct.unpack_from("<I", data, so + 48)[0]
            sections.append((addr, size, foff, sg + "," + sn))
            so += 80
    off += cmdsize


def rd(a, n):
    for A, S, F, NM in sections:
        if A <= a < A + S:
            return data[F + (a - A):F + (a - A) + n]
    return None


def cstr(a):
    b = rd(a, 80)
    return b.split(b"\0")[0].decode("latin-1") if b else None


# ElementTable (stride 0x18: name*, sym*, float vdw, float mass)
out = subprocess.run(["objdump", "-t", BIN], capture_output=True, text=True).stdout
base = None
for line in out.splitlines():
    p = line.split()
    if len(p) >= 2 and re.fullmatch(r"[0-9a-f]{8,16}", p[0]) and p[-1] == "_ElementTable":
        base = int(p[0], 16)
if base is None:
    base = 0x414310

els = []
for i in range(130):
    b = rd(base + i * 0x18, 0x18)
    if not b:
        break
    p1, p2 = struct.unpack_from("<2Q", b, 0)
    if not (0x300000 < p1 < 0x600000 and 0x300000 < p2 < 0x600000):
        break
    nm, sy = cstr(p1), cstr(p2)
    vdw, mass = struct.unpack_from("<2f", b, 0x10)
    els.append((i, sy, nm, vdw, mass))

print(f"# ElementTable @{base:#x}: {len(els)} entries")

# Where does the element table hold colours?  PyMOL's Name.cpp has a separate
# array; look for float triples whose values equal documented CPK colours.
targets = {
    "nitrogen": (0.19, 0.31, 0.97),
    "oxygen": (0.94, 0.16, 0.16),
    "sulfur": (0.94, 0.78, 0.14),
    "carbon": (0.56, 0.56, 0.56),
}


def find_triples(rgb, tol=0.02):
    pat = struct.pack("<3f", *rgb)
    hits = []
    for A, S, F, NM in sections:
        if F == 0:
            continue
        blob = data[F:F + S]
        start = 0
        while True:
            k = blob.find(pat, start)
            if k < 0:
                break
            hits.append((A + k, NM))
            start = k + 1
    return hits


for nm, rgb in targets.items():
    hits = find_triples(rgb)
    print(f"\n# triple {nm} {rgb}: {len(hits)} exact hits")
    for addr, sec in hits[:8]:
        b = rd(addr - 0x18, 0x60)
        vals = [round(struct.unpack_from("<f", b, o)[0], 4) for o in range(0, len(b), 4)]
        print(f"  {addr:#x} in {sec}: floats {vals}")
