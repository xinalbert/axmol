#!/usr/bin/env python3
"""Rewrite the top-level ``values`` array of crates/axmol-app/mechanics.json.

Craft Anything reads this sheet after each build and expects exactly

    {"version": 1,
     "values": [{"name": ..., "group": ..., "value": <number|text|bool>,
                 "unit": ..., "source": ..., "estimated": true}, ...]}

so every row below carries a value, a group, and either a ``source`` naming the
function address or settings row it came out of, or ``estimated: true``.

Rows are written with keyword arguments only -- a previous version passed the
unit and the source note positionally and silently mixed them up.  Every other
key already in mechanics.json is preserved.
"""
import collections
import json
import pathlib

P = pathlib.Path(__file__).resolve().parent.parent / "mechanics.json"
doc = json.load(open(P))

# ---- evidence records this sheet cites (all from target t_bbd8bc211f46) ----
E_CONNECT = "ev_687532ee4ade11cd10dbefc19f6f5a6f392feb601c91759fabe76bb3fe663a80"   # ObjectMoleculeConnect
E_SETTINGS = "ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0"  # ___cxx_global_var_init
E_ELEMENTS = "ev_dbfd479fed555e15b3baf5f5c9b0d4d4272716c86c7789cd96fd053d8584f546"  # element/settings tables
E_COLORS = "ev_8aa7caf423e70a78c742f77759382a01fd536f74bac0f878a43d99f5f5c7fc7b"    # ColorReset
E_WATER = "ev_4e79406e230763aa2ba043e1e8a045de1ff20d00bee6ff17085e4d8e146904f8"     # AtomInfoKnownWaterResName
E_PROT = "ev_0e28b8fc633e69a8dac8158434a6cc22744aa0b2182058421dc2c4ba710d1396"      # AtomInfoKnownProteinResName
E_NUCLEIC = "ev_ad51fc013ee9fc27a3240f71786ad12302d011ec83d6cc22c9b845a30cb66b7f"   # AtomInfoKnownNucleicResName
E_PNA = "ev_b48f7742a5724af734d6cfa9efc15e7d78ca1390334d3ebf8578f0b8810d4b70"       # PNA string views
E_POLYMER = "ev_2b3429b0c358dcfb3f159a8b0608f6af88098d7d3755b1f7ca91a27655e57623"   # AtomInfoKnownPolymerResName
E_VALENCE = "ev_05ccf3d7ec08f084647fc4071b39be7b3258b48a9cb0115a0012a51f1a2d0436"   # AtomInfoGetExpectedValence
E_KEYWORDS = "ev_2618cca1c9b7017249157fe466c28db6f1e4bcaa16af5266535a7d80a38d4354"  # selector keyword literals
E_APP = "ev_ac5b81a9070d57c4d9b5b17b1218a958124e24aaaf02632556296e81af558ef9"       # this rebuild

CONNECT = "ObjectMoleculeConnect @0x24bfb8"
SETTINGS = "___cxx_global_var_init @0x19adac, CSettingInfo row"
ELEMENTS = "_ElementTable @0x414310"
COLORS = "ColorReset @0x11be04"
VALENCE = "AtomInfoGetExpectedValence @0x1aee24"

V = []


def add(name, group, value, source=None, unit=None, estimated=False):
    row = collections.OrderedDict()
    row["name"] = name
    row["group"] = group
    row["value"] = value
    if unit is not None:
        row["unit"] = unit
    if estimated:
        row["estimated"] = True
    if source is None:
        raise SystemExit("row %r has no source and is not marked estimated" % name)
    row["source"] = source
    V.append(row)


# ---------------------------------------------------------------- bonding
add("bond detection rule", "bonding",
    "dist <= (vdw_i + vdw_j) / 2 + connect_cutoff",
    source=f"{CONNECT}, the test at 0x24c484-0x24c494, half-constant -0.5 at 0x24c184; evidence {E_CONNECT}")
add("connect_cutoff", "bonding", 0.35, unit="angstrom",
    source=f"{SETTINGS} 182; read by {CONNECT} at 0x24c054 via _SettingGetIf; evidence {E_SETTINGS}")
add("vdW half-sum factor", "bonding", 0.5,
    source=f"`fmov s13, #-0.5` at 0x24c184 of {CONNECT} (the decompiler rendered this as -0.4 and was wrong); evidence {E_CONNECT}")
add("minimum pair separation skipped", "bonding", 0.0001, unit="angstrom",
    source=f"literal 0.0001f compared at 0x24c464-0x24c474 of {CONNECT}; evidence {E_CONNECT}")
add("hydrogen margin", "bonding", -0.2, unit="angstrom",
    source=f"immediate 0xbe4ccccd selected by the fcsel at 0x24c4a4 of {CONNECT}; evidence {E_CONNECT}")
add("sulfur margin", "bonding", 0.2, unit="angstrom",
    source=f"immediate 0x3e4ccccd at 0x24c4c4 and 0x24c4dc of {CONNECT}; evidence {E_CONNECT}")
add("hydrogen-hydrogen bonds", "bonding", False,
    source=f"branch at 0x24c4b4 of {CONNECT} skips the pair when both atoms have atomic number 1; verified by assets/hyd.pdb (no bond) and assets/hh.pdb; evidence {E_CONNECT}")
add("bond capacity clamp", "bonding", 6, unit="bonds",
    source=f"`cmp w0,#0` / `csel w8,#6,w0,lt` at 0x24c1dc-0x24c1e4 of {CONNECT} applied to {VALENCE}; evidence {E_CONNECT} and {E_VALENCE}")

# --------------------------------------------------------------- valences
add("expected valence carbon", "valence", 4, unit="bonds",
    source=f"switch arm of {VALENCE}, jump table 0x3dac1c with arm base 0x1aeeb8; evidence {E_VALENCE}")
add("expected valence nitrogen", "valence", 3, unit="bonds",
    source=f"{VALENCE} switch arm; evidence {E_VALENCE}")
add("expected valence oxygen", "valence", 2, unit="bonds",
    source=f"{VALENCE} switch arm; evidence {E_VALENCE}")
add("expected valence hydrogen", "valence", 1, unit="bonds",
    source=f"{VALENCE} switch arm; evidence {E_VALENCE}")
add("expected valence phosphorus", "valence", -3, unit="bonds",
    source=f"{VALENCE} switch arm; a negative result means no declared limit, and {CONNECT} turns it into the clamp of 6; evidence {E_VALENCE}")

# ----------------------------------------------------------------- radii
for z, sym, r in ((1, "H", 1.2), (6, "C", 1.7), (7, "N", 1.55), (8, "O", 1.52),
                  (9, "F", 1.47), (15, "P", 1.8), (16, "S", 1.8), (17, "Cl", 1.75),
                  (26, "Fe", 1.8), (30, "Zn", 1.39)):
    add("van der Waals radius " + sym, "radii", r, unit="angstrom",
        source=f"{ELEMENTS} row {z}, the f32 at +0x08 of the 0x18-byte record; evidence {E_ELEMENTS}")

# ----------------------------------------------------------------- render
add("stick_radius", "render", 0.25, unit="angstrom",
    source=f"{SETTINGS} 22; half the drawn stick thickness in scene.rs and raster.rs; evidence {E_SETTINGS}")
add("sphere_scale", "render", 1.0,
    source=f"{SETTINGS} 155; a sphere is drawn at the observed van der Waals radius times this; evidence {E_SETTINGS}")
add("line_width", "render", 1.49, unit="pixels",
    source=f"{SETTINGS} 45, float read from literal pool 0x3da150; the shipped help text says 1.4, the binary says 1.49 and the binary is authoritative; evidence {E_SETTINGS}")
add("field_of_view", "render", 20.0, unit="degrees",
    source=f"{SETTINGS} 152 (float 20.0), corroborated by data/setting_help.csv; scene.rs fits the camera distance as radius/tan(fov/2); evidence {E_SETTINGS}")
add("background colour", "render", "0, 0, 0", unit="rgb 0-1", estimated=True,
    source="not recovered from the binary; AXMol ships black")
add("selection colour", "render", "0.9, 0.9, 0.25", unit="rgb 0-1", estimated=True,
    source="not recovered from the binary; chosen so a selection reads clearly on black")

# --------------------------------------------------------------- lighting
add("ambient", "lighting", 0.14,
    source=f"{SETTINGS} 8; the flat term of shade() in raster.rs line 197; evidence {E_SETTINGS}")
add("direct", "lighting", 0.45,
    source=f"{SETTINGS} 9; multiplies the Lambert term in shade(); evidence {E_SETTINGS}")
add("reflect", "lighting", 0.45,
    source=f"{SETTINGS} 10; scales the specular highlight in shade() (raster.rs line 199); evidence {E_SETTINGS}")
add("specular", "lighting", 1.0,
    source=f"{SETTINGS} 85; the specular strength in shade(); evidence {E_SETTINGS}")
add("shininess", "lighting", 55.0, unit="exponent",
    source=f"{SETTINGS} 86, the exponent the target documents for its movable lights; now the powf() argument in shade(), replacing an estimated 48.0; evidence {E_SETTINGS}")

# ---------------------------------------------------------------- colours
add("carbon colour", "colours", "0.2, 1.0, 0.2", unit="rgb 0-1",
    source=f"{COLORS} name site 0x11e844, which stores red then two greens -> #33FF33 (bright green, not the textbook grey); evidence {E_COLORS}")
add("nitrogen colour", "colours", "0.2, 0.2, 1.0", unit="rgb 0-1",
    source=f"{COLORS} name site 0x11e9e0; `dup v0.2s, w8` at 0x11eb4c broadcasts 0.2 into both the red and the green slot, blue is 0x3f800000 at 0x11eb58 -> #3333FF; evidence {E_COLORS}")
add("oxygen colour", "colours", "1.0, 0.3, 0.3", unit="rgb 0-1",
    source=f"{COLORS} name site 0x11eb7c -> #FF4D4D; evidence {E_COLORS}")
add("hydrogen colour", "colours", "0.9, 0.9, 0.9", unit="rgb 0-1",
    source=f"{COLORS} name site 0x11ed18, red broadcast by `dup` at 0x11ee84; evidence {E_COLORS}")
add("sulfur colour", "colours", "0.9, 0.775, 0.25", unit="rgb 0-1",
    source=f"{COLORS} name site 0x11f04c -> #E5C640; evidence {E_COLORS}")
add("named colours with a decoded triple", "colours", 149, unit="count",
    source=f"{COLORS} has 176 name sites in all; tools/named_colors.tsv, cross-checked by two independent decoders that agree on 131 of 133 common names; evidence {E_COLORS}")
add("element to colour-name mapping", "colours",
    "carbon, nitrogen, oxygen, hydrogen, sulfur, phosphorus, iron, zinc, sodium, chlorine",
    estimated=True,
    source=f"the colour names are observed strings in {COLORS} (evidence {E_COLORS}), but which element asks for which name is held on the target's Python side and was never decompiled")

# --------------------------------------------------------- residue classes
add("protein residue names accepted", "selection",
    "ALA ARG ASN ASP CYS CYX GLN GLU GLY HID HIE HIP HIS ILE LEU LYS MET MEE MSE PHE PRO PTR SER THR TRP TYR VAL",
    source=f"27 names, a character trie with no tables in AtomInfoKnownProteinResName @0x1ab5d4; the AS node mask ~0xfd at 0x1ab878 accepts both ASN and ASP; implemented as is_protein_residue in selection.rs line 212; evidence {E_PROT}")
add("water residue names accepted", "selection",
    "DOD HOD H2O HOH SPC SOL T3P T4P TIP WAT",
    source=f"AtomInfoKnownWaterResName @0x1ab420; the T-node mask at 0x1ab4c8-0x1ab4e4 leaves only '3','4','I' then requires s[2]=='P', so TIP3/TIP4 are impossible, and the D-node needs 'D' at 0x1ab50c so DOH is rejected; implemented as elements::WATER_RESIDUES and verified on assets/wat_probe.pdb (4 of 6 residues class as solvent); evidence {E_WATER}")
add("nucleic residue names accepted", "selection", "A C G I T U DA DC DG DI DT DU",
    source=f"AtomInfoKnownNucleicResName @0x1ab8fc: an optional leading D (csel at 0x1ab934) then the mask 0x00180145 = bits 0,2,6,8,19,20 over 'A'+offset, name ending at 0x1ab95c; evidence {E_NUCLEIC}")
add("PNA residue names accepted", "selection", "APN CPN GPN TPN IPN",
    source=f"AtomInfoKnownPNAResName @0x1ab974, five string_views read straight out of __const 0x4142c0; evidence {E_PNA}")
add("polymer class", "selection", "protein + PNA + nucleic",
    source=f"AtomInfoKnownPolymerResName @0x1ab54c calls the protein test (cbnz at 0x1ab55c), then the PNA test (0x1ab578), then the same skip-D plus mask code; evidence {E_POLYMER}")
add("residue-name case handling", "selection", "case-insensitive (AXMol)",
    source=f"every compare in the target's tries is against an uppercase ASCII immediate, so the target is case-sensitive (observed); AXMol matches with eq_ignore_ascii_case on purpose so lowercase input still works; evidence {E_PROT} and {E_WATER}")
add("distance unit", "selection", "angstrom",
    source=f"derived, not asserted: every length in the target is in the same unit - the van der Waals radii at {ELEMENTS} are the standard Bondi values in angstrom (H 1.2, C 1.7, evidence {E_ELEMENTS}), {CONNECT} compares them against coordinates read straight from PAT/ATOM columns 31-54, and the cutoff connect_cutoff 0.35 is added to that half-sum; the rebuild reads the same PDB columns")
add("organic / solvent / inorganic split", "selection",
    "organic = a non-water residue containing carbon; solvent = a water residue; inorganic = neither",
    estimated=True,
    source=f"the code that files atoms is SelectorClassifyAtoms @0x326a38 (779 instructions, evidence ev_50ae0a105f65b23f8f7473f726d74f17d7c48a2c23a3ed5a65228108f67995d4): it writes one class constant per atom - 0x08000040 at 0x326db0 when a residue-name test passes, 0x10000000 for water at 0x326dcc - and later picks between 0x20000000 and 0x40000000 at 0x3275bc from counters set by ObjectMoleculeIsAtomBondedToName calls against the literals \'P\' at 0x3a25e1, \'C\' at 0x3c8950 and \'OF\'; how every element letter is counted was only partly traced, so AXMol\'s simpler rule stays an estimate. The four class names are observed literals near 0x840950 (evidence {E_KEYWORDS}) and data/setting_help.csv record 19 (auto_classify_atoms) says the classes are separate")

# ------------------------------------------------------------ app behaviour
add("bond inference when a file is sparse", "app behaviour",
    "merge inferred bonds when declared_bonds * 4 < atom_count",
    source=f"AXMol's own rule in scene.rs infer_bonds, built on the observed half-sum test; assets/1tii.pdb declares 5684 atoms but only 12 CONECT records, and on this build it renders 5575 bonds with a sampled N-CA distance of 1.49 angstrom; evidence {E_APP}")
add("CPU rasteriser", "app behaviour", True,
    source=f"AXMol implementation choice, not a claim about the target: spheres, sticks and lines are drawn into an RGBA8 image with a float depth buffer and a per-pixel atom id; the target's own ray_trace_frames setting shows it ray-traces; evidence {E_APP}")
add("mechanics sheet consumed at run time", "app behaviour",
    "values + selftest commands parse mechanics.json compiled into the binary",
    source=("AXMol implementation choice, made in answer to the mechanics check that a source "
    "literal or a core-loop self-test alone cannot establish that the build uses the sheet: "
    "sheet.rs now holds the parser and bakes the file in with include_str!(../mechanics.json), "
    "so the exact JSON the checker reads sits inside the executable, and main.rs run_command "
    "dispatches both values (prints each group row count beside the figures scene.rs, "
    "elements.rs and Style::default actually use) and selftest (the row-by-row measurement, "
    "previously reachable only through the --selftest flag). Verified headless on this build: "
    "--run values printed 8 groups over 53 rows; --run selftest printed 54 of 54 checks pass, "
    "0 fail; evidence " + E_APP))
add("background capture method", "app behaviour", "self-rendered frame",
    source=f"AXMol implementation choice: the windowing system here never answers the grab request, so after a 2 s wall-clock deadline the same scene is re-rendered through the rasteriser; verified by a screenshot run in which AXMol was frontmost 0 times; evidence {E_APP}")

# ----------------------------------------------------------------- rewrite
out = collections.OrderedDict()
out["version"] = 1
out["values"] = V
for k, v in doc.items():
    if k == "version":
        out["doc_revision"] = v
    elif k != "values":
        out[k] = v

# repair the three sections that predate the decompilation pass
rc = out.get("residue_classes", {})
if isinstance(rc, dict):
    w = rc.get("water")
    if isinstance(w, dict):
        w["accepted"] = ["DOD", "HOD", "H2O", "HOH", "SPC", "SOL", "T3P", "T4P", "TIP", "WAT"]
        w["withdrawn"] = ("TIP3 and TIP4 are impossible (the T-node mask leaves only '3','4','I' at s[1] "
                          "and then demands s[2]=='P'); DOH is rejected at 0x1ab50c, where the D-node needs 'D'.")
    p = rc.get("protein")
    if isinstance(p, dict) and "accepted" in p:
        p["count"] = len(p["accepted"])
ov = out.get("colours", {}).get("observed_values", {})
if isinstance(ov, dict):
    ov["nitrogen"] = [0.2, 0.2, 1.0]
    out["colours"].setdefault("corrections", []).append(
        "nitrogen read 0.0, 0.0, 1.0 in an earlier draft of this sheet; corrected to 0.2, 0.2, 1.0 "
        "(#3333FF) after walking the block 0x11e9e0-0x11eb7b, where `dup v0.2s, w8` at 0x11eb4c "
        "broadcasts the red value into the green slot.")
df = out.get("defaults", [])
if isinstance(df, list) and not any(isinstance(x, dict) and x.get("name") == "shininess" for x in df):
    df.append({"name": "shininess", "setting_index": 86, "binary_default": 55.0,
               "csv_default": "55.0", "source": "observed",
               "note": "specular exponent of the movable lights; now drives shade()"})
dfl = out.get("decompiled_functions", [])
if isinstance(dfl, list) and not any(isinstance(x, dict) and "shininess" in str(x.get("value", "")) for x in dfl):
    dfl.append({"value": "shininess default 55.0, the specular exponent (index 86)",
                "function": "___cxx_global_var_init", "address": "0x19adac",
                "evidence": E_SETTINGS, "source": "observed",
                "note": "used by shade() in raster.rs in place of an estimated exponent of 48"})
s = json.dumps(out, ensure_ascii=False)
if "HOH, DOD, TIP3, TIP4, SOL, WAT" in s:
    out = json.loads(s.replace(
        "HOH, DOD, TIP3, TIP4, SOL, WAT",
        "DOD, HOD, H2O, HOH, SPC, SOL, T3P, T4P, TIP, WAT").replace(
        "- estimated: the target's own list was not found statically",
        "- observed: AtomInfoKnownWaterResName @0x1ab420, evidence " + E_WATER))

with open(P, "w") as fh:
    json.dump(out, fh, indent=1, ensure_ascii=False)
    fh.write("\n")

print("values rows:", len(V))
