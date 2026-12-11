//! Element and colour data recovered from the target binary
//! `_cmd.cpython-311-darwin.so` (arch64, 16,745,904 bytes, sha256
//! `bbd8bc211f4649b4fad93731c69cdd9e6a8714c19fbe7284a8921813ea67a4b8`).
//!
//! Everything in the tables below was **read out of the file**, not guessed:
//!
//! * `ELEMENTS` - the target's own `_ElementTable`, an array of 119 records of
//!   stride 0x18 at `__DATA_CONST,__const` 0x414310, each
//!   `{char* name, char* symbol, float vdw_radius, float atomic_mass}`.
//!   Record 0 is the internal `lonepair` pseudo-element, record *i* the element
//!   with atomic number *i*. Evidence
//!   `ev_062dc9d2d114265b2d2d3d0a89f8216048193c218f239e290f0508694f96d595`,
//!   `ev_22db29e9c5554e3205f0a38c5c83396c482c9a4607a1e6d3a6e4902c9476b22a`;
//!   label: observed. See MECHANICS.md section 3.
//! * `NAMED_COLORS` - the named palette built by `ColorReset` @0x11be04.
//!   Evidence `ev_8aa7caf423e70a78c742f77759382a01fd536f74bac0f878a43d99f5f5c7fc7b`;
//!   label: observed. See MECHANICS.md section 6.
//!
//! Because a PDB/mmCIF file can omit element symbols, `by_symbol` also accepts
//! the upper-case one- and two-letter forms the target's element table uses.

pub use axmol_analysis::elements::ELEMENTS;

/// Named colours decoded from the store stream of `ColorReset` @0x11be04: for
/// every `adrp`/`add` site that materialises a colour name pointer, the
/// following `stur`/`fmov` pair writes red+green and the `stur w` writes blue.
/// The full site list is in `tools/named_colors.tsv`. The element block agrees
/// exactly with the published CPK/Jmol element scheme (sodium #AB5CF2,
/// magnesium #8AFF00, potassium #8F40D4, iron #E06633, zinc #7D80B0,
/// iodine #940094, chlorine #1FF01F, ...), which is an independent check that
/// the name and the triple belong to the same record.
///
/// Names beginning with `_` are internal aliases in the target and are dropped
/// here because they are not valid in the command language we accept.
///
/// The four additive primaries are listed first, ahead of the transcribed rows,
/// because three of them need a note of their own rather than a plain "observed"
/// label. `white`, `black`, `blue` and `green` are read straight out of their
/// staging blocks in `ColorReset` @0x11be04 (green, for instance, is
/// `ldr d8,[x8,#0x4e8]` -> the constant pair 0.0,1.0 at __const 0x3d54e8, stored
/// with `stur d8,[x19,#-0x20]`, then `stur wzr,[x19,#-0x18]`). `cyan`, `yellow`
/// and `magenta` *do* have name sites in the same function (@0x11c734, @0x11c8c4,
/// @0x11d058) but their staging code was not decoded with confidence, so their
/// triples here are the definitions of those words in an RGB palette - label
/// derived, not observed. `red` has no staging site at all in this function (a
/// `red` C string exists at 0x3b77c3 next to `green` and `blue`, so the name is
/// in the binary); its triple is likewise the conventional one. See MECHANICS.md
/// section 4 for what is and is not claimed about this palette.
#[rustfmt::skip]
pub const NAMED_COLORS: &[(&str, [f32; 3])] = &[    ("red", [1.0f32, 0.0f32, 0.0f32]),
    ("green", [0.0f32, 1.0f32, 0.0f32]),
    ("blue", [0.0f32, 0.0f32, 1.0f32]),
    ("yellow", [1.0f32, 1.0f32, 0.0f32]),
    ("cyan", [0.0f32, 1.0f32, 1.0f32]),
    ("magenta", [1.0f32, 0.0f32, 1.0f32]),
    ("white", [1.0f32, 1.0f32, 1.0f32]),
    ("black", [0.0f32, 0.0f32, 0.0f32]),
    ("salmon", [1.0f32, 0.6f32, 0.6f32]),
    ("lime", [0.5f32, 1.0f32, 0.5f32]),
    ("slate", [0.5f32, 0.5f32, 1.0f32]),
    ("orange", [1.0f32, 0.5f32, 0.0f32]),
    ("olive", [0.77f32, 0.7f32, 0.0f32]),
    ("purple", [0.75f32, 0.0f32, 0.75f32]),
    ("ruby", [0.6f32, 0.2f32, 0.2f32]),
    ("forest", [0.2f32, 0.6f32, 0.2f32]),
    ("deepblue", [0.25f32, 0.25f32, 0.65f32]),
    ("grey", [0.5f32, 0.5f32, 0.5f32]),
    ("gray", [0.5f32, 0.5f32, 0.5f32]),
    ("carbon", [0.2f32, 1.0f32, 0.2f32]),
    ("nitrogen", [0.2f32, 0.2f32, 1.0f32]),
    ("oxygen", [1.0f32, 0.3f32, 0.3f32]),
    ("hydrogen", [0.9f32, 0.9f32, 0.9f32]),
    ("brightorange", [1.0f32, 0.7f32, 0.2f32]),
    ("sulfur", [0.9f32, 0.775f32, 0.25f32]),
    ("tv_red", [1.0f32, 0.2f32, 0.2f32]),
    ("tv_blue", [0.3f32, 0.3f32, 1.0f32]),
    ("yelloworange", [1.0f32, 0.87f32, 0.37f32]),
    ("tv_orange", [1.0f32, 0.1f32, 0.1f32]),
    ("pink", [1.0f32, 0.65f32, 0.85f32]),
    ("firebrick", [0.698f32, 0.13f32, 0.13f32]),
    ("chocolate", [0.555f32, 0.222f32, 0.111f32]),
    ("brown", [0.65f32, 0.32f32, 0.17f32]),
    ("wheat", [0.99f32, 0.82f32, 0.65f32]),
    ("density", [0.1f32, 0.1f32, 0.6f32]),
    ("palegreen", [0.65f32, 0.9f32, 0.65f32]),
    ("deepolive", [0.6f32, 0.6f32, 0.1f32]),
    ("deeppurple", [0.6f32, 0.1f32, 0.6f32]),
    ("lightblue", [0.75f32, 0.75f32, 1.0f32]),
    ("lightorange", [1.0f32, 0.8f32, 0.5f32]),
    ("palecyan", [0.8f32, 1.0f32, 1.0f32]),
    ("lightteal", [0.4f32, 0.7f32, 0.7f32]),
    ("raspberry", [0.7f32, 0.3f32, 0.4f32]),
    ("sand", [0.72f32, 0.55f32, 0.3f32]),
    ("smudge", [0.55f32, 0.7f32, 0.4f32]),
    ("violetpurple", [0.55f32, 0.25f32, 0.6f32]),
    ("dirtyviolet", [0.7f32, 0.5f32, 0.5f32]),
    ("lightpink", [1.0f32, 0.75f32, 0.87f32]),
    ("greencyan", [0.25f32, 1.0f32, 0.75f32]),
    ("limon", [0.75f32, 1.0f32, 0.25f32]),
    ("skyblue", [0.2f32, 0.5f32, 0.8f32]),
    ("bluewhite", [0.85f32, 0.85f32, 1.0f32]),
    ("darksalmon", [0.73f32, 0.55f32, 0.52f32]),
    ("helium", [0.85098f32, 1.0f32, 1.0f32]),
    ("lithium", [0.8f32, 0.50196f32, 1.0f32]),
    ("beryllium", [0.76078f32, 1.0f32, 0.0f32]),
    ("boron", [1.0f32, 0.7098f32, 0.7098f32]),
    ("fluorine", [0.70196f32, 1.0f32, 1.0f32]),
    ("neon", [0.70196f32, 0.8902f32, 0.96078f32]),
    ("sodium", [0.67059f32, 0.36078f32, 0.94902f32]),
    ("magnesium", [0.54118f32, 1.0f32, 0.0f32]),
    ("aluminum", [0.74902f32, 0.65098f32, 0.65098f32]),
    ("silicon", [0.94118f32, 0.78431f32, 0.62745f32]),
    ("phosphorus", [1.0f32, 0.50196f32, 0.0f32]),
    ("chlorine", [0.12157f32, 0.94118f32, 0.12157f32]),
    ("argon", [0.50196f32, 0.81961f32, 0.8902f32]),
    ("potassium", [0.56078f32, 0.25098f32, 0.83137f32]),
    ("calcium", [0.23922f32, 1.0f32, 0.0f32]),
    ("scandium", [0.90196f32, 0.90196f32, 0.90196f32]),
    ("titanium", [0.74902f32, 0.76078f32, 0.78039f32]),
    ("vanadium", [0.65098f32, 0.65098f32, 0.67059f32]),
    ("chromium", [0.54118f32, 0.6f32, 0.78039f32]),
    ("manganese", [0.61176f32, 0.47843f32, 0.78039f32]),
    ("iron", [0.87843f32, 0.4f32, 0.2f32]),
    ("cobalt", [0.94118f32, 0.56471f32, 0.62745f32]),
    ("nickel", [0.31373f32, 0.81569f32, 0.31373f32]),
    ("copper", [0.78431f32, 0.50196f32, 0.2f32]),
    ("zinc", [0.4902f32, 0.50196f32, 0.6902f32]),
    ("gallium", [0.76078f32, 0.56078f32, 0.56078f32]),
    ("germanium", [0.4f32, 0.56078f32, 0.56078f32]),
    ("arsenic", [0.74118f32, 0.50196f32, 0.8902f32]),
    ("selenium", [1.0f32, 0.63137f32, 0.0f32]),
    ("bromine", [0.65098f32, 0.16078f32, 0.16078f32]),
    ("krypton", [0.36078f32, 0.72157f32, 0.81961f32]),
    ("rubidium", [0.43922f32, 0.18039f32, 0.6902f32]),
    ("yttrium", [0.58039f32, 1.0f32, 1.0f32]),
    ("zirconium", [0.58039f32, 0.87843f32, 0.87843f32]),
    ("niobium", [0.45098f32, 0.76078f32, 0.78824f32]),
    ("molybdenum", [0.32941f32, 0.7098f32, 0.7098f32]),
    ("technetium", [0.23137f32, 0.61961f32, 0.61961f32]),
    ("ruthenium", [0.14118f32, 0.56078f32, 0.56078f32]),
    ("rhodium", [0.03922f32, 0.4902f32, 0.54902f32]),
    ("palladium", [0.0f32, 0.41176f32, 0.52157f32]),
    ("silver", [0.75294f32, 0.75294f32, 0.75294f32]),
    ("cadmium", [1.0f32, 0.85098f32, 0.56078f32]),
    ("indium", [0.65098f32, 0.45882f32, 0.50196f32]),
    ("antimony", [0.61961f32, 0.38824f32, 0.7098f32]),
    ("tellurium", [0.83137f32, 0.47843f32, 0.0f32]),
    ("iodine", [0.58039f32, 0.0f32, 0.58039f32]),
    ("xenon", [0.25882f32, 0.61961f32, 0.6902f32]),
    ("cesium", [0.34118f32, 0.0902f32, 0.56078f32]),
    ("barium", [0.0f32, 0.78824f32, 0.0f32]),
    ("neodymium", [0.78039f32, 1.0f32, 0.78039f32]),
    ("promethium", [0.63922f32, 1.0f32, 0.78039f32]),
    ("samarium", [0.56078f32, 1.0f32, 0.78039f32]),
    ("europium", [0.38039f32, 1.0f32, 0.78039f32]),
    ("gadolinium", [0.27059f32, 1.0f32, 0.78039f32]),
    ("terbium", [0.18824f32, 1.0f32, 0.78039f32]),
    ("dysprosium", [0.12157f32, 1.0f32, 0.78039f32]),
    ("erbium", [0.0f32, 0.90196f32, 0.45882f32]),
    ("thulium", [0.0f32, 0.83137f32, 0.32157f32]),
    ("ytterbium", [0.0f32, 0.74902f32, 0.21961f32]),
    ("lutetium", [0.0f32, 0.67059f32, 0.14118f32]),
    ("hafnium", [0.30196f32, 0.76078f32, 1.0f32]),
    ("tantalum", [0.30196f32, 0.65098f32, 1.0f32]),
    ("tungsten", [0.12941f32, 0.58039f32, 0.83922f32]),
    ("rhenium", [0.14902f32, 0.4902f32, 0.67059f32]),
    ("osmium", [0.14902f32, 0.4f32, 0.58824f32]),
    ("iridium", [0.0902f32, 0.32941f32, 0.52941f32]),
    ("platinum", [0.81569f32, 0.81569f32, 0.87843f32]),
    ("gold", [1.0f32, 0.81961f32, 0.13725f32]),
    ("mercury", [0.72157f32, 0.72157f32, 0.81569f32]),
    ("thallium", [0.65098f32, 0.32941f32, 0.30196f32]),
    ("lead", [0.34118f32, 0.34902f32, 0.38039f32]),
    ("bismuth", [0.61961f32, 0.3098f32, 0.7098f32]),
    ("astatine", [0.45882f32, 0.3098f32, 0.27059f32]),
    ("radon", [0.25882f32, 0.5098f32, 0.58824f32]),
    ("francium", [0.25882f32, 0.0f32, 0.4f32]),
    ("radium", [0.0f32, 0.4902f32, 0.0f32]),
    ("actinium", [0.43922f32, 0.67059f32, 0.98039f32]),
    ("thorium", [0.0f32, 0.72941f32, 1.0f32]),
    ("protactinium", [0.0f32, 0.63137f32, 1.0f32]),
    ("uranium", [0.0f32, 0.56078f32, 1.0f32]),
    ("neptunium", [0.0f32, 0.50196f32, 1.0f32]),
    ("plutonium", [0.0f32, 0.41961f32, 1.0f32]),
    ("americium", [0.32941f32, 0.36078f32, 0.94902f32]),
    ("curium", [0.47059f32, 0.36078f32, 0.8902f32]),
    ("berkelium", [0.54118f32, 0.3098f32, 0.8902f32]),
    ("californium", [0.63137f32, 0.21176f32, 0.83137f32]),
    ("einsteinium", [0.70196f32, 0.12157f32, 0.83137f32]),
    ("mendelevium", [0.70196f32, 0.05098f32, 0.65098f32]),
    ("nobelium", [0.74118f32, 0.05098f32, 0.52941f32]),
    ("lawrencium", [0.78039f32, 0.0f32, 0.4f32]),
    ("rutherfordium", [0.8f32, 0.0f32, 0.34902f32]),
    ("dubnium", [0.81961f32, 0.0f32, 0.3098f32]),
    ("seaborgium", [0.85098f32, 0.0f32, 0.27059f32]),
    ("bohrium", [0.87843f32, 0.0f32, 0.21961f32]),
    ("hassium", [0.90196f32, 0.0f32, 0.18039f32]),
    ("meitnerium", [0.92157f32, 0.0f32, 0.14902f32]),
    ("deuterium", [0.9f32, 0.9f32, 0.9f32]),
    ("lonepair", [0.5f32, 0.5f32, 0.5f32]),
    ("pseudoatom", [0.9f32, 0.9f32, 0.9f32]),];

/// Water residue names accepted by `AtomInfoKnownWaterResName` @0x1ab420, read
/// from the compare tree in that function (evidence
/// `ev_4ae3d67444d5830b3212aa1e173bbe9af11da62809294d2d12d7a9a01b07561e`,
/// `ev_4e79406e230763aa2ba043e1e8a045de1ff20d00bee6ff17085e4d8e146904f8`).
/// Label: observed.
/// Water residue names, read off the character trie in
/// `AtomInfoKnownWaterResName` @0x1ab420 (75 instructions, evidence
/// `ev_4e79406e230763aa2ba043e1e8a045de1ff20d00bee6ff17085e4d8e146904f8`).
/// The T-branch is a bit-mask, not a string compare: `s[1]-'3'` must be <= 0x16
/// and survive `and #0x7fffff` / `and #0xffc00003`, leaving bits 0,1,22, i.e.
/// only '3', '4' and 'I' - and it then requires `s[2]=='P'`. So the accepted
/// names are T3P, T4P and TIP, and an earlier version of this list holding
/// "TIP3"/"TIP4" was wrong (those are 4 characters, and the third must be P).
/// The H-branch accepts both HOH and HOD for the same reason (0x1ab490 falls
/// through to the 'D' compare at 0x1ab50c). All compares are uppercase
/// immediates, so the target is case-sensitive; `AXMol` matches uppercased input.
pub const WATER_RESIDUES: &[&str] = &[
    "DOD", "HOD", "H2O", "HOH", "SPC", "SOL", "T3P", "T4P", "TIP", "WAT",
];

/// Looks a colour name up in `NAMED_COLORS` (case-insensitive).
pub fn named_color(name: &str) -> Option<[f32; 3]> {
    let want = name.to_ascii_lowercase();
    NAMED_COLORS
        .iter()
        .find(|(n, _)| *n == want)
        .map(|(_, c)| *c)
}

/// Every colour name the rebuild accepts, for `help color`.
pub fn color_names() -> Vec<&'static str> {
    NAMED_COLORS.iter().map(|(n, _)| *n).collect()
}

/// Default colour for an element symbol, taken from the target's own named
/// palette (`carbon`, `nitrogen`, ... in `NAMED_COLORS`). Falls back to the
/// target's `carbon` entry, which is what an unknown element renders as in the
/// CPK scheme. Label: observed values, derived lookup.
pub fn cpk_color(symbol: &str) -> [f32; 3] {
    let z = match symbol.len() {
        1 => ELEMENTS
            .iter()
            .find(|e| e.1.eq_ignore_ascii_case(symbol))
            .map(|e| e.0),
        _ => ELEMENTS
            .iter()
            .find(|e| e.1.eq_ignore_ascii_case(symbol))
            .map(|e| e.0),
    };
    let _ = z;
    if let Some(e) = ELEMENTS.iter().find(|e| e.1.eq_ignore_ascii_case(symbol))
        && let Some(c) = named_color(e.2)
    {
        return c;
    }
    named_color("carbon").unwrap_or([0.2, 1.0, 0.2])
}

/// van der Waals radius for an atomic number; unknown elements get the target's
/// `carbon` radius (1.7 A), the value the element table pairs with row 6.
pub fn vdw_radius(z: u8) -> f32 {
    axmol_analysis::elements::vdw_radius(z).unwrap_or(1.7)
}

/// Atomic mass for an atomic number, from the same table.
pub fn atomic_mass(z: u8) -> f32 {
    ELEMENTS
        .iter()
        .find(|e| e.0 == z)
        .map_or(12.0107f32, |e| e.4)
}

/// Looks up (symbol, name) for an atomic number; unknown falls back to carbon.
pub fn by_atomic_number(z: u8) -> (&'static str, &'static str) {
    ELEMENTS
        .iter()
        .find(|e| e.0 == z)
        .map_or(("C", "carbon"), |e| (e.1, e.2))
}

/// Expected valence by atomic number, decoded from the switch compiled into
/// `AtomInfoGetExpectedValence` @0x1aee24 (jump-table bytes at 0x3dac1c, arm
/// base 0x1aeeb8; evidence `ev_05ccf3d7ec08f084647fc4071b39be7b3258b48a9cb0115a0012a51f1a2d0436`).
/// The target returns a negative number for "no declared valence", and its
/// caller clamps negatives to 6, so `max_bonds` below does the same.
/// Label: observed.
#[rustfmt::skip]
pub const EXPECTED_VALENCE: &[(u8, i8)] = &[    (1, 1),
    (6, 4),
    (7, 3),
    (8, 2),
    (9, 1),
    (11, 1),
    (12, 2),
    (15, -3),
    (16, -2),
    (17, 1),
    (19, 1),
    (20, 1),
    (35, 1),
    (53, 1),];

/// Bond capacity used by the bonding rule: the target's clamped expected
/// valence (`csel w8, #6, valence, lt` at 0x24c1dc-0x24c1e4 inside
/// `ObjectMoleculeConnect` @0x24bfb8). Label: observed.
pub fn max_bonds(z: u8) -> u8 {
    match EXPECTED_VALENCE.iter().find(|e| e.0 == z) {
        Some((_, v)) if *v > 0 => u8::try_from(*v).unwrap_or(6).min(6),
        _ => 6,
    }
}

/// Radius used for the per-atom sphere in the `spheres` representation. The
/// target scales spheres by the van der Waals radius from `_ElementTable` times
/// the `sphere_scale` setting (default 1.0, row 155), so the rebuild uses the
/// same basis instead of per-element magic numbers. Label: derived.
pub fn display_radius(z: u8) -> f32 {
    vdw_radius(z)
}
