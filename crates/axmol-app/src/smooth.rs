//! Coordinate-state window averaging, following `PyMOL` `ExecutiveSmooth`.

use std::mem;

use axmol_core::{AtomIndex, CoordinateFrame, PositionAngstrom, UnitCell};
use axmol_io::ImportedStructure;

mod pbc;
mod streaming;
pub use streaming::smooth_structure_streaming;
#[cfg(test)]
mod tests;

/// Maximum inline coordinate payload; larger indexed edits use shared disk stores.
pub const MAX_COORDINATE_BYTES: usize = 32 * 1024 * 1024;

/// Parameters for PyMOL-style coordinate averaging. Frame numbers are one-based.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothOptions {
    /// Number of successive averaging passes; zero leaves coordinates unchanged.
    pub passes: usize,
    /// Nominal window size. Like `PyMOL`, even values use `window + 1` samples.
    pub window: usize,
    /// First frame, inclusive; zero is treated as one.
    pub first: usize,
    /// Last frame, inclusive; zero means the final frame.
    pub last: usize,
    /// 0 keeps endpoints, 1 averages endpoints, 2 keeps half-window ends, 3 cycles.
    pub ends: u8,
    /// Positive movement cutoff in angstroms; nonpositive disables jump limiting.
    pub cutoff: f64,
    /// Unwrap before averaging and wrap afterwards, using bonded molecule centers.
    pub pbc: bool,
}

impl Default for SmoothOptions {
    fn default() -> Self {
        Self {
            passes: 1,
            window: 5,
            first: 1,
            last: 0,
            ends: 0,
            cutoff: -1.0,
            pbc: true,
        }
    }
}

impl SmoothOptions {
    /// Validates parameters and resolves the inclusive frame interval.
    ///
    /// # Errors
    /// Rejects invalid parameters, empty ranges, or excessive averaging work.
    pub fn frame_range(
        self,
        frames: usize,
        atoms: usize,
    ) -> Result<std::ops::Range<usize>, String> {
        if self.window < 2 || self.window > i32::MAX as usize {
            return Err("smooth window must be at least 2 and fit a 32-bit integer".into());
        }
        if self.ends > 3 || !self.cutoff.is_finite() {
            return Err("smooth requires ends=0,1,2,3 and a finite cutoff in Å".into());
        }
        let mut first = self.first.saturating_sub(1);
        let mut last = if self.last == 0 {
            frames.saturating_sub(1)
        } else {
            self.last - 1
        };
        if last < first {
            mem::swap(&mut first, &mut last);
        }
        if frames == 0 || first >= frames {
            return Err(format!("smooth first frame is outside 1–{frames}"));
        }
        last = last.min(frames - 1);
        let samples = (last - first + 1)
            .checked_mul(atoms)
            .and_then(|n| n.checked_mul(self.window / 2 * 2 + 1))
            .and_then(|n| n.checked_mul(self.passes));
        if samples.is_none() {
            return Err("smooth sample count overflows; reduce passes, window or selection".into());
        }
        Ok(first..last + 1)
    }
}

/// Estimates retained frame storage, including presence masks and scalar properties.
///
/// # Errors
/// Indicates that disk-backed smoothing is needed before loading frames.
pub fn coordinate_bytes(structure: &ImportedStructure) -> Result<usize, String> {
    let bytes = structure
        .topology()
        .atoms()
        .len()
        .checked_mul(48)
        .and_then(|n| n.checked_add(mem::size_of::<CoordinateFrame>()))
        .and_then(|n| n.checked_mul(structure.frame_count()));
    bytes.filter(|&n| n <= MAX_COORDINATE_BYTES).ok_or_else(|| {
        "smooth coordinate payload exceeds the 32 MiB inline budget; use disk-backed smoothing"
            .into()
    })
}

/// Computes new coordinate states without changing the input structure or source files.
/// Missing atoms remain missing; only selected atoms are averaged. PBC translations
/// affect whole bonded molecules, including atoms outside the selection, as in `PyMOL`.
/// Each object is handled independently, including its own cells and frame count.
///
/// # Errors
/// Rejects invalid atoms, frames, parameters, unsupported records and resource limits.
/// Returns `None` when there are no passes, no atoms, or fewer frames than the window.
pub fn smooth_structure(
    structure: &ImportedStructure,
    atoms: &[AtomIndex],
    options: SmoothOptions,
) -> Result<Option<ImportedStructure>, String> {
    let range = options.frame_range(structure.frame_count(), atoms.len())?;
    if options.passes == 0 || atoms.is_empty() || range.len() < options.window {
        return Ok(None);
    }
    if coordinate_bytes(structure).is_err() {
        return smooth_structure_streaming(structure, atoms, options, &|| false, &|_, _| {});
    }
    if atoms
        .iter()
        .any(|index| index.get() >= structure.topology().atoms().len())
    {
        return Err("smooth selection contains an atom outside the topology".into());
    }
    let mut frames = (0..structure.frame_count())
        .map(|index| {
            structure
                .load_frame(index)
                .map(|frame| (*frame).clone())
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let groups = options
        .pbc
        .then(|| pbc::molecule_groups(structure, &frames[0]));
    if let Some(groups) = &groups {
        pbc::unwrap(&mut frames, groups)?;
    }
    let mut input = frames[range.clone()]
        .iter()
        .flat_map(|frame| atoms.iter().map(|&atom| frame.position(atom)))
        .collect::<Vec<_>>();
    let mut output = input.clone();
    let half = options.window / 2;
    let skip = match options.ends {
        0 => 1,
        2 => half,
        _ => 0,
    };
    let count = range.len();
    for _ in 0..options.passes {
        output.clone_from(&input);
        for center in skip..count.saturating_sub(skip) {
            for atom in 0..atoms.len() {
                let index = center * atoms.len() + atom;
                if input[index].is_some() {
                    output[index] = average(&input, atoms.len(), atom, center, count, options);
                }
            }
        }
        mem::swap(&mut input, &mut output);
    }
    for (state, frame) in frames[range].iter_mut().enumerate() {
        let updates = atoms
            .iter()
            .enumerate()
            .filter_map(|(slot, &atom)| {
                input[state * atoms.len() + slot].map(|position| (atom, position))
            })
            .collect::<Vec<_>>();
        *frame = frame
            .with_updated_positions(&updates)
            .map_err(|error| error.to_string())?;
    }
    if let Some(groups) = &groups {
        pbc::wrap(&mut frames, groups)?;
    }
    structure.with_coordinate_frames(frames).map(Some)
}

fn average(
    coordinates: &[Option<PositionAngstrom>],
    stride: usize,
    atom: usize,
    center: usize,
    count: usize,
    options: SmoothOptions,
) -> Option<PositionAngstrom> {
    let half = options.window / 2;
    let span = half * 2 + 1;
    let mut sum = [0.0; 3];
    let mut n = 0_u32;
    let mut previous: Option<PositionAngstrom> = None;
    for sample in 0..span {
        let state = if sample < half {
            let left = half - sample;
            center.checked_sub(left).unwrap_or_else(|| {
                if options.ends == 3 {
                    count - (left - center)
                } else {
                    0
                }
            })
        } else {
            let right = center.saturating_add(sample - half);
            if options.ends == 3 {
                right % count
            } else {
                right.min(count - 1)
            }
        };
        let Some(position) = coordinates[state * stride + atom] else {
            continue;
        };
        if options.cutoff > 0.0
            && let Some(previous) = previous
        {
            let distance_sq = (0..3)
                .map(|axis| (position[axis] - previous[axis]).powi(2))
                .sum::<f64>();
            if distance_sq > options.cutoff * options.cutoff {
                if sample <= half {
                    sum = position.map(|value| value * f64::from(n));
                } else {
                    let remaining = u32::try_from(span - sample).ok()?;
                    for axis in 0..3 {
                        sum[axis] += previous[axis] * f64::from(remaining);
                    }
                    n += remaining;
                    break;
                }
            }
        }
        for axis in 0..3 {
            sum[axis] += position[axis];
        }
        n += 1;
        previous = Some(position);
    }
    (n > 0).then(|| sum.map(|value| value / f64::from(n)))
}

fn fractional(cell: UnitCell, position: PositionAngstrom) -> PositionAngstrom {
    let basis_a = cell.fractional_to_cartesian([1.0, 0.0, 0.0]);
    let basis_b = cell.fractional_to_cartesian([0.0, 1.0, 0.0]);
    let basis_c = cell.fractional_to_cartesian([0.0, 0.0, 1.0]);
    let frac_z = position[2] / basis_c[2];
    let frac_y = (position[1] - frac_z * basis_c[1]) / basis_b[1];
    [
        (position[0] - frac_y * basis_b[0] - frac_z * basis_c[0]) / basis_a[0],
        frac_y,
        frac_z,
    ]
}
