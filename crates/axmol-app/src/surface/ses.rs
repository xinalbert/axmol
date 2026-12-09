//! Exterior probe-center connectivity and subvoxel boundary samples.

use super::{BIN_CELLS, Cancellation, PreparedSurface, SurfaceError, flatten};

const MAX_SEEDS: usize = 2_000_000;
const OCCUPIED: u8 = 0;
const VACANT: u8 = 1;
const EXTERIOR: u8 = 2;

#[derive(Debug)]
#[cfg_attr(not(feature = "offscreen"), allow(dead_code))]
pub(crate) struct SesSeeds {
    pub(crate) probe: f32,
    /// Packed exterior bits, followed by the seed start offsets for each bin.
    pub(crate) grid: Vec<u32>,
    /// Coordinates in grid units, grouped by bin.
    pub(crate) positions: Vec<[f32; 4]>,
    expanded: Vec<f32>,
}

impl SesSeeds {
    pub(super) fn build(
        surface: &PreparedSurface,
        probe: f32,
        previous: Option<&PreparedSurface>,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        let dims = surface.grid.cells.map(|cells| cells + 1);
        let reuse = previous.and_then(|previous| {
            let old = &previous.ses.as_ref()?.expanded;
            let changed = surface.changed_atom_bins(previous)?;
            Some((old.as_slice(), changed))
        });
        let field = expanded_field(surface, dims, reuse.as_ref(), cancel)?;
        let mut state: Vec<u8> = field
            .iter()
            .map(|&signed| if signed >= 0.0 { VACANT } else { OCCUPIED })
            .collect();
        // Two padding cells ensure the entire box boundary is solvent.
        mark_exterior(&mut state, dims, cancel)?;
        let (bins, seed_count) = boundary_seeds(&field, &state, dims, surface.grid.bins, cancel)?;
        let words = state.len().div_ceil(32);
        let mut grid = vec![0_u32; words];
        for (index, &state) in state.iter().enumerate() {
            if index.is_multiple_of(4096) {
                cancel.check()?;
            }
            if state == EXTERIOR {
                grid[index / 32] |= 1 << (index % 32);
            }
        }
        let mut positions = Vec::with_capacity(seed_count);
        for bin in bins {
            grid.push(u32::try_from(positions.len()).map_err(|e| e.to_string())?);
            positions.extend(bin);
        }
        grid.push(u32::try_from(positions.len()).map_err(|e| e.to_string())?);
        Ok(Self {
            probe,
            grid,
            positions,
            expanded: field,
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the bounded grid has at most four million samples"
)]
fn expanded_field(
    surface: &PreparedSurface,
    dims: [u32; 3],
    reuse: Option<&(&[f32], Vec<bool>)>,
    cancel: &Cancellation,
) -> Result<Vec<f32>, SurfaceError> {
    let grid = surface.grid;
    let mut field = Vec::with_capacity(surface.point_count());
    for z in 0..dims[2] {
        cancel.check()?;
        for y in 0..dims[1] {
            let point_y = grid.origin[1] + y as f32 * grid.spacing;
            let point_z = grid.origin[2] + z as f32 * grid.spacing;
            for first_x in (0..dims[0]).step_by(BIN_CELLS as usize) {
                let end_x = (first_x + BIN_CELLS).min(dims[0]);
                let bin = flatten(
                    [first_x / BIN_CELLS, y / BIN_CELLS, z / BIN_CELLS],
                    grid.bins,
                );
                if let Some((old, changed)) = reuse
                    && !changed[bin]
                {
                    let start = field.len();
                    field.extend_from_slice(&old[start..start + (end_x - first_x) as usize]);
                    continue;
                }
                let start = surface.bin_offsets[bin] as usize;
                let end = surface.bin_offsets[bin + 1] as usize;
                let upper_distance = 2.0 * grid.spacing;
                let atoms = &surface.bin_atom_indices[start..end];
                if atoms.is_empty() {
                    field.resize(field.len() + (end_x - first_x) as usize, upper_distance);
                    continue;
                }
                for x in first_x..end_x {
                    let point = [grid.origin[0] + x as f32 * grid.spacing, point_y, point_z];
                    let signed = atoms
                        .iter()
                        .map(|&index| {
                            let atom = surface.atoms[index as usize];
                            super::distance_squared(point, atom.center).sqrt() - atom.radius
                        })
                        .fold(upper_distance, f32::min);
                    field.push(signed);
                }
            }
        }
    }
    Ok(field)
}

fn mark_exterior(
    state: &mut [u8],
    dims: [u32; 3],
    cancel: &Cancellation,
) -> Result<(), SurfaceError> {
    if state[0] != VACANT {
        return Ok(());
    }
    let width = dims[0] as usize;
    let height = dims[1] as usize;
    let plane = width * height;
    let mut pending = vec![(0, mark_vacant_run(&mut state[..width], 0))];
    let mut runs = 0_usize;
    while let Some((row_start, run)) = pending.pop() {
        if runs.is_multiple_of(1024) {
            cancel.check()?;
        }
        runs += 1;
        let y = row_start / width % height;
        let neighbors = [
            (y > 0).then(|| row_start - width),
            (y + 1 < height).then_some(row_start + width),
            row_start.checked_sub(plane),
            (row_start + plane < state.len()).then_some(row_start + plane),
        ];
        for neighbor in neighbors.into_iter().flatten() {
            let row = &mut state[neighbor..neighbor + width];
            let mut x = run.start;
            while x < run.end {
                if row[x] == VACANT {
                    let next = mark_vacant_run(row, x);
                    x = next.end;
                    pending.push((neighbor, next));
                } else {
                    x += 1;
                }
            }
        }
    }
    Ok(())
}

// Mark a maximal x run. Adjacent rows can reach it only through a shared x
// coordinate, which preserves face connectivity around corners and cavities.
fn mark_vacant_run(row: &mut [u8], x: usize) -> std::ops::Range<usize> {
    let start = row[..x]
        .iter()
        .rposition(|&cell| cell != VACANT)
        .map_or(0, |i| i + 1);
    let end = row[x..]
        .iter()
        .position(|&cell| cell != VACANT)
        .map_or(row.len(), |i| x + i);
    row[start..end].fill(EXTERIOR);
    start..end
}

type SeedBins = Vec<Vec<[f32; 4]>>;

#[expect(
    clippy::cast_precision_loss,
    reason = "the bounded grid has at most four million samples"
)]
fn boundary_seeds(
    field: &[f32],
    state: &[u8],
    dims: [u32; 3],
    bin_dims: [u32; 3],
    cancel: &Cancellation,
) -> Result<(SeedBins, usize), SurfaceError> {
    let mut bins: SeedBins =
        vec![Vec::new(); bin_dims.map(|dim| dim as usize).into_iter().product()];
    let strides = [1, dims[0] as usize, dims[0] as usize * dims[1] as usize];
    let mut seed_count = 0;
    for z in 0..dims[2] {
        cancel.check()?;
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let coord = [x, y, z];
                let index = flatten(coord, dims);
                for axis in 0..3 {
                    if coord[axis] + 1 == dims[axis] {
                        continue;
                    }
                    let next = index + strides[axis];
                    if !matches!(
                        (state[index], state[next]),
                        (OCCUPIED, EXTERIOR) | (EXTERIOR, OCCUPIED)
                    ) {
                        continue;
                    }
                    seed_count += 1;
                    if seed_count > MAX_SEEDS {
                        return Err(SurfaceError::Budget(format!(
                            "SES exceeds the {MAX_SEEDS}-seed budget"
                        )));
                    }
                    let fraction = field[index] / (field[index] - field[next]);
                    let mut seed = [x as f32, y as f32, z as f32, 0.0];
                    seed[axis] += fraction;
                    // An edge belongs to the bin of its lower endpoint, including edge ties.
                    let bin = flatten(coord.map(|value| value / BIN_CELLS), bin_dims);
                    bins[bin].push(seed);
                }
            }
        }
    }
    if seed_count == 0 {
        return Err("SES could not locate an exterior probe boundary at this spacing".into());
    }
    Ok((bins, seed_count))
}

#[cfg(test)]
mod tests {
    use super::super::{PreparedSurface, SurfaceKind, tests::molecule};
    use super::*;
    use crate::scene::Style;

    #[test]
    fn enclosed_probe_centers_require_a_face_connected_route() {
        let dims = [5; 3];
        let mut state = vec![VACANT; 125];
        for z in 1..=3 {
            for y in 1..=3 {
                for x in 1..=3 {
                    state[flatten([x, y, z], dims)] = OCCUPIED;
                }
            }
        }
        let cavity = flatten([2, 2, 2], dims);
        state[cavity] = VACANT;
        state[flatten([1, 1, 1], dims)] = VACANT;
        mark_exterior(&mut state, dims, &Cancellation::default()).unwrap();
        assert_eq!(state[cavity], VACANT);
        state[0] = VACANT;
        state[flatten([1, 2, 2], dims)] = VACANT;
        // Reusing a classified grid requires resetting its visitation marks.
        for state in &mut state {
            if *state == EXTERIOR {
                *state = VACANT;
            }
        }
        mark_exterior(&mut state, dims, &Cancellation::default()).unwrap();
        assert_eq!(state[cavity], EXTERIOR);
    }

    #[test]
    fn exterior_scan_matches_voxel_connectivity_on_irregular_grids() {
        let dims = [11, 7, 5];
        let [width, height, depth] = dims.map(|dimension| dimension as usize);
        let plane = width * height;
        let steps = [1, width, plane];
        for salt in 1_usize..=12 {
            let mut state: Vec<_> = (0..plane * depth)
                .map(|i| {
                    let value = (i + salt * 5077).wrapping_mul(0x9e37_79b9);
                    if (value ^ (value >> 17)) % 9 < salt.min(8) {
                        OCCUPIED
                    } else {
                        VACANT
                    }
                })
                .collect();
            state[0] = VACANT;
            let mut expected = state.clone();
            let mut pending = vec![0_usize];
            expected[0] = EXTERIOR;
            while let Some(index) = pending.pop() {
                for (length, step) in [width, height, depth].into_iter().zip(steps) {
                    let coordinate = index / step % length;
                    for next in [
                        (coordinate > 0).then(|| index - step),
                        (coordinate + 1 < length).then_some(index + step),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        if expected[next] == VACANT {
                            expected[next] = EXTERIOR;
                            pending.push(next);
                        }
                    }
                }
            }
            mark_exterior(&mut state, dims, &Cancellation::default()).unwrap();
            assert_eq!(state, expected, "grid {salt}");
        }
    }

    #[test]
    fn probe_boundary_recovers_two_and_three_sphere_reentrant_depth() {
        let mut molecule = molecule();
        molecule.visible.fill(false);
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Ses,
            surface_spacing: 0.25,
            ..Style::default()
        };
        let radius = 1.7_f32;
        let probe = 1.4_f32;
        let atom_distance = 4.0_f32;
        let half = atom_distance / 2.0;
        let triangle_radius = atom_distance / 3.0_f32.sqrt();
        let pair = [[-half, 0.0, 0.0], [half, 0.0, 0.0]];
        let triangle = [
            [-half, -triangle_radius / 2.0, 0.0],
            [half, -triangle_radius / 2.0, 0.0],
            [0.0, triangle_radius, 0.0],
        ];
        for (positions, offset) in [
            (pair.as_slice(), half),
            (triangle.as_slice(), triangle_radius),
        ] {
            for (slot, &point) in positions.iter().enumerate() {
                molecule.atoms[slot].pos = point;
                molecule.atoms[slot].vdw = radius;
                molecule.visible[slot] = true;
            }
            let prepared = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
            let ses = prepared.ses.unwrap();
            let grid = prepared.grid;
            // Along the symmetry axis, the closest point on the continuous
            // exterior is on the intersection circle (pair) or triple point.
            let expected_depth = ((radius + probe).powi(2) - offset.powi(2)).sqrt();
            let query = [0.0, 0.0, expected_depth - probe];
            let distance = ses
                .positions
                .iter()
                .map(|seed| {
                    let point =
                        std::array::from_fn(|axis| grid.origin[axis] + seed[axis] * grid.spacing);
                    super::super::distance_squared(query, point).sqrt()
                })
                .fold(f32::INFINITY, f32::min);
            assert!(
                (distance - probe).abs() < 0.08,
                "reentrant offset at {query:?}: {distance}"
            );
        }
    }
}
