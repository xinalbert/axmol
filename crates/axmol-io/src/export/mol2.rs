use std::{collections::BTreeMap, io::Write, ops::Range};

use super::{ExportAtom, Result, bond_serials, invalid};
use crate::{ImportFormat, ImportedStructure};

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: &Range<usize>,
    atoms: &[ExportAtom<'_>],
    serials: &[Option<usize>],
) -> Result<()> {
    for frame_index in frames.clone() {
        let label = (frames.len() > 1).then_some(frame_index + 1);
        write_record(writer, structure, frame_index, label, atoms, serials)?;
    }
    Ok(())
}

fn write_record(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frame_index: usize,
    frame_label: Option<usize>,
    atoms: &[ExportAtom<'_>],
    serials: &[Option<usize>],
) -> Result<()> {
    let metadata = structure
        .record()
        .filter(|_| structure.provenance().format() == ImportFormat::Mol2)
        .ok_or_else(|| invalid("MOL2 export requires source Tripos atom and bond types"))?;
    let topology = structure.topology();
    let bonds: Vec<_> = topology
        .bonds()
        .iter()
        .enumerate()
        .filter_map(|(index, bond)| Some((index, bond_serials(topology, bond, serials)?)))
        .collect();
    let mut substructures = BTreeMap::new();
    let mut atom_substructures = Vec::with_capacity(atoms.len());
    for (index, row) in atoms.iter().enumerate() {
        let residue = topology
            .residue(row.atom.residue())
            .ok_or_else(|| invalid(format!("{} has no residue", row.atom.key())))?;
        let substructure = if let Some(number) = residue.auth_sequence() {
            let id = number
                .raw()
                .parse::<u32>()
                .map_err(|_| invalid(format!("invalid MOL2 substructure ID {:?}", number.raw())))?;
            let name = residue.name();
            substructures.entry(id).or_insert((name, index + 1));
            Some((id, name))
        } else {
            None
        };
        atom_substructures.push(substructure);
    }
    let charge_type = if atoms
        .iter()
        .any(|row| metadata.atoms[row.index.get()].partial_charge.is_some())
    {
        "USER_CHARGES"
    } else {
        "NO_CHARGES"
    };
    let name = &metadata.name;
    let molecule_type = structure.mol2_molecule_type.as_deref().unwrap_or("SMALL");
    for value in [name.as_str(), molecule_type] {
        if value.starts_with(['@', '#']) || value.contains(['\n', '\r']) {
            return Err(invalid("invalid MOL2 molecule header"));
        }
    }
    write!(writer, "@<TRIPOS>MOLECULE\n{name}")?;
    if let Some(number) = frame_label {
        write!(writer, " [frame {number}]")?;
    }
    writeln!(writer)?;
    writeln!(
        writer,
        "{} {} {} 0 0",
        atoms.len(),
        bonds.len(),
        substructures.len()
    )?;
    writeln!(writer, "{molecule_type}\n{charge_type}\n\n@<TRIPOS>ATOM")?;
    let frame = structure.load_frame(frame_index)?;
    for (index, (row, substructure)) in atoms.iter().zip(atom_substructures).enumerate() {
        let atom = &metadata.atoms[row.index.get()];
        let source_type = atom
            .source_type
            .as_deref()
            .ok_or_else(|| invalid(format!("{} has no source Tripos type", row.atom.key())))?;
        let name = row.atom.name();
        let [x, y, z] = row.position(&frame, frame_index)?;
        let serial = index + 1;
        write!(writer, "{serial} {name} {x} {y} {z} {source_type}")?;
        if let Some((id, name)) = substructure {
            write!(writer, " {id} {name}")?;
        } else if atom.partial_charge.is_some() {
            write!(writer, " 0 ****")?;
        }
        if let Some(charge) = atom.partial_charge {
            write!(writer, " {charge}")?;
        }
        writeln!(writer)?;
    }
    if !bonds.is_empty() {
        writeln!(writer, "@<TRIPOS>BOND")?;
        for (index, (source, [first, second])) in bonds.into_iter().enumerate() {
            let source_type = &metadata.bonds[source].source_type;
            writeln!(writer, "{} {first} {second} {source_type}", index + 1)?;
        }
    }
    if !substructures.is_empty() {
        writeln!(writer, "@<TRIPOS>SUBSTRUCTURE")?;
        for (id, (name, root)) in substructures {
            writeln!(writer, "{id} {name} {root}")?;
        }
    }
    Ok(())
}
