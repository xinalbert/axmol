use std::collections::HashMap;

use axmol_core::{PositionAngstrom, UnitCell};

use super::{InstanceKey, PositionedAtom, subtract};

const MAX_BOX_MULTIPLE: f64 = 1024.0;

/// Candidate grid for an untransformed instance with an orthogonal unit cell.
pub(super) struct OrthogonalPositionIndex {
    pub(super) instance: InstanceKey,
    cell: UnitCell,
    cutoff: f64,
    bins: [u32; 3],
    points: HashMap<[u32; 3], Vec<PositionAngstrom>>,
}

impl OrthogonalPositionIndex {
    pub(super) fn new(targets: &[PositionedAtom], cell: UnitCell, cutoff: f64) -> Option<Self> {
        let instance = targets.first()?.instance;
        let lengths = cell.lengths_angstrom();
        // Keep the subtraction between any two indexed coordinates finite.
        let supported_lengths = f64::MIN_POSITIVE..=f64::MAX / (4.0 * MAX_BOX_MULTIPLE);
        if !cell
            .angles_degrees()
            .into_iter()
            .all(|angle| angle.to_bits() == 90.0_f64.to_bits())
            || !cutoff.is_finite()
            || cutoff < 0.0
            || lengths
                .into_iter()
                .any(|length| !supported_lengths.contains(&length))
        {
            return None;
        }

        // Coordinates are bounded to 1024 box lengths below. Widen each bin
        // beyond the cutoff to cover rounding in subtraction, wrapping and
        // bin assignment. The original coordinates decide final membership.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bins = lengths.map(|length| {
            let padding = (8.0 * MAX_BOX_MULTIPLE * f64::EPSILON) * length;
            let count = (length / (cutoff + padding)).clamp(1.0, 1_048_576.0);
            count as u32
        });
        // With at most three bins on every axis, each query would visit them all.
        if bins.into_iter().all(|count| count <= 3) {
            return None;
        }
        let mut index = Self {
            instance,
            cell,
            cutoff,
            bins,
            points: HashMap::new(),
        };
        for target in targets {
            if target.instance != instance {
                return None;
            }
            let key = index.bin(target.position)?;
            index.points.entry(key).or_default().push(target.position);
        }
        Some(index)
    }

    fn bin(&self, position: PositionAngstrom) -> Option<[u32; 3]> {
        let lengths = self.cell.lengths_angstrom();
        let mut bin = [0; 3];
        for (axis, coordinate) in position.into_iter().enumerate() {
            let length = lengths[axis];
            if !coordinate.is_finite() || coordinate.abs() > MAX_BOX_MULTIPLE * length {
                return None;
            }
            let fraction = coordinate.rem_euclid(length) / length;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let index = (fraction * f64::from(self.bins[axis])) as u32;
            // A small negative coordinate can round to exactly one box length.
            bin[axis] = index % self.bins[axis];
        }
        Some(bin)
    }

    pub(super) fn has_neighbor(&self, position: PositionAngstrom) -> Option<bool> {
        let bin = self.bin(position)?;
        let neighbors = |axis: usize| {
            let index = bin[axis];
            let count = self.bins[axis];
            [index, (index + 1) % count, (index + count - 1) % count]
                .into_iter()
                .take(count.min(3) as usize)
        };
        Some(neighbors(0).any(|x| {
            neighbors(1).any(|y| {
                neighbors(2).any(|z| {
                    self.points.get(&[x, y, z]).is_some_and(|points| {
                        points.iter().any(|&target| {
                            self.cell
                                .minimum_image_distance(subtract(position, target))
                                .is_some_and(|distance| distance <= self.cutoff)
                        })
                    })
                })
            })
        }))
    }
}
