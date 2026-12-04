#!/usr/bin/env python3
"""Dump a float region of _cmd.so as named triples and try to align them to elements.

usage: python3 tools/dump_colors.py FILE_OFF [COUNT]

Reads COUNT float triples (12 bytes each) starting at a file offset, prints each
with its index, and shows which known CPK-ish colour each could be. Also checks
whether the run lines up with atomic numbers for the common biological elements.
"""
import struct
import sys

BIN = ("/Volumes/albert_xin/Applications/Open-Source-PyMOL.app"
       "/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so")

data = open(BIN, "rb").read()
off = int(sys.argv[1], 16) if sys.argv[1].startswith("0x") else int(sys.argv[1])
count = int(sys.argv[2]) if len(sys.argv) > 2 else 40

SYMBOLS = ["?", "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg",
           "Al", "Si", "P", "S", "Cl", "Ar", "K", "Ca"]


def name(c):
    r, g, b = c
    if r > 0.9 and g > 0.9 and b > 0.9:
        return "white"
    if r < 0.1 and g < 0.1 and b < 0.1:
        return "black"
    if r > 0.7 and g < 0.35 and b < 0.35:
        return "red"
    if r < 0.35 and g > 0.7 and b < 0.35:
        return "green"
    if r < 0.35 and g < 0.35 and b > 0.7:
        return "blue"
    if r > 0.7 and g > 0.7 and b < 0.35:
        return "yellow"
    if r < 0.35 and g > 0.7 and b > 0.7:
        return "cyan"
    if r > 0.7 and g < 0.35 and b > 0.7:
        return "magenta"
    return ""


print(f"file 0x{off:x}: {count} triples")
for i in range(count):
    c = struct.unpack_from("<3f", data, off + i * 12)
    z = SYMBOLS[i] if i < len(SYMBOLS) else str(i)
    print(f"  [{i:3d}] z~{z:3s}  {c[0]:.3f} {c[1]:.3f} {c[2]:.3f}  {name(c)}")
