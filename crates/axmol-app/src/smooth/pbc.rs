use super::{AtomIndex, CoordinateFrame, PositionAngstrom, fractional};

fn root(parent: &mut [usize], mut slot: usize) -> usize {
    while slot != parent[slot] {
        parent[slot] = parent[parent[slot]];
        slot = parent[slot];
    }
    slot
}

pub(super) fn molecule_groups(
    structure: &axmol_io::ImportedStructure,
    frame: &CoordinateFrame,
) -> Vec<Vec<AtomIndex>> {
    let topology = structure.topology();
    let mut parent = (0..topology.atoms().len()).collect::<Vec<_>>();
    let molecule = crate::scene::Molecule::from_frame(structure, Some(frame), "smooth");
    for bond in &molecule.bonds {
        let a = root(&mut parent, bond.a);
        let b = root(&mut parent, bond.b);
        parent[b] = a;
    }
    let mut groups = vec![Vec::new(); parent.len()];
    for atom in topology.atoms() {
        if let Some(index) = topology.atom_index(atom.key()) {
            let group = root(&mut parent, index.get());
            groups[group].push(index);
        }
    }
    groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

fn center(frame: &CoordinateFrame, atoms: &[AtomIndex]) -> Option<PositionAngstrom> {
    let mut sum = [0.0; 3];
    let mut count = 0_u32;
    for &atom in atoms {
        if let Some(position) = frame.position(atom) {
            for axis in 0..3 {
                sum[axis] += position[axis];
            }
            count += 1;
        }
    }
    (count > 0).then(|| sum.map(|value| value / f64::from(count)))
}

pub(super) fn unwrap_frame(
    frame: &CoordinateFrame,
    groups: &[Vec<AtomIndex>],
    previous: &mut Option<Vec<Option<PositionAngstrom>>>,
) -> Result<CoordinateFrame, String> {
    let Some(cell) = frame.unit_cell() else {
        *previous = None;
        return Ok(frame.clone());
    };
    let mut centers = Vec::with_capacity(groups.len());
    let mut updates = Vec::new();
    for (group, atoms) in groups.iter().enumerate() {
        let current = center(frame, atoms).map(|position| fractional(cell, position));
        let offset = current
            .zip(previous.as_ref().and_then(|prev| prev[group]))
            .map_or([0.0; 3], |(curr, prev)| {
                std::array::from_fn(|axis| (curr[axis] - prev[axis]).round())
            });
        let translation = cell.fractional_to_cartesian(offset);
        for &atom in atoms {
            if let Some(position) = frame.position(atom) {
                updates.push((
                    atom,
                    std::array::from_fn(|axis| position[axis] - translation[axis]),
                ));
            }
        }
        centers.push(
            current.map(|position| std::array::from_fn(|axis| position[axis] - offset[axis])),
        );
    }
    *previous = Some(centers);
    frame
        .with_updated_positions(&updates)
        .map_err(|e| e.to_string())
}

pub(super) fn unwrap(
    frames: &mut [CoordinateFrame],
    groups: &[Vec<AtomIndex>],
) -> Result<(), String> {
    let mut previous = None;
    for frame in frames {
        *frame = unwrap_frame(frame, groups, &mut previous)?;
    }
    Ok(())
}

pub(super) fn frame_center(frame: &CoordinateFrame) -> Option<PositionAngstrom> {
    let atoms = frame
        .present_positions()
        .map(|(atom, _)| atom)
        .collect::<Vec<_>>();
    center(frame, &atoms)
}

pub(super) fn wrap_frame(
    frame: &CoordinateFrame,
    groups: &[Vec<AtomIndex>],
    reference: PositionAngstrom,
) -> Result<CoordinateFrame, String> {
    let Some(cell) = frame.unit_cell() else {
        return Ok(frame.clone());
    };
    let reference = fractional(cell, reference);
    let mut updates = Vec::new();
    for atoms in groups {
        let Some(current) = center(frame, atoms).map(|position| fractional(cell, position)) else {
            continue;
        };
        let offset = std::array::from_fn(|axis| (current[axis] - reference[axis]).round());
        let translation = cell.fractional_to_cartesian(offset);
        for &atom in atoms {
            if let Some(position) = frame.position(atom) {
                updates.push((
                    atom,
                    std::array::from_fn(|axis| position[axis] - translation[axis]),
                ));
            }
        }
    }
    frame
        .with_updated_positions(&updates)
        .map_err(|e| e.to_string())
}

pub(super) fn wrap(
    frames: &mut [CoordinateFrame],
    groups: &[Vec<AtomIndex>],
) -> Result<(), String> {
    let reference = frames
        .iter()
        .filter(|frame| frame.unit_cell().is_some())
        .find_map(frame_center);
    if let Some(reference) = reference {
        for frame in frames {
            *frame = wrap_frame(frame, groups, reference)?;
        }
    }
    Ok(())
}
