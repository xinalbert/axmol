//! Scene-aware selection evaluation.
//!
//! The `axmol-select` crate parses the grammar. It can also evaluate a handful
//! of topology-only predicates, but it needs stable atom keys for that, and the
//! app's render view stores only display fields. So this module evaluates the
//! parsed tree itself, directly against [`crate::scene::Molecule`] — which lets
//! it support the coordinate-dependent operators (`within`, `around`, `byres`)
//! the crate hands back as `RequiresSceneContext`, plus PyMOL-style keywords
//! (`elem`, `resi`, `name`, `polymer`, `het`, `organic`, `and/or/not`).
//!
//! A selection is a `Vec<bool>` indexed by atom slot, matching
//! [`crate::scene::Molecule::selected`].

use std::collections::HashMap;

use axmol_select::SelectionExpr;

use crate::scene::Molecule;

/// Selections the app remembers by name (`create mysel, <expr>`).
#[derive(Default)]
pub struct SelStore {
    named: HashMap<String, Vec<bool>>,
}

impl SelStore {
    pub fn define(&mut self, name: &str, mask: Vec<bool>) {
        self.named.insert(name.to_ascii_lowercase(), mask);
    }

    pub fn get(&self, name: &str) -> Option<&Vec<bool>> {
        self.named.get(&name.to_ascii_lowercase())
    }
}

/// One residue of one chain — the unit `byres` expands over.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct ResKey {
    chain: char,
    number: i32,
}

/// Evaluates `expr` against the render view `mol`.
pub fn eval(mol: &Molecule, store: &SelStore, expr: &SelectionExpr) -> Vec<bool> {
    let n = mol.atoms.len();
    let atoms = &mol.atoms;
    match expr {
        SelectionExpr::All => vec![true; n],
        SelectionExpr::None => vec![false; n],
        SelectionExpr::AuthorChain(id) => {
            map(atoms, n, |a| a.chain.to_string().eq_ignore_ascii_case(id))
        }
        SelectionExpr::AuthorResidue(r) | SelectionExpr::LabelResidue(r) => {
            let (lo, hi) = (r.start(), r.end());
            map(atoms, n, |a| a.residue >= lo && a.residue <= hi)
        }
        SelectionExpr::AtomName(name) => map(atoms, n, |a| a.name.eq_ignore_ascii_case(name)),
        SelectionExpr::Element(e) => {
            let z = e.atomic_number().unwrap_or(0);
            if z == 0 {
                // Unknown element: match atoms the loader could not identify.
                map(atoms, n, move |a| a.z == 0)
            } else {
                map(atoms, n, move |a| a.z == z)
            }
        }
        SelectionExpr::Not(inner) => {
            let mut out = eval(mol, store, inner);
            for v in &mut out {
                *v = !*v;
            }
            out
        }
        SelectionExpr::And(l, r) => {
            let mut a = eval(mol, store, l);
            let b = eval(mol, store, r);
            for (x, y) in a.iter_mut().zip(&b) {
                *x &= *y;
            }
            a
        }
        SelectionExpr::Or(l, r) => {
            let mut a = eval(mol, store, l);
            let b = eval(mol, store, r);
            for (x, y) in a.iter_mut().zip(&b) {
                *x |= *y;
            }
            a
        }
        SelectionExpr::Within {
            subject,
            distance_angstrom,
            target,
        } => {
            let s = eval(mol, store, subject);
            let t = eval(mol, store, target);
            let d2 = (*distance_angstrom) as f32 * (*distance_angstrom) as f32;
            // Atoms of the subject that lie within the cutoff of any target atom.
            let mut out = vec![false; n];
            for i in 0..n {
                if !s[i] || !atoms[i].present {
                    continue;
                }
                for j in 0..n {
                    if t[j] && atoms[j].present && dist2(atoms, i, j) <= d2 {
                        out[i] = true;
                        break;
                    }
                }
            }
            out
        }
        SelectionExpr::Around {
            source,
            distance_angstrom,
        } => {
            let s = eval(mol, store, source);
            let d2 = (*distance_angstrom) as f32 * (*distance_angstrom) as f32;
            let mut out = vec![false; n];
            for i in 0..n {
                if s[i] || !atoms[i].present {
                    continue;
                }
                for j in 0..n {
                    if s[j] && atoms[j].present && dist2(atoms, i, j) <= d2 {
                        out[i] = true;
                        break;
                    }
                }
            }
            out
        }
        SelectionExpr::ByResidue(inner) => {
            let base = eval(mol, store, inner);
            let keys: Vec<ResKey> = atoms
                .iter()
                .map(|a| ResKey {
                    chain: a.chain,
                    number: a.residue,
                })
                .collect();
            let mut out = base.clone();
            for i in 0..n {
                if base[i] {
                    let k = keys[i];
                    for j in 0..n {
                        if keys[j] == k {
                            out[j] = true;
                        }
                    }
                }
            }
            out
        }
        SelectionExpr::Object(name) => {
            // The rebuild keeps one molecule per loaded name.
            if name.eq_ignore_ascii_case(&mol.name) {
                vec![true; n]
            } else {
                vec![false; n]
            }
        }
        SelectionExpr::Instance(_) => vec![true; n],
        SelectionExpr::Named(name) => named(mol, store, name),
    }
}

/// Resolves a bare word the parser could not match to a keyword predicate.
fn named(mol: &Molecule, store: &SelStore, name: &str) -> Vec<bool> {
    let n = mol.atoms.len();
    if let Some(m) = store.get(name)
        && m.len() == n
    {
        return m.clone();
    }
    keyword_mask(mol, &name.to_ascii_lowercase())
}

fn map(
    atoms: &[crate::scene::AtomView],
    n: usize,
    f: impl Fn(&crate::scene::AtomView) -> bool,
) -> Vec<bool> {
    let mut out = Vec::with_capacity(n);
    for a in atoms.iter().take(n) {
        out.push(f(a));
    }
    out.resize(n, false);
    out
}

fn dist2(atoms: &[crate::scene::AtomView], i: usize, j: usize) -> f32 {
    let a = atoms[i].pos;
    let b = atoms[j].pos;
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Standard amino-acid residues plus the modified and alias forms the target
/// accepts. Transcribed branch by branch from `AtomInfoKnownProteinResName`
/// @0x1ab5d4 in `_cmd.cpython-311-darwin.so`: a binary trie on the first
/// character with per-letter nodes, three of which are bitmasks on the third
/// character (`0xfd` for AS{N,P}, `0x881` for GL{N,U,Y}, `0x9003` for
/// HI{D,E,P,S}); the M node accepts MET/MEE/MSE and the P node PHE/PRO/PTR. See MECHANICS.md section 4; evidence
/// `ev_0e28b8fc633e69a8dac8158434a6cc22744aa0b2182058421dc2c4ba710d1396`.
/// Label: observed. The target compares uppercase ASCII only (case-sensitive);
/// we match case-insensitively on purpose so lowercase input still works.
pub fn is_protein_residue(name: &str) -> bool {
    const AA: [&str; 27] = [
        "ALA", "ARG", "ASN", "ASP", "CYS", "CYX", "GLN", "GLU", "GLY", "HID", "HIE", "HIP", "HIS",
        "ILE", "LEU", "LYS", "MET", "MEE", "MSE", "PHE", "PRO", "PTR", "SER", "THR", "TRP", "TYR",
        "VAL",
    ];
    AA.iter().any(|a| a.eq_ignore_ascii_case(name))
}

/// Water and the common water models, from `AtomInfoKnownWaterResName`
/// @0x1ab420 (MECHANICS.md section 4). Label: observed.
pub fn is_water_residue(name: &str) -> bool {
    crate::elements::WATER_RESIDUES
        .iter()
        .any(|w| w.eq_ignore_ascii_case(name))
}

/// Is this atom part of a residue whose name is an element symbol, i.e. a free
/// ion rather than a bonded group? `organic` excludes those too.
pub fn is_ion(residue_name: &str, symbol: &str) -> bool {
    let r = residue_name.trim();
    !r.is_empty() && r.len() <= 2 && r.len() == symbol.len() && r.eq_ignore_ascii_case(symbol)
}

/// Synthetic-DNA residue names: the five string views `AtomInfoKnownPNAResName`
/// @0x1ab974 reads straight out of `__const` 0x4142c0. Label: observed.
pub fn is_pna_residue(name: &str) -> bool {
    const PNA: [&str; 5] = ["APN", "CPN", "GPN", "TPN", "IPN"];
    PNA.iter().any(|p| p.eq_ignore_ascii_case(name))
}

/// Nucleic-acid residues, from `AtomInfoKnownNucleicResName` @0x1ab8fc: it
/// first calls the PNA test, then skips one optional leading `D` (the `csel` at
/// 0x1ab934) and requires the next character to land on a bit of the mask
/// 0x00180145 (bits 0,2,6,8,19,20 = A C G I T U) with the name ending right
/// there (`ldrb w8,[x8,#1]` / `cbz` at 0x1ab95c). So exactly A C G I T U and
/// DA DC DG DI DT DU, plus the five PNA names. See MECHANICS.md section 4;
/// evidence `ev_ad51fc013ee9fc27a3240f71786ad12302d011ec83d6cc22c9b845a30cb66b7f`.
/// Label: observed.
pub fn is_nucleic_residue(name: &str) -> bool {
    is_pna_residue(name) || is_nucleic_base(name)
}

/// The shared optional-`D` + single-base-letter test used by both the nucleic
/// and the polymer predicates.
fn is_nucleic_base(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    let base = up.strip_prefix('D').unwrap_or(&up);
    matches!(base, "A" | "C" | "G" | "I" | "T" | "U")
}

/// `polymer` in the target: `AtomInfoKnownPolymerResName` @0x1ab54c calls the
/// protein test, then the PNA test, then the *same* optional-`D` base-letter
/// block as the nucleic function - so polymer = protein + nucleic, with no
/// extra names. Label: observed.
pub fn is_polymer_residue(name: &str) -> bool {
    is_protein_residue(name) || is_nucleic_residue(name)
}

/// Does this word name a class rather than a saved selection? Kept next to
/// `keyword_mask` so the two can never drift apart again.
pub fn is_keyword(lw: &str) -> bool {
    matches!(
        lw,
        "all"
            | "none"
            | "protein"
            | "polymer"
            | "pol."
            | "poly"
            | "polymer.protein"
            | "polymer.nucleic"
            | "organic"
            | "org."
            | "inorganic"
            | "ino."
            | "solvent"
            | "sol."
            | "water"
            | "ions"
            | "ion"
            | "het"
            | "hetatm"
    )
}

/// The keyword selections, defined once so the same word means the same thing
/// whether it reaches the evaluator as a `Named` node or as a bare word.
///
/// The set of names, and each one's short form with a trailing dot, is
/// `observed` in the target: `__data` holds a run of selector keywords reading
/// `fixed`, `fxd.`, `restrained`, `rst.`, `polymer`, `pol.`, `polymer.protein`,
/// `polymer.nucleic`, `organic`, `org.`, `inorganic`, `ino.`, `solvent`, `sol.`,
/// `guide`, `present`, `pr.`, `resname`, `resn`. What each one *computes* is
/// `derived`/`estimated` — only the names were read, not their code paths. The
/// existence of both `organic` and `inorganic` is what says `organic` cannot
/// simply mean "carbon/nitrogen/oxygen/…": on that reading every water oxygen
/// would be organic and the second class would select nothing.
pub fn keyword_mask(mol: &Molecule, lw: &str) -> Vec<bool> {
    let n = mol.atoms.len();
    // The target's own setting help (`auto_classify_atoms`) says atoms are
    // classified as polymer, organic, solvent *or* inorganic - four separate
    // classes, so inorganic cannot just be the negation of organic. AXMol
    // derives the same split from the residue contents: a residue holding
    // carbon is organic, water is solvent, and anything else (ions, metals) is
    // inorganic. `derived`.
    use std::collections::HashSet;
    let mut has_carbon: HashSet<(char, i32, String)> = HashSet::new();
    for a in &mol.atoms {
        if a.symbol == "C" {
            has_carbon.insert((a.chain, a.residue, a.residue_name.to_ascii_uppercase()));
        }
    }
    let organic = |a: &crate::scene::AtomView| -> bool {
        !is_water_residue(&a.residue_name)
            && has_carbon.contains(&(a.chain, a.residue, a.residue_name.to_ascii_uppercase()))
    };
    let solvent = |a: &crate::scene::AtomView| is_water_residue(&a.residue_name);
    match lw {
        "all" => vec![true; n],
        "none" => vec![false; n],
        "protein" | "polymer.protein" => {
            map(&mol.atoms, n, |a| is_protein_residue(&a.residue_name))
        }
        "polymer.nucleic" => map(&mol.atoms, n, |a| is_nucleic_residue(&a.residue_name)),
        "polymer" | "pol." | "poly" => map(&mol.atoms, n, |a| is_polymer_residue(&a.residue_name)),
        "organic" | "org." => map(&mol.atoms, n, organic),
        "inorganic" | "ino." => map(&mol.atoms, n, |a| !organic(a) && !solvent(a)),
        "solvent" | "sol." | "water" => map(&mol.atoms, n, solvent),
        "ions" | "ion" => map(&mol.atoms, n, |a| is_ion(&a.residue_name, &a.symbol)),
        "het" | "hetatm" => map(&mol.atoms, n, |a| !is_protein_residue(&a.residue_name)),
        _ => vec![false; n],
    }
}
