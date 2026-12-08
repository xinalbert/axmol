//! Partial charge templates from `AmberTools` 24.8 ff14SB.
//!
//! The companion table retains only charge and hydrogen attachment from
//! openmmforcefields 0edd3bb8111b400db01f0a9666091bf8a9247baf.
//! See ff14sb-license.txt and doi:10.1021/acs.jctc.5b00255.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

use axmol_core::{BondKind, ChainKey, ResidueKey, Topology};

struct Charge {
    name: &'static str,
    value: f32,
    parent: Option<&'static str>,
}

fn templates() -> &'static BTreeMap<&'static str, Vec<Charge>> {
    static TABLE: OnceLock<BTreeMap<&'static str, Vec<Charge>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("ff14sb-charges.txt")
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_ascii_whitespace();
                let residue = fields.next()?;
                let charges = fields
                    .filter_map(|field| {
                        let mut parts = field.split(':');
                        Some(Charge {
                            name: parts.next()?,
                            value: parts.next()?.parse().ok()?,
                            parent: parts.next(),
                        })
                    })
                    .collect();
                Some((residue, charges))
            })
            .collect()
    })
}

pub(super) struct Assignment {
    pub charges: Vec<f32>,
    pub assigned: usize,
}

pub(super) fn assign(topology: &Topology) -> Assignment {
    let mut assignment = Assignment {
        charges: vec![0.0; topology.atoms().len()],
        assigned: 0,
    };
    let mut by_residue = BTreeMap::<ResidueKey, Vec<usize>>::new();
    let mut termini = BTreeMap::<ChainKey, (ResidueKey, ResidueKey)>::new();
    let templates = templates();
    let disulfides: BTreeSet<_> = topology
        .bonds()
        .iter()
        .filter(|bond| bond.kind() == BondKind::Covalent)
        .filter_map(|bond| {
            let first = topology.atom(bond.atom_a())?;
            let second = topology.atom(bond.atom_b())?;
            (first.residue() != second.residue()
                && first.name() == "SG"
                && second.name() == "SG"
                && first.element().atomic_number() == Some(16)
                && second.element().atomic_number() == Some(16))
            .then_some([first.residue(), second.residue()])
        })
        .flatten()
        .collect();
    for residue in topology.residues() {
        if templates.contains_key(residue.name()) || residue.name() == "HIS" {
            termini
                .entry(residue.chain())
                .and_modify(|last| last.1 = residue.key())
                .or_insert((residue.key(), residue.key()));
        }
    }
    for (slot, atom) in topology.atoms().iter().enumerate() {
        by_residue.entry(atom.residue()).or_default().push(slot);
    }
    for (&key, slots) in &by_residue {
        let Some(residue) = topology.residue(key) else {
            continue;
        };
        let mut names = BTreeMap::new();
        for &slot in slots {
            let atom = &topology.atoms()[slot];
            let name = match (atom.name(), atom.element().atomic_number()) {
                ("OT1", Some(8)) => "O",
                ("OT2", Some(8)) => "OXT",
                (name, _) => name,
            };
            names.entry(name).or_insert(slot);
        }
        let name = match residue.name() {
            "CYS" if disulfides.contains(&key) => "CYX",
            "HIS" => match (names.contains_key("HD1"), names.contains_key("HE2")) {
                (true, true) => "HIP",
                (true, false) => "HID",
                _ => "HIE",
            },
            name => name,
        };
        let [first, last] = termini
            .get(&residue.chain())
            .map_or([false, false], |&(first, last)| {
                [key == first && first != last, key == last && first != last]
            });
        let terminal = match [first, last] {
            [true, _] => Some(format!("N{name}")),
            [_, true] => Some(format!("C{name}")),
            _ => None,
        };
        let Some(template) = terminal
            .as_deref()
            .and_then(|key| templates.get(key))
            .or_else(|| templates.get(name))
        else {
            continue;
        };
        for charge in template {
            let slot = names.get(charge.name).or_else(|| match charge.name {
                "H1" if first => names.get("H"),
                "OXT" if last => names.get("O"),
                _ => None,
            });
            if let Some(&slot) = slot {
                assignment.charges[slot] += charge.value;
                assignment.assigned += usize::from(names.get(charge.name) == Some(&slot));
            } else if let Some(&parent) = charge.parent.and_then(|name| names.get(name)) {
                assignment.charges[parent] += charge.value;
            }
        }
    }
    assignment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implicit_hydrogen_charges_are_folded_and_neutral_alanine_sums_to_zero() {
        let load = |extra: &str| {
            axmol_io::import_text(
                axmol_io::ImportFormat::Pqr,
                &format!("ATOM 1 N ALA A 1 0 0 0 0 1.7\nATOM 2 CA ALA A 1 2 0 0 0 1.7\nATOM 3 C ALA A 1 3 0 0 0 1.7\nATOM 4 O ALA A 1 4 0 0 0 1.7\nATOM 5 CB ALA A 1 2 1 0 0 1.7\n{extra}END\n"),
            )
            .unwrap()
        };
        let implicit = assign(load("").structures()[0].topology());
        let explicit = assign(load("ATOM 6 H ALA A 1 0 1 0 0 1.2\n").structures()[0].topology());
        assert_eq!(implicit.assigned, 5);
        assert_eq!(explicit.assigned, 6);
        assert!(implicit.charges.iter().sum::<f32>().abs() < 1e-5);
        assert!((explicit.charges[0] + explicit.charges[5] - implicit.charges[0]).abs() < 1e-6);
    }
}
