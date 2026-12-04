#!/usr/bin/env python3
"""Show how ___cxx_global_var_init initialises one named PyMOL setting row.

usage: python3 tools/setting_lookup.py NAME [NAME ...]

Finds the `str xN, [x8, #imm]` that stores the setting's name pointer, then
prints the 14 instructions before it (the default-value stores) and the 2 after.
"""
import re
import struct
import subprocess
import sys

BIN = ("/Volumes/albert_xin/Applications/Open-Source-PyMOL.app"
       "/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so")
START, STOP = 0x19adac, 0x1a0a00

data = open(BIN, "rb").read()
sections = []
hdr = struct.unpack_from("<8I", data, 0)
off = 32
for _ in range(hdr[4]):
    cmd, cmdsize = struct.unpack_from("<2I", data, off)
    if cmd == 0x19:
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


def read(addr, n):
    for a, sz, f, nm in sections:
        if a <= addr < a + sz and f:
            return data[f + (addr - a):f + (addr - a) + n]
    return None


def cstr(addr):
    b = read(addr, 128)
    return b.split(b"\0")[0].decode("latin-1") if b else None


raw = subprocess.run(["objdump", "-d", BIN], capture_output=True, text=True).stdout
cap = re.compile(r"^\s+([0-9a-f]+):\s+([0-9a-f]{8})\s+\t(.*)$")
insns = []
for line in raw.splitlines():
    m = cap.match(line)
    if not m:
        continue
    a = int(m.group(1), 16)
    if START <= a < STOP:
        insns.append((a, m.group(3).strip()))

r_adrp = re.compile(r"^x(\d+),\s*#?(0x[0-9a-f]+)")
r_add = re.compile(r"^x(\d+),\s*x(\d+),\s*#(0x[0-9a-f]+)")
X = {}
names = sys.argv[1:]
for i, (a, body) in enumerate(insns):
    txt = body.split(";")[0].strip()
    p = txt.split(None, 1)
    mn, ops = p[0], (p[1] if len(p) > 1 else "")
    if mn == "adrp":
        m = r_adrp.match(ops)
        if m:
            X[int(m.group(1))] = int(m.group(2), 16)
    elif mn == "add":
        m = r_add.match(ops)
        if m:
            rn = int(m.group(2))
            X[int(m.group(1))] = (X.get(rn) or 0) + int(m.group(3), 16)
    elif mn == "str" and re.match(r"^x\d+, \[x8", ops.replace("\t", " ").replace("  ", " ")):
        pass
    if mn == "str":
        m = re.match(r"^x(\d+),\s*\[x8(?:, #0x([0-9a-f]+))?\]", ops.replace("\t", " ").replace("  ", " ").strip())
        if not m:
            m = re.match(r"^x(\d+),\s*\[x(\d+)(?:,\s*#(0x[0-9a-f]+))?\]", ops.replace("\t", " ").strip())
        if m:
            v = X.get(int(m.group(1)))
            nm = cstr(v) if v else None
            if nm in names:
                print(f"===== {nm}  (name stored at {a:#x})")
                for j in range(max(0, i - 16), min(len(insns), i + 3)):
                    print(f"   {insns[j][0]:#x}\t{insns[j][1]}")
                print()
