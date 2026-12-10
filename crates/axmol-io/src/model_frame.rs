//! Shared coordinate-frame assembly for identity-matched structure models.

use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

use axmol_core::{
    CoordinateFrame, CoordinateFrameError, FrameProperties, PositionAngstrom, Topology, UnitCell,
};

pub(crate) struct AtomRow<'a, I> {
    pub identity: &'a I,
    pub line: usize,
    pub position: PositionAngstrom,
    pub occupancy: Option<f32>,
    pub b_factor: Option<f32>,
}

pub(crate) enum FrameError {
    MissingIdentity(usize),
    InvalidFrame(CoordinateFrameError),
}

pub(crate) fn duplicate_line<'a, I: Eq + Hash + 'a>(
    mut rows: impl Iterator<Item = (&'a I, usize)>,
) -> Option<usize> {
    let mut seen = HashSet::new();
    rows.find_map(|(identity, line)| (!seen.insert(identity)).then_some(line))
}

pub(crate) fn matches_slots<'a, I: Eq + Hash + 'a>(
    slots: &HashMap<I, usize>,
    mut identities: impl ExactSizeIterator<Item = &'a I>,
) -> bool {
    identities.len() == slots.len() && identities.all(|identity| slots.contains_key(identity))
}

pub(crate) fn assemble<'a, I: Eq + Hash + 'a>(
    topology: &Topology,
    slots: &HashMap<I, usize>,
    rows: impl Iterator<Item = AtomRow<'a, I>>,
    unit_cell: Option<UnitCell>,
) -> Result<CoordinateFrame, FrameError> {
    let mut positions = vec![None; slots.len()];
    let mut occupancy = vec![None; slots.len()];
    let mut b_factor = vec![None; slots.len()];
    let mut has_occupancy = false;
    let mut has_b_factor = false;
    for row in rows {
        let slot = *slots
            .get(row.identity)
            .ok_or(FrameError::MissingIdentity(row.line))?;
        positions[slot] = Some(row.position);
        occupancy[slot] = row.occupancy;
        b_factor[slot] = row.b_factor;
        has_occupancy |= row.occupancy.is_some();
        has_b_factor |= row.b_factor.is_some();
    }

    let mut properties = FrameProperties::empty();
    if has_occupancy {
        properties = properties.with_occupancy(occupancy);
    }
    if has_b_factor {
        properties = properties.with_b_factor(b_factor);
    }
    let frame = CoordinateFrame::from_optional_positions(topology, positions, properties)
        .map_err(FrameError::InvalidFrame)?;
    Ok(match unit_cell {
        Some(cell) => frame.with_unit_cell(cell),
        None => frame,
    })
}
