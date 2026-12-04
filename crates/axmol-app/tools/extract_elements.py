#!/usr/bin/env python3
"""Dump PyMOL's ElementTable (symbol, name, vdW radius, mass) from _cmd.so.

Observed in this build (arm64 Mach-O): the local symbol `_ElementTable` resolves
to a file-mapped __DATA_CONST,__const array of 0x18-byte records:

    rec+0x00  char *  element name  ("carbon")
    rec+0x08  char *  symbol        ("C")
    rec+0x10  float   van der Waals radius  (1.70 for C)
    rec+0x14  float   atomic mass           (12.0107 for C)

The first record is the internal "lonepair" pseudo-element, so record index is
the atomic number + 1.  Nothing is executed; this only parses the file.

usage: python3 tools/extract_elements.py [binary] > tools/elements.tsv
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
    if cmd == 0x19:                                       # LC_SEGMENT_64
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
        if A <= a < A + S and F:
            return data[F + (a - A):F + (a - A) + n]
    return None


def cstr(a):
    b = rd(a, 80)
    if not b:
        return None
    s = b.split(b"\0")[0].decode("latin-1")
    return s if s and all(32 <= ord(c) < 127 for c in s) else None


base = None
out = subprocess.run(["objdump", "-t", BIN], capture_output=True, text=True).stdout
for line in out.splitlines():
    p = line.split()
    if len(p) >= 2 and p[-1] == "_ElementTable" and re.fullmatch(r"[0-9a-f]{6,16}", p[0]):
        base = int(p[0], 16)
if base is None:
    base = 0x414310
print(f"# _ElementTable base {base:#x} stride 0x18", file=sys.stderr)

print("z\tsymbol\tname\tvdw\tmass\trow_addr")
count = 0
for i in range(200):
    b = rd(base + i * 0x18, 0x18)
    if not b:
        break
    p1, p2 = struct.unpack_from("<2Q", b, 0)
    if not (0x300000 < p1 < 0x600000 and 0x300000 < p2 < 0x600000):
        break
    nm, sy = cstr(p1), cstr(p2)
    if not nm or not sy:
        break
    vdw, mass = struct.unpack_from("<2f", b, 0x10)
    z = i                                          # record 0 = lonepair, record i = element Z=i
    if i == 0:
        z = -1
    print(f"{z}\t{sy}\t{nm}\t{vdw:.4g}\t{mass:.6g}\t{base + i * 0x18:#x}")
    count += 1
print(f"# {count} records", file=sys.stderr)
