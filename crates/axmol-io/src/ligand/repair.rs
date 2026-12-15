use std::{collections::HashMap, path::Path};

use axmol_core::BondOrder;
use chematic_core::{
    Atom as ChemAtom, AtomIdx, BondOrder as ChemBondOrder, Chirality, Element, Molecule,
    MoleculeBuilder,
};
use chematic_smarts::{
    AtomPrimitive, AtomQuery, BondPrimitive, BondQuery, MatchConfig, QueryMolecule,
    for_each_embedding_until,
};
use chematic_smiles::{
    SmilesParseLimits, parse_with_limits, rdkit::rdkit_valence_and_radical_electrons,
    rdkit_sanitized_model,
};

use super::{Record, mdl};
use crate::{
    CoordinateDimension, ImportFormat, StructureExportError,
    export::invalid,
    export_structure_file,
    file::{inner_extension, read_structure_bytes_bounded},
};

const LIMITS: SmilesParseLimits = SmilesParseLimits {
    max_input_bytes: 4096,
    max_atoms: 512,
    max_bonds: 1024,
};

/// Repairs bond orders and formal charges in one SDF record using a trusted SMILES template.
///
/// Accepts single connected molecules with matching heavy-atom connectivity,
/// isotopes and explicit hydrogen counts. Coordinates, atom order and SDF
/// properties are carried through the SDF writer. Both paths accept `.sdf.gz`.
///
/// # Errors
/// Rejects unsupported chemistry, explicit stereo annotations, mismatched
/// connectivity or hydrogens, ambiguous assignments and failed I/O.
/// A failure preserves the destination.
pub fn repair_ligand_sdf(
    input: impl AsRef<Path>,
    template_smiles: &str,
    output: impl AsRef<Path>,
) -> Result<usize, StructureExportError> {
    let (input, output) = (input.as_ref(), output.as_ref());
    if [input, output]
        .into_iter()
        .any(|path| !inner_extension(path).is_some_and(|ext| ext.eq_ignore_ascii_case("sdf")))
    {
        return Err(invalid("expected .sdf or .sdf.gz for ligand repair"));
    }
    let template =
        parse_with_limits(template_smiles, &LIMITS).map_err(|e| invalid(e.to_string()))?;
    let mut record = read_record(input)?;
    if record.atoms.len() > LIMITS.max_atoms || record.bonds.len() > LIMITS.max_bonds {
        return Err(invalid(
            "ligand exceeds the template repair atom or bond limit",
        ));
    }
    let source = SourceGraph::from_record(&record)?;
    let assignment = match_template(&source, &template)?;
    for (slot, charge) in source.heavy_slots.into_iter().zip(assignment.charges) {
        record.atoms[slot].formal_charge = (charge != 0).then_some(charge);
    }
    for ((slot, _), order) in source.heavy_bonds.into_iter().zip(assignment.orders) {
        record.bonds[slot].order = order;
    }
    let structure = record.normalize().map_err(|e| invalid(e.to_string()))?;
    export_structure_file(&structure, 0, None, output)
}

fn read_record(path: &Path) -> Result<Record, StructureExportError> {
    let bytes = read_structure_bytes_bounded(path, 4 * 1024 * 1024, &|| false)
        .map_err(|e| invalid(e.to_string()))?;
    let text = std::str::from_utf8(&bytes).map_err(|e| invalid(e.to_string()))?;
    let mut lines = text.lines().enumerate();
    let record = lines
        .by_ref()
        .take_while(|(_, line)| !line.starts_with("$$$$"))
        .map(|(index, line)| (index + 1, line))
        .collect::<Vec<_>>();
    if lines.any(|(_, line)| !line.trim().is_empty()) {
        return Err(invalid("ligand repair requires one SDF record"));
    }
    let record = mdl::parse_record(
        ImportFormat::Sdf,
        &record,
        &mut Vec::new(),
        usize::MAX,
        &|| false,
    )
    .map_err(|e| invalid(e.to_string()))?;
    if record.dimension == Some(CoordinateDimension::Two)
        || record.mdl.is_some_and(|meta| meta.chiral != 0)
        || record
            .atoms
            .iter()
            .any(|atom| atom.annotation.stereo_code.unwrap_or(0) != 0)
        || record
            .bonds
            .iter()
            .any(|bond| bond.annotation.stereo_code.unwrap_or(0) != 0)
    {
        return Err(invalid(
            "ligand repair requires spatial coordinates and no explicit SDF stereo markers",
        ));
    }
    Ok(record)
}

struct SourceGraph {
    molecule: Molecule,
    heavy_slots: Vec<usize>,
    heavy_bonds: Vec<(usize, [AtomIdx; 2])>,
    hydrogens: Vec<usize>,
}

fn source_element(atom: &super::Atom) -> Result<Element, StructureExportError> {
    atom.element
        .atomic_number()
        .and_then(Element::from_atomic_number)
        .ok_or_else(|| invalid(format!("invalid element on SDF atom {}", atom.id)))
}

impl SourceGraph {
    fn from_record(record: &Record) -> Result<Self, StructureExportError> {
        let mut builder = MoleculeBuilder::new();
        let mut heavy_slots = Vec::new();
        let mut indices = HashMap::new();
        for (slot, atom) in record.atoms.iter().enumerate() {
            let element = source_element(atom)?;
            let mut chemistry = ChemAtom::new(element);
            chemistry.isotope = atom.annotation.isotope;
            let heavy = (element != Element::H).then(|| {
                heavy_slots.push(slot);
                builder.add_atom(chemistry)
            });
            if indices.insert(atom.id, (heavy, slot)).is_some() {
                return Err(invalid(format!("duplicate SDF atom id {}", atom.id)));
            }
        }
        let mut heavy_bonds = Vec::new();
        let mut hydrogens = vec![0; heavy_slots.len()];
        let mut bonded_hydrogens = vec![false; record.atoms.len()];
        for (slot, bond) in record.bonds.iter().enumerate() {
            let endpoints = [bond.first, bond.second].map(|id| indices.get(&id).copied());
            let [Some((first, first_slot)), Some((second, second_slot))] = endpoints else {
                return Err(invalid("SDF bond references a missing atom"));
            };
            match (first, second) {
                (Some(a), Some(b)) => {
                    builder
                        .add_bond(a, b, ChemBondOrder::Single)
                        .map_err(|e| invalid(e.to_string()))?;
                    heavy_bonds.push((slot, [a, b]));
                }
                (Some(heavy), None) | (None, Some(heavy)) if bond.order == BondOrder::Single => {
                    let hydrogen_slot = if first.is_none() {
                        first_slot
                    } else {
                        second_slot
                    };
                    let hydrogen = &record.atoms[hydrogen_slot];
                    if bonded_hydrogens[hydrogen_slot]
                        || hydrogen.formal_charge.unwrap_or(0) != 0
                        || hydrogen.annotation.isotope.is_some()
                    {
                        return Err(invalid(
                            "expected neutral, singly bonded, non-isotopic hydrogen",
                        ));
                    }
                    bonded_hydrogens[hydrogen_slot] = true;
                    hydrogens[heavy.0 as usize] += 1;
                }
                _ => return Err(invalid("invalid SDF hydrogen connectivity")),
            }
        }
        if heavy_slots.len() + bonded_hydrogens.iter().filter(|&&present| present).count()
            != record.atoms.len()
        {
            return Err(invalid("SDF contains an unbound hydrogen"));
        }
        Ok(Self {
            molecule: builder.build(),
            heavy_slots,
            heavy_bonds,
            hydrogens,
        })
    }
}

#[derive(PartialEq, Eq)]
struct Assignment {
    charges: Vec<i8>,
    orders: Vec<BondOrder>,
}

fn template_bond_order(order: ChemBondOrder) -> Option<BondOrder> {
    match order {
        ChemBondOrder::Single => Some(BondOrder::Single),
        ChemBondOrder::Double => Some(BondOrder::Double),
        ChemBondOrder::Triple => Some(BondOrder::Triple),
        ChemBondOrder::Aromatic => Some(BondOrder::Aromatic),
        _ => None,
    }
}

fn validate_template(
    source: &SourceGraph,
    template: &Molecule,
) -> Result<(), StructureExportError> {
    if template.atom_count() == 0
        || template.atom_count() != source.molecule.atom_count()
        || template.bond_count() != source.molecule.bond_count()
        || template.fragments().len() != 1
    {
        return Err(invalid(
            "SMILES and SDF must have the same connected heavy-atom graph",
        ));
    }
    if template.atoms().any(|(_, atom)| {
        atom.wildcard
            || atom.element == Element::H
            || !atom.element.is_organic_subset()
            || atom.chirality != Chirality::None
    }) || template.bonds().any(|(index, bond)| {
        template_bond_order(bond.order).is_none() || template.bond_direction(index).is_some()
    }) {
        return Err(invalid(
            "SMILES template requires organic-subset atoms and ordinary bonds with no explicit stereo markers",
        ));
    }
    let (_, radicals) = rdkit_valence_and_radical_electrons(template)
        .map_err(|e| invalid(format!("invalid template chemistry: {e}")))?;
    if radicals != 0 {
        return Err(invalid(
            "ligand repair requires a closed-shell SMILES template",
        ));
    }
    Ok(())
}

fn match_template(
    source: &SourceGraph,
    template: &Molecule,
) -> Result<Assignment, StructureExportError> {
    validate_template(source, template)?;
    let sanitized = rdkit_sanitized_model(template)
        .map_err(|e| invalid(format!("invalid template chemistry: {e}")))?;
    let atom_properties = sanitized
        .atoms
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("template sanitization changed the atom table"))?;
    let bond_orders = sanitized
        .bonds
        .into_iter()
        .map(|order| order.and_then(template_bond_order))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("template sanitization produced an unsupported bond"))?;
    let mut query = QueryMolecule::new();
    for (_, atom) in template.atoms() {
        query.add_atom(AtomQuery::Primitive(AtomPrimitive::AtomicNum(
            atom.element.atomic_number(),
        )));
    }
    for (_, bond) in template.bonds() {
        query.add_bond(
            bond.atom1.0 as usize,
            bond.atom2.0 as usize,
            BondQuery::Primitive(BondPrimitive::Any),
        );
    }
    let config = MatchConfig {
        max_visit_budget: Some(100_000),
        ..MatchConfig::default()
    };
    let mut assignment = None;
    let mut ambiguous = false;
    let mut connectivity_matched = false;
    let exhausted = for_each_embedding_until(&query, &source.molecule, &config, |mapping| {
        connectivity_matched = true;
        let mut inverse = vec![AtomIdx(0); mapping.len()];
        for ((id, atom), &target) in template.atoms().zip(mapping) {
            let target = AtomIdx(target);
            if atom.isotope != source.molecule.atom(target).isotope
                || usize::from(atom_properties[id.0 as usize].2)
                    != source.hydrogens[target.0 as usize]
            {
                return true;
            }
            inverse[target.0 as usize] = id;
        }
        let candidate = Assignment {
            charges: inverse
                .iter()
                .map(|&id| atom_properties[id.0 as usize].1)
                .collect(),
            orders: source
                .heavy_bonds
                .iter()
                .map(|(_, endpoints)| {
                    let [a, b] = endpoints.map(|id| inverse[id.0 as usize]);
                    template
                        .bond_between(a, b)
                        .map(|(index, _)| bond_orders[index.0 as usize])
                })
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default(),
        };
        if candidate.orders.len() != source.heavy_bonds.len() {
            return true;
        }
        ambiguous = assignment.as_ref().is_some_and(|first| *first != candidate);
        assignment = Some(candidate);
        !ambiguous
    });
    if exhausted || ambiguous {
        return Err(invalid(
            "SMILES template does not give an unambiguous bond and charge assignment",
        ));
    }
    assignment.ok_or_else(|| {
        if connectivity_matched {
            invalid("template isotopes or explicit hydrogen counts differ from the SDF")
        } else {
            invalid("SMILES and SDF heavy-atom connectivity differ")
        }
    })
}
