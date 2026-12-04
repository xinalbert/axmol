#!/usr/bin/env python3
"""Extract PyMOL's settings table (CSettingInfo SettingInfo[]) from _cmd.so.

Observed in this build (arm64 Mach-O).  ___cxx_global_var_init (0x19adac..
0x1a0a00) fills a table of 0x20-byte rows through x8.  The table itself lives
in __bss, so it only exists after the initializer runs; this script recovers it
from the instruction stream instead:

    row+0x00  f32      default for float settings   (often stored with the word
                       at +0x04 in one `str d` of an 8-byte pool slot)
    row+0x04  int32    default for int settings
    row+0x08  int32    extra slot (0 for most settings)
    row+0x10  char *   setting name (points into __cstring)
    row+0x18  uint16   setting index / uint16 flags

It symbolically tracks adrp/add/mov/movk/orr/dup/movi and ldr over the literal
pool, records every store with the 32-bit words it wrote, and prints each row
that has a readable name, so defaults can be read as raw words.

usage: python3 tools/extract_settings.py [binary] > tools/settings_table.tsv
"""
import re
import struct
import subprocess
import sys

BIN = sys.argv[1] if len(sys.argv) > 1 else (
    "/Volumes/albert_xin/Applications/Open-Source-PyMOL.app"
    "/Contents/Resources/lib/pymol/_cmd.cpython-311-darwin.so")
START, STOP = 0x19adac, 0x1a0a00          # ___cxx_global_var_init body
ROW = 0x20

data = open(BIN, "rb").read()
sections = []
hdr = struct.unpack_from("<8I", data, 0)
off = 32
for _ in range(hdr[4]):
    cmd, cmdsize = struct.unpack_from("<2I", data, off)
    if cmd == 0x19:                                     # LC_SEGMENT_64
        nsects = struct.unpack_from("<I", data, off + 64)[0]
        so = off + 72
        for _s in range(nsects):
            sname = data[so:so + 16].split(b"\0")[0].decode()
            seg = data[so + 16:so + 32].split(b"\0")[0].decode()
            addr, size = struct.unpack_from("<2Q", data, so + 32)
            foff = struct.unpack_from("<I", data, so + 48)[0]
            flags = struct.unpack_from("<I", data, so + 64)[0]
            sections.append((addr, size, foff, seg + "," + sname, flags))
            so += 80
    off += cmdsize


def read(addr, n):
    for a, sz, f, nm, fl in sections:
        if a <= addr < a + sz:
            if (fl & 0xFF) == 0x01 or f == 0:           # S_ZEROFILL / unmapped
                return None
            return data[f + (addr - a):f + (addr - a) + n]
    return None


def cstr(addr):
    b = read(addr, 128)
    if not b:
        return None
    s = b.split(b"\0")[0].decode("latin-1")
    return s if s and all(32 <= ord(c) < 127 for c in s) else None


raw = subprocess.run(["objdump", "-d", BIN], capture_output=True, text=True).stdout
cap = re.compile(r"^\s+([0-9a-f]+):\s+([0-9a-f]{8})\s+\t(.*)$")
insns = []
for line in raw.splitlines():
    m = cap.match(line)
    if not m:
        continue
    a = int(m.group(1), 16)
    if START <= a < STOP:
        insns.append((a, m.group(3).split(";")[0].strip()))

X, V = {}, {}
words = {}            # absolute word address -> int32 (unsigned bits)
ptrs = {}             # absolute address -> pointer value

r_adrp = re.compile(r"^x(\d+),\s*#?(0x[0-9a-f]+)")
r_add = re.compile(r"^x(\d+),\s*x(\d+),\s*#(0x[0-9a-f]+)")
r_mov = re.compile(r"^w(\d+),\s*#(0x[0-9a-f]+)$")
r_movx = re.compile(r"^x(\d+),\s*#(0x[0-9a-f]+)$")
r_mov2 = re.compile(r"^[wx](\d+),\s*[wx](\d+)$")
r_movk = re.compile(r"^w(\d+),\s*#(0x[0-9a-f]+)(?:,\s*lsl\s*#(\d+))?")
r_movi = re.compile(r"^v(\d+)\.[0-9a-z]+,\s*#(0x[0-9a-f]+|\d+)$")
r_dup = re.compile(r"^v(\d+)\.2s,\s*(w\d+|wzr)$")
r_ldrd = re.compile(r"^d(\d+),\s*\[x(\d+)(?:,\s*#(0x[0-9a-f]+))?\]$")
r_ldrx = re.compile(r"^x(\d+),\s*\[x(\d+)(?:,\s*#(0x[0-9a-f]+))?\]$")
r_st = re.compile(r"^(d|x|w|h|q)(\d+|zr),\s*\[x(\d+)(?:,\s*#(0x[0-9a-f]+))?\]$")

for a, body in insns:
    parts = body.split(None, 1)
    if not parts:
        continue
    mn, ops = parts[0], (parts[1] if len(parts) > 1 else "")
    if mn == "adrp":
        m = r_adrp.match(ops)
        if m:
            X[int(m.group(1))] = int(m.group(2), 16)
        continue
    if mn == "add":
        m = r_add.match(ops)
        if m:
            rn = int(m.group(2))
            X[int(m.group(1))] = (X[rn] + int(m.group(3), 16)) if X.get(rn) is not None else None
        continue
    if mn in ("mov", "orr"):
        m = r_mov.match(ops) or r_movx.match(ops)
        if m:
            rd, v = int(m.group(1)), int(m.group(2), 16)
            X[rd] = ((X.get(rd) or 0) | v) if mn == "orr" else v
            continue
        m = r_mov2.match(ops)
        if m:
            X[int(m.group(1))] = X.get(int(m.group(2)))
        continue
    if mn == "movk":
        m = r_movk.match(ops)
        if m:
            rd = int(m.group(1))
            sh = int(m.group(3) or 0)
            X[rd] = ((X.get(rd) or 0) & ~(0xFFFF << sh)) | (int(m.group(2), 16) << sh)
        continue
    if mn in ("movi", "fmov", "dup"):
        m = r_movi.match(ops)
        if m:
            V[int(m.group(1))] = int(m.group(2), 0)
            continue
        m = r_dup.match(ops)
        if m:
            rs = m.group(2)
            v = 0 if rs == "zr" else X.get(int(rs[1:]))
            if v is not None:
                V[int(m.group(1))] = (v & 0xFFFFFFFF) | ((v & 0xFFFFFFFF) << 32)
            continue
        m = re.match(r"^d(\d+),\s*[wx]?zr$", ops)
        if m:
            V[int(m.group(1))] = 0
        continue
    if mn == "ldr":
        m = r_ldrd.match(ops)
        if m:
            rd, rn = int(m.group(1)), int(m.group(2))
            imm = int(m.group(3), 16) if m.group(3) else 0
            b = read(X[rn] + imm, 8) if X.get(rn) is not None else None
            V[rd] = struct.unpack("<Q", b)[0] if b else None
            continue
        m = r_ldrx.match(ops)
        if m:
            rd, rn = int(m.group(1)), int(m.group(2))
            imm = int(m.group(3), 16) if m.group(3) else 0
            b = read(X[rn] + imm, 8) if X.get(rn) is not None else None
            X[rd] = struct.unpack("<Q", b)[0] if b else None
            continue
        m = re.match(r"^w(\d+),\s*\[", ops)
        if m:
            X[int(m.group(1))] = None
        continue
    if mn in ("str", "stur", "sturb", "strh", "sturh"):
        m = r_st.match(ops)
        if not m:
            continue
        sz, rs, rn = m.group(1), m.group(2), int(m.group(3))
        imm = int(m.group(4), 16) if m.group(4) else 0
        if X.get(rn) is None:
            continue
        at = X[rn] + imm
        if sz in ("d", "q"):
            v = V.get(int(rs))
            if v is not None:
                words[at] = v & 0xFFFFFFFF
                words[at + 4] = (v >> 32) & 0xFFFFFFFF
        elif sz == "x":
            v = 0 if rs == "zr" else X.get(int(rs))
            if v:
                ptrs[at] = v
        elif sz in ("w",):
            v = 0 if rs == "zr" else X.get(int(rs))
            if v is not None:
                words[at] = v & 0xFFFFFFFF
        elif sz == "h":
            v = 0 if rs == "zr" else X.get(int(rs))
            if v is not None:
                words[at] = (words.get(at, 0) & 0xFFFF0000) | (v & 0xFFFF)
        continue

rows = {}
for at, p in sorted(ptrs.items()):
    nm = cstr(p)
    if not nm or len(nm) > 48 or " " in nm or not re.fullmatch(r"[A-Za-z0-9_\-\.]+", nm):
        continue
    # A row starts at its name pointer:
    #   +0x00 char * name   +0x08 u16 index   +0x10 f32/int32 default   +0x18 word
    idxw = words.get(at + 8)
    if idxw is None or (idxw & 0xFFFF) > 4096 or idxw >> 16:
        continue
    r = {"name": nm, "name_at": at, "idx": idxw & 0xFFFF}
    for k in range(4):
        r[f"w{k}"] = words.get(at + 0x10 + 4 * k)
    rows[at] = r

out = sorted(rows.values(), key=lambda r: r["name_at"])
print(f"# insns={len(insns)} ptrs={len(ptrs)} rows={len(out)}", file=sys.stderr)
print("name_addr\tidx\tname\tw0_f32\tw1_f32\tw0_int\tw1_int\tw2_int\tw3_int")
for r in out:
    def f(w):
        if w is None:
            return "-"
        return f"{struct.unpack('<f', struct.pack('<I', w))[0]:.6g}"

    def i(w):
        if w is None:
            return "-"
        v = w if w < 0x80000000 else w - 0x100000000
        return str(v)
    print(f"{r['name_at']:#x}\t{r['idx']}\t{r['name']}\t{f(r.get('w0'))}\t{f(r.get('w1'))}\t"
          f"{i(r.get('w0'))}\t{i(r.get('w1'))}\t{i(r.get('w2'))}\t{i(r.get('w3'))}")
