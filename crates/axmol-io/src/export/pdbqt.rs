use std::{
    collections::{HashMap, HashSet},
    io::Write,
    ops::Range,
};

use axmol_core::CoordinateFrame;

use crate::{AtomAnnotation, ImportFormat, ImportedStructure, PdbqtBranch, PdbqtTorsionTree};

use super::{
    ExportAtom, PdbqtExportMode, Result, invalid,
    pdb::{AtomLabel, fixed, optional_number, write_cell},
};

pub(super) fn write(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frames: Range<usize>,
    atoms: &[ExportAtom<'_>],
    mode: PdbqtExportMode,
) -> Result<()> {
    if structure.provenance().format() != ImportFormat::Pdbqt
        || atoms.len() != structure.topology().atom_count()
        || frames.len() != 1
    {
        return Err(invalid("PDBQT output requires one complete imported pose"));
    }
    let trees = structure.pdbqt_torsion_trees();
    match (mode, trees) {
        (PdbqtExportMode::Standard, _) | (PdbqtExportMode::VinaRigidReceptor, []) => {}
        (PdbqtExportMode::VinaLigand, [tree])
            if tree.flexible_residue.is_none()
                && !tree.root_atoms.is_empty()
                && tree.torsional_degrees.is_some() => {}
        (PdbqtExportMode::VinaLigand, _) => {
            return Err(invalid(
                "Vina ligand requires a single ROOT tree and TORSDOF",
            ));
        }
        (PdbqtExportMode::VinaRigidReceptor, _) => {
            return Err(invalid(
                "Vina rigid receptor cannot contain torsion records",
            ));
        }
    }
    let frame = structure.load_frame(frames.start)?;
    let standard = mode == PdbqtExportMode::Standard;
    let model = if standard {
        structure
            .provenance()
            .model_numbers()
            .get(frames.start)
            .copied()
            .flatten()
    } else {
        None
    };
    if let Some(number) = model {
        writeln!(writer, "MODEL     {number}")?;
    }
    if standard && let Some(cell) = frame.unit_cell() {
        write_cell(writer, cell)?;
    }
    write_pose(writer, structure, &frame, frames.start, atoms, mode)?;
    if standard {
        write_connections(writer, structure, trees)?;
    }
    if model.is_some() {
        writeln!(writer, "ENDMDL")?;
    }
    if mode != PdbqtExportMode::VinaLigand {
        writeln!(writer, "END")?;
    }
    Ok(())
}

fn write_pose(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frame: &CoordinateFrame,
    frame_index: usize,
    atoms: &[ExportAtom<'_>],
    mode: PdbqtExportMode,
) -> Result<()> {
    let indices = atoms
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let serial = row
                .atom
                .source_ids()
                .serial
                .filter(|value| (1..=99_999).contains(value))
                .ok_or_else(|| invalid("PDBQT atom serial does not fit output columns"))?;
            Ok((serial, index))
        })
        .collect::<Result<HashMap<_, _>>>()?;
    if indices.len() != atoms.len() {
        return Err(invalid("PDBQT atom serials must be unique"));
    }
    let record = structure
        .record()
        .ok_or_else(|| invalid("missing PDBQT annotations"))?;
    let mut written = HashSet::new();
    let mut next_atom = 0;
    let mut write_atom = |writer: &mut dyn Write, serial: i32| -> Result<()> {
        let &index = indices
            .get(&serial)
            .ok_or_else(|| invalid("PDBQT tree references an unknown atom"))?;
        if !written.insert(serial) {
            return Err(invalid("PDBQT tree references an atom more than once"));
        }
        if index != next_atom {
            return Err(invalid(
                "PDBQT torsion tree output would change the source atom order",
            ));
        }
        next_atom += 1;
        let row = &atoms[index];
        let annotation = record
            .atoms
            .get(row.index.get())
            .ok_or_else(|| invalid("missing PDBQT atom annotation"))?;
        write_coordinate(
            writer,
            structure,
            frame,
            frame_index,
            row,
            serial,
            annotation,
        )
    };
    let trees = structure.pdbqt_torsion_trees();
    let grouped: HashSet<_> = trees
        .iter()
        .flat_map(|tree| {
            tree.root_atoms
                .iter()
                .chain(tree.branches.iter().flat_map(|branch| &branch.atoms))
        })
        .copied()
        .collect();
    if mode == PdbqtExportMode::VinaLigand && grouped.len() != atoms.len() {
        return Err(invalid(
            "Vina ligand atoms must all belong to its torsion tree",
        ));
    }
    for row in atoms {
        let serial = row.atom.source_ids().serial.unwrap_or_default();
        if !grouped.contains(&serial) {
            write_atom(writer, serial)?;
        }
    }
    for tree in trees {
        write_tree(writer, tree, &mut write_atom)?;
    }
    Ok(())
}

fn write_connections(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    trees: &[PdbqtTorsionTree],
) -> Result<()> {
    let branch_axes: HashSet<_> = trees
        .iter()
        .flat_map(|tree| &tree.branches)
        .map(|branch| {
            let [first, second] = branch.axis;
            [first.min(second), first.max(second)]
        })
        .collect();
    for bond in structure.topology().bonds() {
        let first = structure
            .topology()
            .atom(bond.atom_a())
            .and_then(|atom| atom.source_ids().serial);
        let second = structure
            .topology()
            .atom(bond.atom_b())
            .and_then(|atom| atom.source_ids().serial);
        if let (Some(first), Some(second)) = (first, second)
            && !branch_axes.contains(&[first.min(second), first.max(second)])
        {
            writeln!(writer, "CONECT{first:>5}{second:>5}")?;
        }
    }
    Ok(())
}

fn write_coordinate(
    writer: &mut dyn Write,
    structure: &ImportedStructure,
    frame: &CoordinateFrame,
    frame_index: usize,
    row: &ExportAtom<'_>,
    serial: i32,
    annotation: &AtomAnnotation,
) -> Result<()> {
    let label = AtomLabel::new(structure, row)?;
    let [x, y, z] = row.position(frame, frame_index)?;
    let x = fixed(x, 8, 3, "PDBQT x coordinate")?;
    let y = fixed(y, 8, 3, "PDBQT y coordinate")?;
    let z = fixed(z, 8, 3, "PDBQT z coordinate")?;
    let occupancy = optional_number(frame.occupancy(row.index), "occupancy")?;
    let b_factor = optional_number(frame.b_factor(row.index), "B-factor")?;
    let charge = fixed(
        annotation
            .partial_charge
            .ok_or_else(|| invalid("missing PDBQT charge"))?,
        6,
        3,
        "PDBQT partial charge",
    )?;
    let atom_type = annotation
        .source_type
        .as_deref()
        .filter(|value| {
            value.starts_with(|ch: char| ch.is_ascii_alphabetic())
                && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .ok_or_else(|| invalid("invalid AutoDock atom type"))?;
    writeln!(
        writer,
        "{:6}{serial:>5} {:<4}{:1}{}   {x}{y}{z}{occupancy}{b_factor}    {charge} {atom_type}",
        label.record,
        row.atom.name(),
        label.alternate,
        label.residue_columns()
    )?;
    Ok(())
}

fn write_tree(
    writer: &mut dyn Write,
    tree: &PdbqtTorsionTree,
    write_atom: &mut impl FnMut(&mut dyn Write, i32) -> Result<()>,
) -> Result<()> {
    if let Some(label) = &tree.flexible_residue {
        writeln!(writer, "BEGIN_RES {label}")?;
    }
    if !tree.root_atoms.is_empty() || !tree.branches.is_empty() || tree.flexible_residue.is_some() {
        writeln!(writer, "ROOT")?;
        for &serial in &tree.root_atoms {
            write_atom(writer, serial)?;
        }
        writeln!(writer, "ENDROOT")?;
    }
    let mut stack: Vec<&PdbqtBranch> = Vec::new();
    for branch in &tree.branches {
        let [parent, child] = branch.axis;
        while stack
            .last()
            .is_some_and(|group| !group.atoms.contains(&parent))
        {
            if let Some(group) = stack.pop() {
                let [parent, child] = group.axis;
                writeln!(writer, "ENDBRANCH {parent} {child}")?;
            }
        }
        if stack.is_empty() && !tree.root_atoms.contains(&parent) {
            return Err(invalid("PDBQT branch has no enclosing atom group"));
        }
        writeln!(writer, "BRANCH {parent} {child}")?;
        for &serial in &branch.atoms {
            write_atom(writer, serial)?;
        }
        stack.push(branch);
    }
    for group in stack.into_iter().rev() {
        let [parent, child] = group.axis;
        writeln!(writer, "ENDBRANCH {parent} {child}")?;
    }
    if let Some(count) = tree.torsional_degrees {
        writeln!(writer, "TORSDOF {count}")?;
    }
    if let Some(label) = &tree.flexible_residue {
        writeln!(writer, "END_RES {label}")?;
    }
    Ok(())
}
