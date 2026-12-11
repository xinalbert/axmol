//! Protein backbone selection shared by secondary structure and molecular representations.

use std::collections::BTreeMap;

use axmol_core::{Atom, AtomIndex, ChainKey, CoordinateFrame, Residue, Topology};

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

#[derive(Clone, Copy)]
pub struct Guide<'a> {
    pub ca: usize,
    pub n: Option<usize>,
    pub c: Option<usize>,
    pub o: Option<usize>,
    pub alt: Option<&'a str>,
}

pub fn sort_chain(residues: &mut [&Residue]) -> bool {
    let label = residues
        .iter()
        .all(|residue| sequence(residue, true).0.is_some());
    if label
        || residues
            .iter()
            .all(|residue| sequence(residue, false).0.is_some())
    {
        residues.sort_by_key(|residue| sequence(residue, label));
    }
    label
}

pub fn sequence(residue: &Residue, label: bool) -> (Option<i32>, Option<&str>) {
    let id = if label {
        residue.label_sequence()
    } else {
        residue.auth_sequence()
    };
    (
        id.and_then(axmol_core::ResidueNumber::numeric),
        residue.insertion_code(),
    )
}

pub fn protein_chains(topology: &Topology) -> BTreeMap<ChainKey, Vec<&Residue>> {
    let mut chains = BTreeMap::<_, Vec<_>>::new();
    for residue in topology
        .residues()
        .iter()
        .filter(|r| is_protein_residue(r.name()))
    {
        chains.entry(residue.chain()).or_default().push(residue);
    }
    chains
}

pub type BackboneAtom<'a> = (usize, AtomIndex, &'a Atom);

pub fn protein_atom_slots(topology: &Topology) -> Vec<Vec<BackboneAtom<'_>>> {
    let mut slots = vec![Vec::new(); topology.residues().len()];
    for atom in topology.atoms() {
        let kind = match (atom.name(), atom.element().atomic_number()) {
            ("N", Some(7)) => 0,
            ("CA", Some(6)) => 1,
            ("C", Some(6)) => 2,
            ("O", Some(8)) => 3,
            _ => continue,
        };
        if let Some(atom_slot) = topology.atom_index(atom.key()) {
            slots[atom.residue().get() as usize - 1].push((kind, atom_slot, atom));
        }
    }
    slots
}

pub fn choose_guide<'a>(
    slots: &[BackboneAtom<'a>],
    frame: &CoordinateFrame,
    require_complete: bool,
) -> Option<Guide<'a>> {
    let mut variants = BTreeMap::<Option<&str>, [Option<AtomIndex>; 4]>::new();
    let mut has_peptide_atoms = false;
    for &(kind, slot, atom) in slots {
        has_peptide_atoms |= kind == 0 || kind == 2;
        if frame.present().contains(slot) {
            variants.entry(atom.alternate_location()).or_default()[kind].get_or_insert(slot);
        }
    }
    let shared = variants.get(&None).copied().unwrap_or_default();
    let mut best = None;
    let mut best_score = f32::NEG_INFINITY;
    for (&alt, by_kind) in &variants {
        let [n, ca, c, o] = std::array::from_fn(|kind| by_kind[kind].or(shared[kind]));
        let Some(ca) = ca else { continue };
        if ((has_peptide_atoms || require_complete) && (n.is_none() || c.is_none()))
            || (require_complete && o.is_none())
        {
            continue;
        }
        let score = [n, Some(ca), c, require_complete.then_some(o).flatten()]
            .into_iter()
            .flatten()
            .map(|slot| frame.occupancy(slot).unwrap_or(1.0))
            .sum();
        if score > best_score {
            best_score = score;
            best = Some(Guide {
                ca: ca.get(),
                n: n.map(AtomIndex::get),
                c: c.map(AtomIndex::get),
                o: o.map(AtomIndex::get),
                alt,
            });
        }
    }
    best
}
