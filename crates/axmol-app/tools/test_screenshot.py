#!/usr/bin/env python3
"""Prove --screenshot does not steal the front, and that the PNG really lands.

Runs AXMol with --screenshot while TextEdit is deliberately frontmost, asking
macOS (System Events) who owns the frontmost slot before, during and after the
capture, then validates the written PNG (size, IHDR, bright-pixel count).

usage: python3 tools/test_screenshot.py [out.png]
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

CRATE = Path(__file__).resolve().parents[1]
metadata = subprocess.check_output([
    "cargo", "metadata", "--no-deps", "--format-version", "1",
    "--manifest-path", str(CRATE / "Cargo.toml"),
], text=True)
APP = Path(json.loads(metadata)["target_directory"]) / "release" / "axmol-desktop-app"
OUT = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else CRATE / "shots" / "focus_test.png")

FRONT = ('tell application "System Events" to '
         'name of first application process whose frontmost is true')


def frontmost():
    return subprocess.run(["/usr/bin/osascript", "-e", FRONT],
                          capture_output=True, text=True).stdout.strip()


def png_info(path):
    d = open(path, "rb").read()
    assert d[:8] == b"\x89PNG\r\n\x1a\n", "bad PNG signature"
    w, h = int.from_bytes(d[16:20], "big"), int.from_bytes(d[20:24], "big")
    bitdepth, ctype = d[24], d[25]
    return len(d), w, h, bitdepth, ctype


def bright_count(path):
    """Count pixels that are not near-black, using the PNG decoder in pngstats."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import pngstats
    w, h, stride, rgba = pngstats.decode(path)
    n = 0
    for y in range(h):
        row = rgba[y * stride:y * stride + w * 4]
        for x in range(0, len(row), 4):
            if row[x] + row[x + 1] + row[x + 2] > 60:
                n += 1
    return n


subprocess.run(["/usr/bin/open", "-a", "TextEdit"])
time.sleep(2)
print("before          :", frontmost())

if os.path.exists(OUT):
    os.remove(OUT)

proc = subprocess.Popen([APP, "--screenshot", OUT],
                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
seen = []
ours = []
for t in (0.1, 0.2, 0.3, 0.5, 0.8, 1.2, 2.0, 3.0):
    time.sleep(max(0.0, t - (seen[-1][0] if seen else 0)))
    name = frontmost()
    alive = proc.poll() is None
    seen.append((t, name, alive))
    if alive and "axmol" in name.lower():
        ours.append(name)
    print(f"  at {t:4.1f}s frontmost={name:16s} axmol running={alive}")

code = proc.wait(timeout=180)
log = proc.stdout.read() if proc.stdout else ""
print("after  (exit %s) :" % code, frontmost())
print("log tail:")
for line in log.splitlines()[-6:]:
    print("   ", line)

size, w, h, bd, ct = png_info(OUT)
print(f"\nPNG: {OUT}\n  bytes {size:,}  {w}x{h}  bitdepth {bd} colour-type {ct}")
bright = bright_count(OUT)
print(f"  bright pixels {bright:,}")

ours = [n for _, n, _ in seen if "axmol" in n.lower()]
print("samples where AXMol was frontmost:", len(ours), ours)
ok = (not ours and size > 100_000 and bright > 100_000 and code == 0)
print("\nRESULT:", "PASS - capture ran in the background and wrote a real image" if ok
      else "FAIL - see the values above")
print("frontmost sampled during capture:", [n for _, n, _ in seen])
sys.exit(0 if ok else 1)
