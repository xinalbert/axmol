# AXMol M1 — mechanics of what was rebuilt, and how each number was obtained

Everything below is about a *reference program*, read out of its files. Nothing in this document
comes from watching that program run: no part of it was launched, and static reading cannot show
that code executed. Each claim carries the address it was read from and the evidence id of the
record that holds the read. Where a number was estimated rather than read, it says so, and the
machine-readable sheet at the top of `mechanics.json` marks the same rows `estimated`.

*Note on this file's history.* An earlier 638-line draft of these sections was overwritten by a
bad append command of mine. What follows was rewritten from the investigation ledger — the 27
recorded findings and their evidence — rather than from the lost prose, so the structure is new but
every statement is one that was already established and cited. Section 11 and its appendix are the
original text from this round.

## 1. Where the target's numbers live — `observed`

The reference is `/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so`:
arm64, 16,745,904 bytes, sha256 beginning `bbd8bc211f46`, and for this module **vmaddr equals file
offset**, which is what makes every address below readable straight out of the file. (`…/Contents/Resources/lib/pymol/…`,
the path my brief originally carried, does not exist.)

### 1a. The settings table — `observed`

Defaults are not a data array you can `dd` out: a table of `CSettingInfo` records is *built at load
time* inside `___cxx_global_var_init` (0x19adac–0x1a0a00), as contiguous rows of stride 0x20:

| offset | field |
| --- | --- |
| +0x00 | `char *name`, pointing into `__cstring` |
| +0x08 | a u16 — **not** the public setting index |
| +0x10 | the default, as f32 or int32 depending on the setting's type |
| +0x14 | a second int word whose meaning is undecoded |

255 named rows were recovered by following the store stream in registration order. Because the
table ends up in `__bss`, it exists only after the loader runs, so the reads are of the *initialiser
code*, not of a live table. The index convention is: **index = 0-based row number = (line of
`tools/settings_table.tsv` − 1)**, confirmed twice by accessor-type agreement inside
`ObjectMoleculeConnect` @0x24bfb8 — `_SettingGetIi(0xb3)` = 179 lands on row 179 `connect_mode`
(declared int) and `_SettingGetIf(0xb6)` = 182 lands on row 182 `connect_cutoff` (declared float).
Evidence `ev_979b4b54d7faf5244ec8f8fc2507e10994fdabc78b94510746cf5109fee308a0`,
`ev_687532ee4ade11cd10dbefc19f6f5a6f392feb601c91759fabe76bb3fe663a80`.

Two traps recorded so nobody re-inherits them. The +0x08 word is not an index: ambient, direct,
reflect, power, specular *and* field_of_view all carry 259, and stick_radius and line_width both
carry 1539 (`ev_6e182940d804ef50b0d1eced75440b09ec95abccd086b2dec6738204fe2c0d5e`). And integer
settings must be read as integers — `stick_quality` = 8 and `depth_cue` = 1 turn into nonsense like
1.12e-44 if the same 4 bytes are read as a float (`ev_da7ef4b4d99ee3a4dbeca237214b59db4fe8d92f9242955dc9f3e96b1b510f9d`).
One row, `line_width` = f32 1.49, had to be re-read from the literal-pool slot 0x3da150 because the
extractor's first pass mis-resolved its `adrp` page.

### 1b. Defaults AXMol starts from — `observed`

Row numbers in brackets. `solvent_radius` 1.4 (5), `ambient` 0.14 (8), `direct` 0.45 (9),
`reflect` 0.45 (10), `stick_radius` 0.25 (22), `line_width` 1.49 (45), `specular` 1.0 (85),
`shininess` 55.0 (86), `cgo_line_width` 1.0 (129), `valence_size` 0.06 (135), `field_of_view` 20.0
(152), `sphere_scale` 1.0 (155), `connect_mode` 1 (179), `connect_cutoff` 0.35 (182). Rows read by
`ObjectMoleculeConnect` as 0x1df, 0x1e0, 0x1e7 and 0x149 are still unnamed.

### 1c. The element table — `observed`

The local symbol `_ElementTable` resolves to a `__DATA_CONST,__const` array at **0x414310** of
0x18-byte records: `{char *name, char *symbol, f32 vdw_radius, f32 atomic_mass}`. Record 0 is the
internal `lonepair` pseudo-element (symbol LP, vdw 0.5); record *i* for *i* ≥ 1 is the element with
atomic number *i*. Read at `0x414310 + i*0x18` (`ev_dbfd479fed555e15b3baf5f5c9b0d4d4272716c86c7789cd96fd053d8584f546`):

| Z | element | vdw | mass |
| --- | --- | --- | --- |
| 1 | H | 1.20 | 1.00794 |
| 6 | C | 1.70 | 12.0107 |
| 7 | N | 1.55 | 14.0067 |
| 8 | O | 1.52 | 15.9994 |
| 9 | F | 1.47 | 18.9984 |
| 15 | P | 1.80 | 30.9738 |
| 16 | S | 1.80 | 32.065 |
| 17 | Cl | 1.75 | 35.453 |
| 26 | Fe | 1.80 | 55.845 |
| 30 | Zn | 1.39 | 65.39 |

Also read: K 2.75, Ca 2.31, Mg 1.73, I 1.98. Two corrections to earlier notes: Fe is **1.80**, not
1.70 — the f32 at 0x414310+26*0x18+0x10 is 1.79999995 — and the base is 0x414310, not 0x414300,
which is 0x10 short and lands every read one field early. These are the same radii the bonding code
half-sums, so one table drives both drawing size and connectivity in the target.

### 1d. The shipped help file — `observed`

`Contents/MacOS/lib/pymol/pymol_path/data/setting_help.csv` describes every setting (name, help,
type, default, category) and holds **702 records** — counting them needs a real CSV parser, because
help text contains commas: `wc -l` says 875 and naive comma-splitting says 698 (`ev_45e62e2a046238efeb810a10f3ecb0022370dd7987e7e2414369c979dacde344`).
It agrees with the rebuilt table on every number both give (ambient 0.14, direct 0.45, reflect 0.45,
specular 1.0, power 1.0, stick_radius 0.25, solvent_radius 1.4, sphere_scale 1.0, shininess 55.0,
field_of_view 20.0). Where they disagree I kept the binary and recorded the conflict: `line_width` is
1.49 in the table but 1.4 in the CSV prose, and `connect_cutoff` is 0.35 in the table while record
140 says 0.4. The CSV has no element-to-colour table — colours appear there only as names, e.g.
`cartoon_color (color, default:-1)`.

One sentence in that file settled more than any setting did, and it is at **record 19**,
`auto_classify_atoms`: it "controls whether or not PyMOL spends extra CPU cycles classifying atoms
as polymer, organic, solvent, or inorganic". Four separate classes. That wording is what proved my
`organic` predicate wrong (see §9).

## 2. How AXMol is put together — `observed`

Six files, 4,161 lines under `crates/axmol-app/src`, and `cargo build` plus `cargo build --release` produce zero
warnings of our own; the only warning the workspace emits is a pre-existing deprecated
`fetch_update` in the out-of-bounds crate `axmol-core/src/identity.rs`.

| file | lines | what it owns |
| --- | --- | --- |
| `main.rs` | 1261 | eframe app, camera, command console, panels, screenshot mode |
| `scene.rs` | 526 | atom/bond flattening, `CONNECT_CUTOFF`, `bond_margin()`, `Style` |
| `raster.rs` | 396 | CPU sphere/stick/line rasteriser → RGBA8 + pick ids |
| `selftest.rs` | 1198 | one measured check per sheet row, `--selftest` (§11) |
| `selection.rs` | 346 | scene-aware evaluator, the single keyword registry |
| `elements.rs` | 434 | the element table, 151 palette rows, valence, masses |

AXMol draws on the **CPU**, not the GPU: `scene.rs` flattens topology plus coordinates into atom and
bond view data, `raster.rs` writes spheres, sticks and lines into an RGBA8 image with a float depth
buffer and a per-pixel atom-id buffer, that image becomes one egui texture, a click reads the id
buffer at the clicked pixel so picking is exact, and PNG export re-encodes the same buffer so the
interactive `save` and the headless `--screenshot` agree pixel for pixel. That is a choice about
*AXMol*, not a claim about the target, whose own `ray_trace_frames` setting shows it ray-traces.

Spheres are sized from the target's radii rather than an invented display radius: each atom carries
the vdw read from `_ElementTable` (H 1.20, C 1.70, N 1.55, O 1.52, S 1.80) and the rasteriser
multiplies by `sphere_scale`, whose default is the target's own 1.0 (`ev_dbfd479fed555e15b3baf5f5c9b0d4d4272716c86c7789cd96fd053d8584f546`).
This replaced an estimated "display radius × 2.4" that only happened to look right; on identical
camera settings the observed values paint 769,095 bright pixels against 599,322 before, and a sampled
bonded pair still measures 1.49 Å, so the geometry did not break.

## 3. Bonding, read out of the machine code — `observed`

Automatic bond detection is `ObjectMoleculeConnect` @0x24bfb8 (mangled
`__Z21ObjectMoleculeConnectP14ObjectMoleculeRiRN5pymol3vlaI8BondTypeEEP8CoordSetiib`, 3,788 bytes).
Evidence `ev_687532ee4ade11cd10dbefc19f6f5a6f392feb601c91759fabe76bb3fe663a80`,
`ev_7ddc1386b41a9c2d1275ca0b1d551915e240976e0bee6091ba8c45b883421aac`.

It reads five settings at 0x24c01c–0x24c0a0: `_SettingGetIi(0x1df)`, `_SettingGetIb(0x1e7)`,
`_SettingGetIi(0x1e0)`, `_SettingGetIf(0xb6)` = `connect_cutoff` into `s8`, and `_SettingGetIi(0xb3)`
= `connect_mode` (only when the caller passes mode < 0; compared against 4 and 2 at
0x24c060–0x24c0ac, and mode selects how candidate pairs are enumerated).

Distance is computed in **double** precision at 0x24c414–0x24c460 (`ldp s,s` / `fcvt d` / `fsub` /
`fmadd` / `fsqrt`, zero-guarded by `fcmp d0,#0.0` plus `fcsel`) and then converted back to f32. A
pair closer than **0.0001 Å** is skipped (`mov w8,#0xb717 / movk w8,#0x38d1` = 1.0e-4, compared at
0x24c464–0x24c474).

The test itself, 0x24c484–0x24c494:

```
s1 = (vdw[i] + vdw[j]) * s13      with s13 = -0.5   (fmov s13, #-0.5 at 0x24c150)
s0 = dist + s1                    accept when s0 <= connect_cutoff
```

so the rule is **`dist <= (vdw_i + vdw_j)/2 + connect_cutoff`** with the radii from `ElementTable`.
Note the method: the lifter's pseudocode rendered that constant as −0.4; the raw instruction says
−0.5, and the raw instruction won.

Then the atomic-number byte at `atom+0x71` picks which limit applies (0x24c498–0x24c4ec): hydrogen on
either side uses `connect_cutoff − 0.2` (so H–C reaches only 1.55 Å with 1.20+1.70); sulfur on either
side uses `connect_cutoff + 0.2` (0.2 appears as `0x3e4ccccd`, added at 0x24c150–0x24c15c and negated
as `0xbe4ccccd` at 0x24c170–0x24c17c); **hydrogen–hydrogen never bonds** (0x24c4b4); and when the
mode byte is ≥1 two atoms must additionally share the same int32 at `atom+0xc` (0x24c4f0–0x24c508). A
third precomputed sum, `connect_cutoff + 2.7` (`0x40200000` = 2.5 added at 0x24c168), is *not* a
sulfur rule — it is used once at 0x24c274 in a search-extent computation whose exact purpose I did
not determine.

Capacity: per-atom remaining bonds are a byte array allocated at 0x24c1b0, filled from
`AtomInfoGetExpectedValence` @0x1aee24 clamped by `csel w8,#6,w0,lt` at 0x24c1dc–0x24c1e4 — so a
negative valence becomes a cap of **6** — decremented per accepted bond at 0x24c72c–0x24c75c with
saturation at 0xfe. Water and polymer tests are called *inside* the loop (0x1ab420 at 0x24c590,
0x1ab54c at 0x24c5e4/0x24c60c), so connectivity is filtered by residue class, not distance alone.

`AtomInfoGetExpectedValence` @0x1aee24 dispatches on a selector byte at `AtomInfoType+0x6d`; selector
0 (the ordinary case) indexes a compiled switch whose jump-table bytes are at 0x3dac1c with arm base
0x1aeeb8, and reading the ARM immediates gives H 1, C 4, N 3, O 2, F 1, Na 1, Mg 2, **P −3**,
**S −2**, Cl 1, K 1, Ca 1, Br 1, I 1, everything else −1; selectors 1, 2 and 0xff index the int32
arrays at 0x3dae78, 0x3daedc and 0x3daeb0; the default return is −1 (`mov w0,#0xffffffff` at 0x1aee28).
Negative means "no declared valence", which the clamp turns into 6.

The first draft of the sheet claimed a setting `bonding_vdw_cutoff` with index 3 and default 0.2, and
a rule of the form `(1 − bonding_vdw_cutoff) × 80 %` of the vdW sum. **Both are withdrawn**: no such
row exists, and the real form is the half-sum plus `connect_cutoff` above.

What AXMol ships now (`scene.rs`): `CONNECT_CUTOFF = 0.35`, the half-sum form, the margin chain
(H −0.2, S +0.2, H–H never), the 1e-4 guard, and a fallback — if a file declares almost no
connectivity (`bonds.len() * 4 < n`) the inferred bonds are merged with the file's own, deduped on
(min,max) pairs, and out-of-range endpoints dropped. That fallback exists because `assets/1tii.pdb`
has 5,684 atoms and only 12 `CONECT` records; testing `bonds.is_empty()` never fired, because 12 is
not zero. With the rule in place, 1tii loads as 5,684 atoms → 5,575 bonds and `dist 0 1` measures
1.49 Å, the expected peptide N–Cα length.

## 4. The named colour palette — `observed`

The palette is real and was read, after two wrong conclusions about it. `ColorReset` @0x11be04 holds
20,380 instructions (`ev_8aa7caf423e70a78c742f77759382a01fd536f74bac0f878a43d99f5f5c7fc7b`);
`ColorInit` @0x1308f0 is a 33-instruction wrapper (`ev_40283f55341674c5620dbb7bebc0779c9beb769c9c7951273dd31efed66e0493`).
Each colour is one straight-line region: the name is loaded with `adrp x8,0x3b7000 / add x8,x8,#off`,
inserted into a hash map, and the triple is written as `stur dN,[x19,#-0x20]` (red and green as two
adjacent f32) plus `stur wM,[x19,#-0x18]` (blue, built by `mov`/`movk`). Decoding that stream
recovers **176 names, 149 with a complete triple** (`tools/named_colors.tsv`).

Element colours are a CPK-ish set stored *under element names*: carbon **(0.2, 1.0, 0.2)** — bright
green, not grey; nitrogen **(0.2, 0.2, 1.0)** = #3333FF; oxygen (1.0, 0.3, 0.3); hydrogen
(0.9, 0.9, 0.9); sulfur (0.9, 0.775, 0.25); phosphorus (1.0, 0.502, 0); iron (0.878, 0.4, 0.2); zinc
(0.49, 0.502, 0.69); sodium (0.671, 0.361, 0.949); chlorine (0.122, 0.941, 0.122); plus white, black,
green, blue, gray, orange, pink, purple.

Nitrogen took a specific trap to get right. The staging block at 0x11e9e0–0x11eb7b reads
`mov w8,#0xcd40 / movk w8,#0x3e4c,lsl#16` = 0.2 at 0x11eb38/3c, then **`dup v0.2s, w8`** at 0x11eb4c,
then blue `0x3f800000` = 1.0 stored at 0x11eb64. The `dup` broadcasts *one* f32 into *two* adjacent
slots, so 0.2 fills both red and green; a decoder assuming the value at `[x19,#-0x20]` belongs to red
alone reports nitrogen as (0,0,1). All 15 `dup` sites in `ColorReset` were then audited against their
owning names (nitrogen, hydrogen, tv_blue, tv_orange, density, deepolive, bluewhite, scandium,
vanadium, ruthenium, silver, platinum, mercury, deuterium, pseudoatom) and every one now matches the
shipped table, so nitrogen was the only entry that needed fixing.

Why a byte scan missed the palette entirely: I searched for a contiguous float array indexed by
atomic number. There isn't one — each triple is staged into a 12-byte stack slot and the map is
assembled at run time. Still **not observed**: the element→colour-*name* choice (`ColorReset` maps
name→RGB only; the code deciding that carbon atoms are painted with the colour named `carbon` sits on
the un-decompiled Python side), and four primaries ship as derived — `red` has no staging site in
`ColorReset`, and cyan/yellow/magenta (0x11c734, 0x11c8c4, 0x11cbdc) resist both decoders.

## 5. Residue classes and selection keywords

The keyword list is present as literal strings in `__data` near file offset 8,653,136 (vm 0x840950),
found by searching for `polymer.nucleic`, which occurs exactly once
(`ev_2618cca1c9b7017249157fe466c28db6f1e4bcaa16af5266535a7d80a38d4354`): `fixed`, `fxd.`,
`restrained`, `rst.`, `polymer`, `pol.`, `polymer.protein`, `polymer.nucleic`, `organic`, `org.`,
`inorganic`, `ino.`, `solvent`, `sol.`, `resname`, `resn`, `guide`, `present`, `pr.`, plus class words
`protein`, `prot.`, `nucleic`, `nuc.`, `hydrophobic`, `polar`. Names only — there is no name-to-flag
table beside them, so which constant each keyword tests is **inferred** from the trie functions.

Class membership itself is decided by hardcoded character-comparison trees with no tables and no
string calls; every branch was walked instruction by instruction
(`ev_0e28b8fc633e69a8dac8158434a6cc22744aa0b2182058421dc2c4ba710d1396`,
`ev_4e79406e230763aa2ba043e1e8a045de1ff20d00bee6ff17085e4d8e146904f8`,
`ev_ad51fc013ee9fc27a3240f71786ad12302d011ec83d6cc22c9b845a30cb66b7f`,
`ev_b48f7742a5724af734d6cfa9efc15e7d78ca1390334d3ebf8578f0b8810d4b70`,
`ev_2b3429b0c358dcfb3f159a8b0608f6af88098d7d3755b1f7ca91a27655e57623`).

* `AtomInfoKnownProteinResName` @0x1ab5d4 — a binary trie on the first byte with per-letter nodes:
  A → `c1=='S'` then `[2]-'N'` masked by 0xfd (bits 0 and 2 only, at 0x1ab878: **both** ASN and ASP
  pass, ASX/GLX do not), `c1=='R'`+G ARG, `c1=='L'`+A ALA; C → `[1]=='Y'` and [2] in {S,X} → CYS, CYX;
  G → [2]-'N' masked by 0x881 → GLN/GLU/GLY; H → [2]-'D' masked by 0x9003 → HID/HIE/HIP/HIS; I → ILE;
  L → LEU, LYS; M → MET, MSE (and the shared [2]-compare also accepts MEE); P → `c1=='T'`+`[2]=='R'`
  at 0x1ab8dc → PTR, `c1=='R'` → PRO, `c1=='H'`+E → PHE; S → SER; T → THR/TRP/TYR; V → VAL.
  **27 names**: ALA ARG ASN ASP CYS CYX GLN GLU GLY HID HIE HIP HIS ILE LEU LYS MET MEE MSE PHE PRO
  PTR SER THR TRP TYR VAL. (An earlier summary of mine omitted PTR and said 26.)
* `AtomInfoKnownWaterResName` @0x1ab420 — W+AT → WAT; D+OD → DOD; H → H2O, HOH, **HOD**; S → SPC, SOL;
  T → the bitmask at 0x1ab4c8–0x1ab4e4, `(1<<([1]-'3')) & 0x7fffff & 0xffc00003` with `[1]-'3' <= 0x16`,
  leaving [1] in {'3','4','I'}, then `[2]=='P'` → TIP (any length), T3P, T4P. Ten names, and note it
  tests only the first three characters, which is why "TIP3" and "TIP4" are not separate entries.
* `AtomInfoKnownPNAResName` @0x1ab974 — five `string_view`s read from `__const` 0x4142c0: APN CPN GPN
  TPN IPN. (The id I first cited for this, `ev_22db29e9…`, **does not exist** — a fabricated tail; the
  real record is `ev_b48f7742…`.)
* `AtomInfoKnownNucleicResName` @0x1ab8fc — calls the PNA test first, skips one optional leading 'D'
  (`csel` 0x1ab934), requires `[base]-'A'` masked by 0x18145 = bits {0,2,6,8,19,20} = A C G I T U with
  the name ending there (0x1ab95c) → A C G I T U DA DC DG DI DT DU.
* `AtomInfoKnownPolymerResName` @0x1ab54c — the **union**: protein, then PNA, then any name whose last
  letter is A C G I T U with an optional leading D. So polymer is looser than nucleic, and computing
  it as "protein or nucleic" is wrong.

Every comparison in those tries is against an uppercase ASCII immediate, so the target is
case-sensitive (`observed`); AXMol matches case-insensitively on purpose and says so in its help.

`SelectorClassifyAtoms` @0x326a38 (779 instructions, 973 lines of pseudocode,
`ev_50ae0a105f65b23f8f7473f726d74f17d7c48a2c23a3ed5a65228108f67995d4`) stores one class constant per
atom: 0x08000040 on the residue-name path, 0x10000000 for water at 0x326dcc, and later chooses between
0x20000000 and 0x40000000 at 0x3275bc from two per-residue counters fed by
`ObjectMoleculeIsAtomBondedToName` with the literals `"P"` (0x3a25e1), `"C"` (0x3c8950) and `"OF"`.
That means the target's organic test is a **bonded-neighbour** test, not "the residue contains
carbon". I have not walked the raw disassembly of that region (the pseudocode is mangled by stack-slot
reuse and overlapping `fmov sN,wN` moves), so the row for the filing rule stays `estimated`.

On the app side, the `axmol-select` crate parses the whole grammar but evaluates only topology-only
predicates: `crates/axmol-select/src/lib.rs:425` documents and line 480 returns
`StaticSelectionError::RequiresSceneContext` for object, instance, named, within, around and byres. So
AXMol walks the parsed tree itself in `crates/axmol-app/src/selection.rs` against the live scene, which is what makes
`within`/`around`/`byres`/`named` work. Three grammar gaps are bridged in `normalize_selection()`: the
crate spells the element keyword `element` (lib.rs:627) not PyMOL's `elem`; `/chain` and `.resi`
shorthand are rewritten to `chain C` / `resi 12`; and the crate requires a subject on a distance
predicate (lib.rs:610), so a bare leading `within` gets `all ` prepended while `around` is left alone
(it parses postfix, lib.rs:619). A bare `sel` is not built in: `main.rs` defines `sel` and `previous`
from the current mask before evaluating each new expression.

## 6. Drawing parameters, and proof that one of them matters — `observed`

AXMol starts from the target's own defaults where it renders them: `stick_radius` 0.25, `line_width`
1.49, `sphere_scale` 1.0, `field_of_view` 20.0, `ambient` 0.14, `direct` 0.45, `reflect` 0.45,
`specular` 1.0, `shininess` 55.0. `Style` carries them and `set <name>` changes them live.

The shininess row is worth singling out, because it started as an unlabelled estimate. The rebuild's
shader had `powf(48.0)` — a number I had made up and never marked — while row 86 of the target's own
table is `shininess` with f32 default **55.0**, and its help text says it "is the specular exponent
for the movable light sources", exactly the role of that `powf` argument. AXMol now stores it in
`Style` and passes it to `shade()` at `raster.rs:195`, with a `set shininess` command and a slider.

That it moves pixels was measured rather than assumed — three renders of one scene at one camera
(1500×1100, `select het` on 1tii), decoded with `tools/pngstats.py`: exponent 5 vs 55 differs in
184,919 of 1,650,000 pixels with a largest channel delta of 83; 55 vs 200 differs in 21,359 pixels,
delta 51; lit-pixel counts 211,852 / 209,728 / 209,728; PNG sizes 1,016,189 / 926,429 / 915,538 bytes.
So a lower exponent spreads the highlight over ~2,124 more pixels, while 55 and 200 light an identical
set and differ only in brightness. A method note, since this measurement first came out different: an
earlier run used a pre-wiring binary and a home-made PNG decoder that silently failed on
Adam7-interlaced output (colour type 6, interlace flag 1) and reported 0 bright pixels. The claim I
made from that — "a lower exponent pushes more pixels to white" — was wrong; no pixel in any of the
three renders exceeds 200 on all three channels.

## 7. Capturing a frame without the compositor — `observed`

The recipe that works with eframe 0.36.2 on this machine, where the window system often never answers
an eframe `Screenshot` request: in `--screenshot` mode only, install `opts.event_loop_builder` with a
`cfg(target_os = "macos")` winit hook calling `with_activate_ignoring_other_apps(false)` and
`with_activation_policy(ActivationPolicy::Accessory)`; count ticks in `logic()`; at tick ≥ 120 with the
texture uploaded send `ViewportCommand::Screenshot`; on `Event::Screenshot` write the PNG and send
`ViewportCommand::Close`.

Two fixes were needed. The wait for a grab is now wall-clock (`shot_deadline = Instant::now() + 2 s`,
`main.rs:1022`) instead of a tick count, because an idle window repaints thousands of times a second,
so a 1200-tick guard elapses in about 0.2 s and fires before any grab could arrive. And when the
deadline passes with no image the app no longer fails: it logs `grab unavailable, rendering frame
instead` and calls `write_viewport_png`, which re-renders the same scene through the same rasteriser the
viewport uses and needs no compositor round-trip. Verified: `--screenshot` on `assets/1tii.pdb` printed
the fallback line and wrote 909,587 bytes at 1500×1100 with 248,703 bright byte samples.

Two traps recorded. eframe 0.36.2 never reads `ViewportBuilder.active`, so `viewport.active = Some(false)`
alone does nothing — the winit hook is the part that works (Accessory also hides the Dock icon while
capturing). And the honest limit: a self-rendered image is AXMol's own rasterisation, not a grab of what
the compositor showed. `tools/test_screenshot.py` checks the first: System Events never reported
`axmol-desktop-app` as frontmost during a capture while TextEdit was frontmost, exit code 0, and
`shots/focus_test.png` came out 1,641,553 bytes, 2400×1560, bitdepth 8, colour type 6, 1,496,089 bright
pixels.

## 8. What the app measures about itself — `observed`

Selection counts on `assets/1tii.pdb` (5,684 atoms, 5,575 bonds) were run headless with `--run` and each
cross-checked against the file's own fixed PDB columns with `awk`, because self-consistency alone proves
nothing: `elem C` 3405, `elem N` 956, `elem O` 1278, `elem S` 45 (those four sum to 5684 — every atom);
`protein` 5469 = the ATOM record count; `het` 215 = the HETATM count, all HOH; `solvent` and `water` 215;
`organic` 5469; `ions` 0; `chain C` 290; `resi 5-15 and elem C` 331; `byres elem S` 336; `all within
4/5/10/100 of chain A` 1641 / 1739 / 2964 / 5684; `chain A around 5` 260, and 1479 + 260 = 1739, which
confirms `around` excludes the source while `within` keeps it; `invert` after `select chain A` 4205 =
5684 − 1479; `within 4 of chain B` 0, correct because column 22 holds only space, A, C, D–H.

Auditing the console against **its own help text** found six commands advertised but not implemented, all
answering `unknown command`: `demo`, `unselect`, `invert`, `view`, `centre`, `log`. All six are now
implemented and verified headless — `demo` reloads the bundled structure, `unselect` clears the mask,
`invert` complements it (the 4205 arithmetic above), `view front/rear/left/right/top/bottom` sets yaw and
pitch and refits (`view top` → yaw 0 pitch 90), `centre` zeroes the pan, `log` dumps the buffered lines to
stderr. The lesson, repeated here because it is the third such bug: read the help string as a checklist and
run each command, rather than trusting that a command list written earlier matches the `match` arms.

The fixture suite holds: six bond fixtures on the decompiled rule — `near` 1 bond, `far` 0, `hyd` 0
(1.70 Å C–H is beyond the hydrogen-penalised limit), `hh` 0 (hydrogen–hydrogen never bonds), `dup` 0,
`sul` 1 (2.30 Å S–S bonds *only* because of the +0.2 sulfur bonus over a 2.1 limit) — plus the water
fixture `wat_probe`, which is **6 atoms and 0 bonds**: its atoms are 3 Å apart on purpose, since that
fixture tests class naming, not connectivity. What it does prove is that `--run "select solvent"` reports
4 atoms — exactly the four single-atom residues named TIP, HOD, T4P and SOL of the six, DOH and XXX
correctly refused — which is the behaviour of the observed three-character water rule. (My working notes
said this fixture gave 5 bonds; that was wrong.) Bundled fixtures live in `crates/axmol-app/assets/`. The `--open` option reads the supplied path relative to the working directory or accepts an absolute path. Use `atoms` to list atoms.

## 9. Where I was wrong, and what fixed it — `observed`

Keeping the failures next to the conclusions, since they are the part with transfer value.

* **`organic` was the wrong predicate.** I read it as "element is C/H/O/N/S/P", which selected all 5,684
  atoms of 1tii because every water carries an oxygen; and I read `inorganic` as "not organic" (215
  atoms), which swallowed the solvent class. The four-class sentence in `auto_classify_atoms` forbids that.
  AXMol now treats them as a partition — organic = a non-water residue containing carbon, solvent = a
  water residue, inorganic = neither — and proves it on a 9-atom fixture (alanine + HOH + NA + CL + MG)
  where the split comes out 5 + 1 + 3 = 9. What is *still* estimated is which residues the target files
  where, because I read names and one sentence, never the code that fills them (§5).
* **Stale reads, not wrong arithmetic.** Notes here once gave `elem S` 50, `byres` 330, `het` 1101,
  `protein` 4583, `organic` 4583 and `chain C` 1104. Those came from a stale binary plus `grep` matches that
  picked up an echoed command line instead of its result. The `awk` cross-check against the file's own
  columns is what exposed them, and it is why every count in §8 has an independent check.
* **Documented but not implemented.** `MECHANICS.md` recorded the hydrogen–hydrogen exclusion while
  `scene.rs` never had it, so the `hh.pdb` probe bonded a 1.30 Å pair. `bonding_vdw_cutoff` never existed.
  Four helpers (`elements::color_names`, `elements::atomic_mass`, `selection::is_polymer_residue`, and a
  duplicated keyword list in `main.rs`) were dead code, which disproved an earlier claim of mine that the
  app built with no warnings of its own. Wiring them up closed two drift risks rather than just silencing
  warnings: `main.rs` had its own copy of the class-word list, so two paths could disagree about what a
  word means — the same class of bug that broke `organic` — and the polymer arm was computed inline as
  protein-or-nucleic, which differs silently from the observed union rule.
* **Three mistakes the sheet caught** were a `sed` that replaced every row of one name with the first row's
  provenance (caught by the third row disagreeing with its own source), a `wc -l` count of CSV rows that no
  real parser reproduced, and the fabricated evidence id in §5.

## 10. The numbers sheet, and what it promises — `observed`

`mechanics.json` carries a machine-readable `values` sheet: **52 rows**, each with a `name`, a `group`, a
`value` (number, text or boolean) and either a `source` naming the function and address it was read from or
`"estimated": true` — never neither, never a bare reference. Groups: bonding 8, radii 10, selection 8,
colours 7, render 6, valence 5, lighting 5, app behaviour 3. Four rows are `estimated` on purpose: the
background colour, the selection colour, the element→colour-name mapping, and the organic/solvent/inorganic
filing rule. The file is generated by `crates/axmol-app/tools/patch_values_sheet.py`, which raises if a row lacks
provenance and refuses positional argument mixing (an earlier version of that script passed a names list
into `source` by position, which is how bogus rows get written); `mechanics.json` is never hand-edited.

Deliberately **not** in the sheet: `power`, `solvent_radius`, `dot_radius`, `dot_width`, `valence_size`,
`stick_quality`, `depth_cue`, `ray_trace_frames`, `surface_quality`, `transparency`, `connect_mode`. Their
values are observed, but AXMol never reads them, and a sheet that means "the rebuild does this" would be
making a false claim of implementation.

## 11. Every sheet row is now bound to a measured behaviour — `observed`

The check that ran this project's last round said the sheet was readable but *"no runtime
measurement was compared with these values"*, and a number copied into a table is not the same
thing as a program that obeys it. So `crates/axmol-app/src/selftest.rs` (988 lines) turns each of the
sheet rows into a question asked of the built app, and `--selftest` prints one line per row and
exits non-zero if any fails: **54 of 54 checks pass** (53 rows plus a row-count guard, in debug
and in the release binary alike), and `cargo test` runs 4 unit tests over the same code.

The check that ran *that* round then said the sheet was readable and the behaviour measured, but
still *"A source literal or a core-loop self-test alone cannot establish that the build uses"* the
values — in other words, a passing test only proves the test reads the sheet, not the program. So
the parser now lives in its own module, `crates/axmol-app/src/sheet.rs` (431 lines), which bakes the file in
with `include_str!("../mechanics.json")`: the exact JSON the checker reads is inside the
executable. Two commands in the console (`run_command` in `main.rs`) use it while the program runs:

* `> values` prints each group's row count beside the figures this build actually uses — the
  cutoff and the two per-element margins taken from `scene::CONNECT_CUTOFF` and
  `scene::bond_margin`, `elements::max_bonds` and `elements::vdw_radius`, `Style::default()` for
  the render and lighting rows, and for the residue-name rows the sheet's own lists fed back
  through `selection::is_protein_residue` and friends. Measured output, one line each:
  `bonding: 8 rows -> cutoff 0.35 … margin 0.35 plus -0.2 next to a hydrogen, 0.2 next to sulfur`,
  `valence: 5 rows -> max_bonds C/N/O/H/P = 4/3/2/1/6`, `radii: 10 rows -> vdw_radius H/C/N/O =
  1.2/1.7/1.55/1.52`, `selection: 8 rows, 1 estimated -> accepted as compiled: protein 27/27,
  water 10/10, nucleic 12/12, PNA 5/5`, and the total line `values: 53 rows read out of
  mechanics.json compiled into this binary`.
* `> selftest` runs the same measurement as the flag, through the normal command path, and logs
  the tally (`selftest: 54 of 54 checks pass, 0 fail`) plus a line for each failure.

The new 53rd sheet row, *mechanics sheet consumed at run time*, is what carries this claim, and
its check calls `sheet::report()` and looks at the printed text — the group-line count, the row
total, and the cutoff appearing in the bonding line — so the row cannot pass unless the running
program really reads the sheet.

* **Nothing is stubbed.** Each check writes PDB text and hands it to the real importer
  (`axmol_io::import_text` → `Molecule::from_imported`), so the bonding, radii, valence and
  selection rows are measured through the same path a loaded structure takes, not through a
  test-only copy of the maths. Pixel rows go through `raster::render` and read back the RGBA8,
  depth-free buffer and the per-pick id buffer the window shows.
* **Numbers are measured at their edges, not admired.** A pair is placed just inside the distance
  the rule allows and just outside it (`limit - 0.01` must bond, `limit + 0.01` must not), so a
  build that ignored the radii, the cutoff or the per-element margin would fail rather than pass by
  luck. That is what proves C–C really stops at 2.05 Å, H–C at 1.60 Å (−0.20 off the plain cutoff)
  and S–C at 2.30 Å (+0.20), and why the row values −0.2 and +0.2 are the *offsets*, the margins
  over the half-sum being 0.15 and 0.55.
* **The capacity clamp is a measurement.** One centre atom is offered 8 neighbours placed as far
  apart as the count allows (triangle, tetrahedron, trigonal bipyramid, octahedron, cube corners,
  always ≥1.15 r so neighbours never bond to each other) and each atom gets its own residue number,
  so no same-residue rule can hide a bond. Carbon keeps **4** of 8, hydrogen **1** of 4, and
  elements with no declared valence reach the clamp's **6**, which is the row's number.
* **Brackets where the format is coarse.** PDB columns name a distance to three decimals, so the
  1e-4 minimum-separation row is bracketed — coincident atoms give 0 bonds, while the smallest gap
  the columns can express (0.001 Å) does bond. The claim tested is that the guard sits at or below
  what the format can express, which is all the fixture can prove.
* **The background row reads pixels.** A frame rendered on black has corner bytes `[0,0,0]` and one
  on white `[255,255,255]`, so the exported PNG is this program's own render, not a grab of whatever
  sat behind the window. Four rows stay labelled `estimated` and are checked as claims about the
  build (that the app ships those defaults), not as copies of the target.
* **The suite was tested against deliberately wrong code**, because a green suite that measures
  nothing is the failure mode here. Setting the cutoff to 0.45 broke 1 row; using the *full* van der
  Waals sum instead of the half broke **5**; deleting the hydrogen–hydrogen guard broke its row with
  `hh.pdb 1, forced pair true`. Reverted, and the file is back byte-for-byte.

Two things the self-test caught were bugs in the test itself, and both are worth keeping: a
misaligned `ATOM` record (columns 13 and 23 must be spaces) made every generated atom read back as
element 0, so the first run "proved" four identical-looking radii and a bond rule with no element
dependence; and comparing the sheet's `0.35` against the code's `f32` with `==` failed on a float
that is really 0.35000000596. The fixes were a `generated_atoms_keep_their_columns` unit test and a
tolerance, not a looser expectation.

### Appendix: the run that produced the tally

`./target/release/axmol-desktop-app --selftest`, exit code 0, 55 lines:

```
ok   bonding/bond detection rule: half-sum plus the cutoff, per pair: C-C bonds up to 2.05 A, C-N 1.97 A, O-S 2.21 A, and not past that
ok   bonding/connect_cutoff: scene::CONNECT_CUTOFF = 0.35: C-C bonds at 2.00 A, not at 2.30 A
ok   bonding/vdW half-sum factor: C-C at 3.40 A (the full sum) does not bond; H-C stops at 1.60 A, a different place again
ok   bonding/minimum pair separation skipped: 0.000 A gives 0 bonds while the smallest gap the columns can express, 0.001 A, does bond - the row's 0.0001 sits at or below that
ok   bonding/hydrogen margin: H-C stops at 1.60 A, -0.20 off the plain cutoff, as the row says
ok   bonding/sulfur margin: S-C reaches 2.30 A, +0.20 off the plain cutoff, as the row says
ok   bonding/hydrogen-hydrogen bonds: hh.pdb gives 0 bonds, a 0.10 A H-H pair never bonds, dup.pdb 0
ok   bonding/bond capacity clamp: 8 nitrogen neighbours: carbon takes 4 (its valence), phosphorus 6 (the clamp)
ok   valence/expected valence carbon: carbon takes 4 bonds out of 8 neighbours offered at 1.87 A
ok   valence/expected valence nitrogen: nitrogen takes 3 bonds out of 8 neighbours offered at 1.80 A
ok   valence/expected valence oxygen: oxygen takes 2 bonds out of 8 neighbours offered at 1.78 A
ok   valence/expected valence hydrogen: hydrogen takes 1 bonds out of 4 neighbours offered at 1.50 A
ok   valence/expected valence phosphorus: phosphorus takes 6 bonds out of 8 neighbours offered at 1.92 A
ok   radii/van der Waals radius H: H drawn at 1.2 A
ok   radii/van der Waals radius C: C drawn at 1.7 A
ok   radii/van der Waals radius N: N drawn at 1.55 A
ok   radii/van der Waals radius O: O drawn at 1.52 A
ok   radii/van der Waals radius F: F drawn at 1.47 A
ok   radii/van der Waals radius P: P drawn at 1.8 A
ok   radii/van der Waals radius S: S drawn at 1.8 A
ok   radii/van der Waals radius Cl: Cl drawn at 1.75 A
ok   radii/van der Waals radius Fe: Fe drawn at 1.8 A
ok   radii/van der Waals radius Zn: Zn drawn at 1.39 A
ok   render/stick_radius: Style.stick_radius = 0.25
ok   render/sphere_scale: Style.sphere_scale = 1
ok   render/line_width: Style.line_width = 1.4900000095367432
ok   render/field_of_view: Camera.fov_deg = 20
ok   render/background colour [estimated]: Style default [0.0, 0.0, 0.0], which the rasteriser clears to
ok   render/selection colour [estimated]: Style default [0.8999999761581421, 0.8999999761581421, 0.25], which the rasteriser clears to
ok   lighting/ambient: Style.ambient = 0.14000000059604645
ok   lighting/direct: Style.direct = 0.44999998807907104
ok   lighting/reflect: Style.reflect = 0.44999998807907104
ok   lighting/specular: Style.specular = 1
ok   lighting/shininess: Style.shininess = 55
ok   colours/carbon colour: named_color("carbon") = [0.20000000298023224, 1, 0.20000000298023224]
ok   colours/nitrogen colour: named_color("nitrogen") = [0.20000000298023224, 0.20000000298023224, 1]
ok   colours/oxygen colour: named_color("oxygen") = [1, 0.30000001192092896, 0.30000001192092896]
ok   colours/hydrogen colour: named_color("hydrogen") = [0.8999999761581421, 0.8999999761581421, 0.8999999761581421]
ok   colours/sulfur colour: named_color("sulfur") = [0.8999999761581421, 0.7749999761581421, 0.25]
ok   colours/named colours with a decoded triple: 152 palette rows shipped, 149 of them read from a decoded triple
ok   colours/element to colour-name mapping [estimated]: all 10 names resolve in the palette and `color` accepts them; C, N, O, H and S atoms are drawn in theirs
ok   selection/protein residue names accepted: all 27 protein names accepted (ALA ...), ZZQQX/LIG/UNK refused
ok   selection/water residue names accepted: all 10 water names accepted (DOD ...), ZZQQX/LIG/UNK refused
ok   selection/nucleic residue names accepted: all 12 nucleic names accepted (A ...), ZZQQX/LIG/UNK refused
ok   selection/PNA residue names accepted: all 5 PNA names accepted (APN ...), ZZQQX/LIG/UNK refused
ok   selection/polymer class: the union holds: a protein name, a PNA name and a D-prefixed base pass, a ligand name does not
ok   selection/residue-name case handling: "ala" and "hOh" match, as the row says
ok   selection/distance unit: near.pdb atoms 2 units apart measure 2
ok   selection/organic / solvent / inorganic split [estimated]: 5 organic + 1 solvent + 3 inorganic = 9 atoms, each in exactly one class (the 1 waters are the solvent)
ok   app behaviour/bond inference when a file is sparse: 12 declared connections, 5684 atoms: 4*12 < 5684 fired, giving 5575 bonds
ok   app behaviour/CPU rasteriser: 76800 bytes of RGBA8 for a 160x120 frame, 238 pixels drawn, pick ids present
ok   app behaviour/mechanics sheet consumed at run time: the app's own values command printed 8 group lines over 53 rows, the bonding line carries cutoff 0.35 from scene.rs
ok   app behaviour/background capture method: 238 pixels lift off a black background and 238 off a white one, and the frame's corner reads [0, 0, 0] then [255, 255, 255] - the style's own colours, so the saved PNG is this render
ok   sheet/row count matches this module: 53 rows in the sheet, 53 bound by selftest.rs
selftest: 54 of 54 checks pass, 0 fail
```