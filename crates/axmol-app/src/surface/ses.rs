//! Exterior probe-center connectivity and subvoxel boundary samples.

use super::{BIN_CELLS, Cancellation, PreparedSurface, SurfaceError, flatten};
use std::thread;

const MAX_SEEDS: usize = 2_000_000;
const MAX_FIELD_WORKERS: usize = 8;
const MIN_POINTS_PER_WORKER: usize = 256 * 1024;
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

fn expanded_field(
    surface: &PreparedSurface,
    dims: [u32; 3],
    reuse: Option<&(&[f32], Vec<bool>)>,
    cancel: &Cancellation,
) -> Result<Vec<f32>, SurfaceError> {
    let workers_by_size =
        (surface.point_count() / MIN_POINTS_PER_WORKER).clamp(1, MAX_FIELD_WORKERS);
    let workers = if workers_by_size > 1 {
        workers_by_size.min(thread::available_parallelism().map_or(1, usize::from))
    } else {
        1
    };
    sample_expanded_field(surface, dims, reuse, cancel, workers)
}

fn sample_expanded_field(
    surface: &PreparedSurface,
    dims: [u32; 3],
    reuse: Option<&(&[f32], Vec<bool>)>,
    cancel: &Cancellation,
    workers: usize,
) -> Result<Vec<f32>, SurfaceError> {
    cancel.check()?;
    let mut field = vec![0.0; surface.point_count()];
    let plane_len = dims[0] as usize * dims[1] as usize;
    let planes_per_slab = (dims[2] as usize).div_ceil(workers);
    let slab_len = planes_per_slab * plane_len;
    let (first, rest) = field.split_at_mut(slab_len);
    if rest.is_empty() {
        fill_expanded_slab(surface, dims, reuse, cancel, 0, first)?;
        return Ok(field);
    }

    // Sample disjoint Z slabs. Connectivity is still evaluated on the joined field.
    thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(workers - 1);
        for (index, slab) in rest.chunks_mut(slab_len).enumerate() {
            let first_z = (index + 1) * planes_per_slab;
            jobs.push(
                thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        fill_expanded_slab(surface, dims, reuse, cancel, first_z, slab)
                    })
                    .map_err(|error| format!("cannot start SES field worker: {error}"))?,
            );
        }
        let mut result = fill_expanded_slab(surface, dims, reuse, cancel, 0, first);
        for job in jobs {
            let worker_result = job
                .join()
                .map_err(|_| SurfaceError::from("SES field worker stopped unexpectedly"))
                .and_then(|result| result);
            result = result.and(worker_result);
        }
        result
    })?;
    Ok(field)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the bounded grid has at most four million samples"
)]
fn fill_expanded_slab(
    surface: &PreparedSurface,
    dims: [u32; 3],
    reuse: Option<&(&[f32], Vec<bool>)>,
    cancel: &Cancellation,
    first_z: usize,
    slab: &mut [f32],
) -> Result<(), SurfaceError> {
    let grid = surface.grid;
    let width = dims[0] as usize;
    let height = dims[1] as usize;
    let first_z = u32::try_from(first_z).expect("bounded grid dimension");
    let upper_distance = 2.0 * grid.spacing;
    for (z, plane) in (first_z..).zip(slab.chunks_exact_mut(width * height)) {
        cancel.check()?;
        let point_z = grid.origin[2] + z as f32 * grid.spacing;
        for (y, row) in (0..dims[1]).zip(plane.chunks_exact_mut(width)) {
            let point_y = grid.origin[1] + y as f32 * grid.spacing;
            for (bin_x, samples) in (0..).zip(row.chunks_mut(BIN_CELLS as usize)) {
                let first_x = bin_x * BIN_CELLS;
                let bin = flatten([bin_x, y / BIN_CELLS, z / BIN_CELLS], grid.bins);
                if let Some((old, changed)) = reuse
                    && !changed[bin]
                {
                    let start = (z as usize * height + y as usize) * width + first_x as usize;
                    samples.copy_from_slice(&old[start..start + samples.len()]);
                    continue;
                }
                let start = surface.bin_offsets[bin] as usize;
                let end = surface.bin_offsets[bin + 1] as usize;
                let atoms = &surface.bin_atom_indices[start..end];
                if atoms.is_empty() {
                    samples.fill(upper_distance);
                    continue;
                }
                for (x, sample) in (first_x..).zip(samples) {
                    let point = [grid.origin[0] + x as f32 * grid.spacing, point_y, point_z];
                    *sample = atoms
                        .iter()
                        .map(|&index| {
                            let atom = surface.atoms[index as usize];
                            super::distance_squared(point, atom.center).sqrt() - atom.radius
                        })
                        .fold(upper_distance, f32::min);
                }
            }
        }
    }
    Ok(())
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
    fn parallel_field_matches_serial_sampling_and_reused_bins() {
        let imported = axmol_io::import_text(
            axmol_io::ImportFormat::Xyz,
            "4\nfixed bounds and moving atoms\nC -11 -12 -13\nC 11 12 13\nC -1.95 0 0\nC 1.95 0 0\n",
        )
        .unwrap();
        let mut molecule =
            crate::scene::Molecule::from_structure(&imported.structures()[0], 0, "surface");
        let style = Style {
            surface: true,
            surface_kind: SurfaceKind::Ses,
            ..Style::default()
        };
        let previous = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        molecule.atoms[3].pos = [2.15, 0.15, -0.1];
        let current = PreparedSurface::build(&molecule, &style).unwrap().unwrap();
        let changed = current.changed_atom_bins(&previous).unwrap();
        assert!(changed.contains(&false) && changed.contains(&true));
        let reuse = (previous.ses.as_ref().unwrap().expanded.as_slice(), changed);
        let dims = current.grid.cells.map(|cells| cells + 1);
        let cancel = Cancellation::default();
        let serial = sample_expanded_field(&current, dims, None, &cancel, 1).unwrap();
        for reuse in [None, Some(&reuse)] {
            let parallel = sample_expanded_field(&current, dims, reuse, &cancel, 8).unwrap();
            assert_eq!(parallel.len(), serial.len());
            assert!(
                parallel
                    .iter()
                    .zip(&serial)
                    .all(|(left, right)| left.to_bits() == right.to_bits())
            );
        }
    }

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
