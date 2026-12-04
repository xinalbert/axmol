#!/usr/bin/env python3
"""Print the instructions that fill one PyMOL setting row, with values resolved.

usage: python3 tools/setting_row.py NAME [NAME ...]

Finds `str xN, [x8, #off]` whose register holds the setting's name pointer, then
shows the following 12 instructions (the default / min / max / flags stores) and
the preceding 4, annotating every `ldr d,[xN,#imm]` with the float and int it
reads out of the literal pool, and every `mov wN,#k` with its value.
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
r_ldrd = re.compile(r"^d(\d+),\s*\[x(\d+)(?:,\s*#(0x[0-9a-f]+))?\]$")
r_str = re.compile(r"^(d|x|w|h)(\d+|zr),\s*\[x8(?:,\s*#(0x[0-9a-f]+))?\]$")

names = set(sys.argv[1:])
X = {}
for i, (a, body) in enumerate(insns):
    txt = body.split(";")[0].strip().replace("\t", " ")
    imm_comment = body.split(";")[1].strip() if ";" in body else ""
    p = txt.split(None, 1)
    mn, ops = p[0], (p[1] if len(p) > 1 else "")
    if mn == "adrp":
        m = r_adrp.match(ops)
        if m:
            X[int(m.group(1))] = int(m.group(2), 16)
    elif mn == "add":
        m = r_add.match(ops)
        if m:
            X[int(m.group(1))] = (X.get(int(m.group(2))) or 0) + int(m.group(3), 16)
    elif mn == "mov":
        m = re.match(r"^w(\d+), #0x([0-9a-f]+)$", ops)
        if m:
            X[int(m.group(1))] = int(m.group(2), 16)
    elif mn == "str":
        m = re.match(r"^x(\d+),\s*\[x8(?:,\s*#(0x[0-9a-f]+))?\]$", ops)
        if not m:
            continue
        v = X.get(int(m.group(1)))
        nm = cstr(v) if v else None
        if nm in names:
            off = m.group(2) or "0"
            print(f"===== {nm}   row base {int(off,16):#x} (name stored at {a:#x})")
            for j in range(max(0, i - 4), min(len(insns), i + 14)):
                b2 = insns[j][1].split(";")[0].strip().replace("\t", " ")
                note = ""
                t2 = b2.split(None, 1)
                mn2, op2 = t2[0], (t2[1] if len(t2) > 1 else "")
                if mn2 == "ldr":
                    m2 = r_ldrd.match(op2)
                    if m2:
                        base = X.get(int(m2.group(2)))
                        if base is not None:
                            at = base + (int(m2.group(3), 16) if m2.group(3) else 0)
                            bb = read(at, 8)
                            if bb:
                                note = (f"  ; pool {at:#x} f32="
                                        f"{struct.unpack('<f', bb[:4])[0]:.6g}"
                                        f" f32hi={struct.unpack('<f', bb[4:])[0]:.6g}"
                                        f" i32={struct.unpack('<I', bb[:4])[0]}")
                elif mn2 == "adrp":
                    m2 = r_adrp.match(op2)
                    if m2:
                        note = "  ; page"
                elif mn2 == "add":
                    m2 = r_add.match(op2)
                    if m2:
                        base = X.get(int(m2.group(2)))
                        s = cstr((base or 0) + int(m2.group(3), 16)) if base else None
                        if s and s.isprintable() and len(s) < 40:
                            note = f"  ; -> {s!r}"
                print(f"   {insns[j][0]:#x}\t{b2}{note}")
            print()
