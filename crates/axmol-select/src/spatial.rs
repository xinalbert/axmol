//! Cartesian neighbor and contact queries on an immutable coordinate frame.

use std::{collections::BTreeMap, error::Error, fmt, ops::ControlFlow};

use axmol_core::{Atom, AtomKey, CoordinateFrame, PositionAngstrom, ResidueKey, Topology};

use crate::{AtomSet, AtomSetError};

/// An atom within a query radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtomNeighbor {
    /// Stable atom identity.
    pub atom: AtomKey,
    /// Distance to the query point in Å.
    pub distance_angstrom: f64,
}

/// A pair of distinct atoms within a query radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtomContact {
    /// Atom from the first selection.
    pub first: AtomKey,
    /// Atom from the second selection.
    pub second: AtomKey,
    /// Distance between the endpoints in Å.
    pub distance_angstrom: f64,
}

/// A contact between distinct residues.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResidueContact {
    /// Lower residue key in the pair.
    pub first: ResidueKey,
    /// Higher residue key in the pair.
    pub second: ResidueKey,
    /// Smallest distance among eligible atom pairs between these residues, in Å.
    pub distance_angstrom: f64,
}

/// An invalid input to a spatial query.
#[derive(Debug, Clone, PartialEq)]
pub enum SpatialQueryError {
    /// The coordinate frame belongs to a different topology or revision.
    FrameTopologyMismatch,
    /// A radius must be finite and nonnegative.
    InvalidRadius,
    /// Every component of a query point must be finite.
    InvalidCenter,
    /// A selection is bound to a different topology or revision.
    Selection(AtomSetError),
}

impl fmt::Display for SpatialQueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTopologyMismatch => formatter.write_str("frame does not match topology"),
            Self::InvalidRadius => {
                formatter.write_str("radius in Å must be finite and nonnegative")
            }
            Self::InvalidCenter => formatter.write_str("query center must be finite"),
            Self::Selection(source) => source.fmt(formatter),
        }
    }
}

impl Error for SpatialQueryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Selection(source) => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct Point {
    slot: usize,
    position: PositionAngstrom,
}

/// A k-d tree for Cartesian scene positions expressed in Å.
pub struct CartesianPositionIndex {
    positions: Vec<PositionAngstrom>,
}

impl CartesianPositionIndex {
    /// Builds an index of the finite positions.
    pub fn new(mut positions: Vec<PositionAngstrom>) -> Self {
        positions.retain(|position| position.iter().all(|value| value.is_finite()));
        build_tree(&mut positions, 0, &|position| *position);
        Self { positions }
    }

    /// Returns whether a finite position matches the inclusive squared cutoff in Å².
    pub fn has_neighbor(&self, center: PositionAngstrom, cutoff_squared: f64) -> bool {
        if !center.iter().all(|value| value.is_finite()) {
            return false;
        }
        visit_tree(
            &self.positions,
            0,
            center,
            &|position| *position,
            &|delta| delta * delta <= cutoff_squared,
            &mut |_, [dx, dy, dz]| {
                if dx * dx + dy * dy + dz * dz <= cutoff_squared {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
        .is_break()
    }
}

/// A reusable k-d tree for the present atoms of one topology and frame.
///
/// Distances are Cartesian in Å. The index uses the supplied frame's coordinates
/// directly, so queries use neither scene transformations nor periodic images.
#[derive(Debug)]
pub struct NeighborSearch<'a> {
    topology: &'a Topology,
    frame: &'a CoordinateFrame,
    points: Vec<Point>,
}

impl<'a> NeighborSearch<'a> {
    /// Indexes the present coordinates of a frame.
    ///
    /// # Errors
    ///
    /// Returns an error if the frame is incompatible with the topology.
    pub fn new(
        topology: &'a Topology,
        frame: &'a CoordinateFrame,
    ) -> Result<Self, SpatialQueryError> {
        if !frame.is_compatible_with(topology) {
            return Err(SpatialQueryError::FrameTopologyMismatch);
        }
        let mut points: Vec<_> = frame
            .present_positions()
            .map(|(index, position)| Point {
                slot: index.get(),
                position,
            })
            .collect();
        build_tree(&mut points, 0, &|point| point.position);
        Ok(Self {
            topology,
            frame,
            points,
        })
    }

    /// Returns atoms at or within the radius of a point, sorted by atom key.
    ///
    /// # Errors
    ///
    /// Returns an error for a non-finite center or invalid radius.
    pub fn search(
        &self,
        center: PositionAngstrom,
        radius_angstrom: f64,
    ) -> Result<Vec<AtomNeighbor>, SpatialQueryError> {
        validate_radius(radius_angstrom)?;
        if !center.iter().all(|value| value.is_finite()) {
            return Err(SpatialQueryError::InvalidCenter);
        }
        let mut neighbors = Vec::new();
        query_tree(&self.points, center, radius_angstrom, |point, distance| {
            neighbors.push(AtomNeighbor {
                atom: self.topology.atoms()[point.slot].key(),
                distance_angstrom: distance,
            });
        });
        neighbors.sort_unstable_by_key(|hit| hit.atom);
        Ok(neighbors)
    }

    /// Returns all atom pairs at or within the radius between two selections.
    ///
    /// Each distinct pair occurs once. If both orientations match, the smaller
    /// atom key comes first. Pairs with mutually exclusive alternate locations
    /// in the same residue are excluded. Results are sorted by the two keys.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid radius or incompatible selections.
    pub fn contacts_between(
        &self,
        first: &AtomSet,
        second: &AtomSet,
        radius_angstrom: f64,
    ) -> Result<Vec<AtomContact>, SpatialQueryError> {
        let mut contacts = Vec::new();
        self.for_each_contact(first, second, radius_angstrom, |a, b, distance| {
            contacts.push(AtomContact {
                first: a.key(),
                second: b.key(),
                distance_angstrom: distance,
            });
        })?;
        contacts.sort_unstable_by_key(|hit| (hit.first, hit.second));
        Ok(contacts)
    }

    /// Returns unique contacts between distinct residues with their closest atom distance.
    ///
    /// The atom selection, radius and alternate-location rules match
    /// [`Self::contacts_between`]. Each residue pair is sorted by its two keys.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid radius or incompatible selections.
    pub fn residue_contacts_between(
        &self,
        first: &AtomSet,
        second: &AtomSet,
        radius_angstrom: f64,
    ) -> Result<Vec<ResidueContact>, SpatialQueryError> {
        let mut pairs = BTreeMap::<_, f64>::new();
        self.for_each_contact(first, second, radius_angstrom, |first, second, distance| {
            let a = first.residue();
            let b = second.residue();
            if a != b {
                pairs
                    .entry((a.min(b), a.max(b)))
                    .and_modify(|closest| *closest = closest.min(distance))
                    .or_insert(distance);
            }
        })?;
        Ok(pairs
            .into_iter()
            .map(|((first, second), distance_angstrom)| ResidueContact {
                first,
                second,
                distance_angstrom,
            })
            .collect())
    }

    fn for_each_contact(
        &self,
        first: &AtomSet,
        second: &AtomSet,
        radius: f64,
        mut visit: impl FnMut(&Atom, &Atom, f64),
    ) -> Result<(), SpatialQueryError> {
        validate_radius(radius)?;
        first
            .ensure_topology(self.topology)
            .map_err(SpatialQueryError::Selection)?;
        second
            .ensure_topology(self.topology)
            .map_err(SpatialQueryError::Selection)?;
        for slot in first.selected_slots() {
            let atom = &self.topology.atoms()[slot];
            let Some(center) = self.frame.position_by_key(self.topology, atom.key()) else {
                continue;
            };
            query_tree(&self.points, center, radius, |point, distance| {
                let candidate = point.slot;
                if slot == candidate
                    || !second.contains_slot(candidate)
                    || (candidate < slot
                        && first.contains_slot(candidate)
                        && second.contains_slot(slot))
                {
                    return;
                }
                let other = &self.topology.atoms()[candidate];
                if atom.residue() == other.residue()
                    && atom
                        .alternate_location()
                        .zip(other.alternate_location())
                        .is_some_and(|(a, b)| a != b)
                {
                    return;
                }
                visit(atom, other, distance);
            });
        }
        Ok(())
    }
}

fn validate_radius(radius: f64) -> Result<(), SpatialQueryError> {
    if radius.is_finite() && radius >= 0.0 {
        Ok(())
    } else {
        Err(SpatialQueryError::InvalidRadius)
    }
}

fn build_tree<T>(points: &mut [T], axis: usize, position: &impl Fn(&T) -> PositionAngstrom) {
    if points.len() > 1 {
        let (left, _, right) = points.select_nth_unstable_by(points.len() / 2, |a, b| {
            position(a)[axis].total_cmp(&position(b)[axis])
        });
        let axis = (axis + 1) % 3;
        build_tree(left, axis, position);
        build_tree(right, axis, position);
    }
}

fn query_tree(
    points: &[Point],
    center: PositionAngstrom,
    radius: f64,
    mut visit: impl FnMut(&Point, f64),
) {
    let _ = visit_tree(
        points,
        0,
        center,
        &|point| point.position,
        &|delta| delta.abs() <= radius,
        &mut |point, [dx, dy, dz]| {
            let distance = dx.hypot(dy).hypot(dz);
            if distance <= radius {
                visit(point, distance);
            }
            ControlFlow::Continue(())
        },
    );
}

fn visit_tree<T>(
    points: &[T],
    axis: usize,
    center: PositionAngstrom,
    position: &impl Fn(&T) -> PositionAngstrom,
    crosses_split: &impl Fn(f64) -> bool,
    visit: &mut impl FnMut(&T, PositionAngstrom) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let (left, middle) = points.split_at(points.len() / 2);
    let Some((point, right)) = middle.split_first() else {
        return ControlFlow::Continue(());
    };
    let position_at_split = position(point);
    let delta = std::array::from_fn(|i| center[i] - position_at_split[i]);
    visit(point, delta)?;
    let (near, far) = if delta[axis] <= 0.0 {
        (left, right)
    } else {
        (right, left)
    };
    let visit_far = crosses_split(delta[axis]);
    let axis = (axis + 1) % 3;
    visit_tree(near, axis, center, position, crosses_split, visit)?;
    if visit_far {
        visit_tree(far, axis, center, position, crosses_split, visit)?;
    }
    ControlFlow::Continue(())
}
