//! Scene-aware selection evaluation.
//!
//! The `axmol_app::select` module parses the grammar. It can also evaluate a handful
//! of topology-only predicates, but it needs stable atom keys for that, and the
//! app's render view stores only display fields. So this module evaluates the
//! parsed tree itself, directly against [`crate::scene::Molecule`] — which lets
//! it support the coordinate-dependent operators (`within`, `around`, `byres`)
//! the crate hands back as `RequiresSceneContext`, plus PyMOL-style keywords
//! (`elem`, `resi`, `name`, `polymer`, `het`, `organic`, `and/or/not`).
//!
//! A selection is a `Vec<bool>` indexed by atom slot, matching
//! [`crate::scene::Molecule::selected`].

use std::collections::{HashMap, HashSet};

use axmol_app::select::SelectionExpr;

use crate::scene::Molecule;

/// Selections the app remembers by name (`create mysel, <expr>`).
#[derive(Default)]
pub struct SelStore {
    pub(super) named: HashMap<String, Vec<bool>>,
}

impl SelStore {
    pub fn define(&mut self, name: &str, mask: Vec<bool>) {
        self.named.insert(name.to_ascii_lowercase(), mask);
    }

    pub fn get(&self, name: &str) -> Option<&Vec<bool>> {
        self.named.get(&name.to_ascii_lowercase())
    }
}

/// Evaluates `expr` against the render view `mol`.
pub fn eval(mol: &Molecule, store: &SelStore, expr: &SelectionExpr) -> Vec<bool> {
    let atom_count = mol.atoms.len();
    let atoms = &mol.atoms;
    match expr {
        SelectionExpr::All | SelectionExpr::Instance(_) => vec![true; atom_count],
        SelectionExpr::None => vec![false; atom_count],
        SelectionExpr::AuthorChain(id) => {
            map(atoms, atom_count, |a| a.chain_id.eq_ignore_ascii_case(id))
        }
        SelectionExpr::AuthorResidue(r) | SelectionExpr::LabelResidue(r) => {
            let (lo, hi) = (r.start(), r.end());
            map(atoms, atom_count, |a| a.residue >= lo && a.residue <= hi)
        }
        SelectionExpr::AtomName(name) => {
            map(atoms, atom_count, |a| a.name.eq_ignore_ascii_case(name))
        }
        SelectionExpr::ResidueName(name) => map(atoms, atom_count, |a| {
            a.residue_name.eq_ignore_ascii_case(name)
        }),
        SelectionExpr::Element(e) => {
            // The loader stores unrecognized elements with atomic number zero.
            let atomic_number = e.atomic_number().unwrap_or(0);
            map(atoms, atom_count, |atom| atom.z == atomic_number)
        }
        SelectionExpr::Not(inner) => {
            let mut out = eval(mol, store, inner);
            for v in &mut out {
                *v = !*v;
            }
            out
        }
        SelectionExpr::And(left, right) => {
            let mut mask = eval(mol, store, left);
            for (selected, other) in mask.iter_mut().zip(eval(mol, store, right)) {
                *selected &= other;
            }
            mask
        }
        SelectionExpr::Or(left, right) => {
            let mut mask = eval(mol, store, left);
            for (selected, other) in mask.iter_mut().zip(eval(mol, store, right)) {
                *selected |= other;
            }
            mask
        }
        SelectionExpr::Within {
            subject,
            distance_angstrom,
            target,
        } => {
            let subject_mask = eval(mol, store, subject);
            let target_mask = eval(mol, store, target);
            let cutoff = cutoff_squared(*distance_angstrom);
            // Atoms of the subject that lie within the cutoff of any target atom.
            let mut out = vec![false; atom_count];
            for i in 0..atom_count {
                if !subject_mask[i] || !atoms[i].present {
                    continue;
                }
                for j in 0..atom_count {
                    if target_mask[j] && atoms[j].present && dist2(atoms, i, j) <= cutoff {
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
            let source_mask = eval(mol, store, source);
            let cutoff = cutoff_squared(*distance_angstrom);
            let mut out = vec![false; atom_count];
            for i in 0..atom_count {
                if source_mask[i] || !atoms[i].present {
                    continue;
                }
                for j in 0..atom_count {
                    if source_mask[j] && atoms[j].present && dist2(atoms, i, j) <= cutoff {
                        out[i] = true;
                        break;
                    }
                }
            }
            out
        }
        SelectionExpr::ByResidue(inner) => {
            let mut mask = eval(mol, store, inner);
            expand_residues(mol, &mut mask);
            mask
        }
        SelectionExpr::Object(name) => {
            // The rebuild keeps one molecule per loaded name.
            if name.eq_ignore_ascii_case(&mol.name) {
                vec![true; atom_count]
            } else {
                vec![false; atom_count]
            }
        }
        SelectionExpr::Named(name) => named(mol, store, name),
    }
}

pub fn expand_residues(mol: &Molecule, mask: &mut [bool]) {
    let residues: HashSet<_> = mol
        .atoms
        .iter()
        .zip(mask.iter())
        .filter_map(|(atom, &selected)| selected.then_some(atom.residue_key))
        .collect();
    for (atom, included) in mol.atoms.iter().zip(mask) {
        *included = residues.contains(&atom.residue_key);
    }
}

/// Resolves a bare word the parser could not match to a keyword predicate.
fn named(mol: &Molecule, store: &SelStore, name: &str) -> Vec<bool> {
    if name.eq_ignore_ascii_case("sele") {
        return mol.selected.clone();
    }
    let n = mol.atoms.len();
    if let Some(m) = store.get(name)
        && m.len() == n
    {
        return m.clone();
    }
    if name.eq_ignore_ascii_case("ca") {
        return map(&mol.atoms, n, |a| a.name.eq_ignore_ascii_case("CA"));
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

#[expect(
    clippy::cast_possible_truncation,
    reason = "the cutoff uses the same f32 precision as desktop atom positions"
)]
fn cutoff_squared(distance_angstrom: f64) -> f32 {
    let distance = distance_angstrom as f32;
    distance * distance
}

fn dist2(atoms: &[crate::scene::AtomView], i: usize, j: usize) -> f32 {
    let a = atoms[i].pos;
    let b = atoms[j].pos;
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

pub use axmol_app::residue_class::{
    is_nucleic_residue, is_pna_residue, is_polymer_residue, is_protein_residue, is_water_residue,
};

/// Is this atom part of a residue whose name is an element symbol, i.e. a free
/// ion rather than a bonded group? `organic` excludes those too.
pub fn is_ion(residue_name: &str, symbol: &str) -> bool {
    let r = residue_name.trim();
    !r.is_empty() && r.len() <= 2 && r.len() == symbol.len() && r.eq_ignore_ascii_case(symbol)
}

/// The built-in class selections resolved from bare words.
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
    let mut has_carbon = HashSet::new();
    for a in &mol.atoms {
        if a.symbol == "C" {
            has_carbon.insert(a.residue_key);
        }
    }
    let organic = |a: &crate::scene::AtomView| -> bool {
        !is_water_residue(&a.residue_name) && has_carbon.contains(&a.residue_key)
    };
    let solvent = |a: &crate::scene::AtomView| is_water_residue(&a.residue_name);
    match lw {
        "all" => vec![true; n],
        "protein" | "polymer.protein" => {
            map(&mol.atoms, n, |a| is_protein_residue(&a.residue_name))
        }
        "polymer.nucleic" => map(&mol.atoms, n, |a| is_nucleic_residue(&a.residue_name)),
        "polymer" | "pol." | "poly" => map(&mol.atoms, n, |a| is_polymer_residue(&a.residue_name)),
        "ligand" => map(&mol.atoms, n, |a| {
            organic(a) && !is_polymer_residue(&a.residue_name)
        }),
        "organic" | "org." => map(&mol.atoms, n, organic),
        "inorganic" | "ino." => map(&mol.atoms, n, |a| !organic(a) && !solvent(a)),
        "solvent" | "sol." | "water" => map(&mol.atoms, n, solvent),
        "ions" | "ion" => map(&mol.atoms, n, |a| is_ion(&a.residue_name, &a.symbol)),
        "het" | "hetatm" => map(&mol.atoms, n, |a| !is_protein_residue(&a.residue_name)),
        _ => vec![false; n],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_selection;
    use axmol_io::{ImportFormat, import_text};

    const CRAMBIN: &str = include_str!("../../axmol-io/tests/fixtures/rcsb/1crn.pdb");

    fn molecule() -> Molecule {
        let imported = import_text(ImportFormat::Pdb, CRAMBIN).unwrap();
        Molecule::from_structure(&imported.structures()[0], 0, "selection fixture")
    }

    #[test]
    fn pymol_selector_aliases_and_boolean_symbols_match_long_forms() {
        let molecule = molecule();
        let store = SelStore::default();
        let evaluate = |expression: &str| {
            let parsed = parse_selection(expression).unwrap();
            eval(&molecule, &store, &parsed)
        };

        assert_eq!(
            evaluate("c. A & i. 1-10 & n. CA"),
            evaluate("chain A and resi 1-10 and name CA")
        );
        assert_eq!(evaluate("r. GLY"), evaluate("resn GLY"));
        assert_eq!(evaluate("n. CA+CB"), evaluate("name CA or name CB"));
        assert_eq!(evaluate("e. C+N"), evaluate("elem C or element N"));
        assert_eq!(
            evaluate("! solvent | water"),
            evaluate("not solvent or water")
        );
        assert_eq!(evaluate("ca"), evaluate("name CA"));
    }

    #[test]
    fn named_selection_ca_takes_precedence_over_the_atom_name_convenience() {
        let molecule = molecule();
        let mut store = SelStore::default();
        let mut explicit = vec![false; molecule.atoms.len()];
        explicit[0] = true;
        store.define("ca", explicit.clone());

        let expression = parse_selection("ca").unwrap();
        assert_eq!(eval(&molecule, &store, &expression), explicit);
    }
}
