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
}

impl SesSeeds {
    pub(super) fn build(
        surface: &PreparedSurface,
        probe: f32,
        cancel: &Cancellation,
    ) -> Result<Self, SurfaceError> {
        let dims = surface.grid.cells.map(|cells| cells + 1);
        let field = expanded_field(surface, dims, cancel)?;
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
    cancel: &Cancellation,
) -> Result<Vec<f32>, SurfaceError> {
    let grid = surface.grid;
    let mut field = Vec::with_capacity(surface.point_count());
    for z in 0..dims[2] {
        cancel.check()?;
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let coord = [x, y, z];
                let bin = flatten(coord.map(|axis| axis / BIN_CELLS), grid.bins);
                let start = surface.bin_offsets[bin] as usize;
                let end = surface.bin_offsets[bin + 1] as usize;
                let point = std::array::from_fn(|axis| {
                    grid.origin[axis] + coord[axis] as f32 * grid.spacing
                });
                let signed = surface.bin_atom_indices[start..end]
                    .iter()
                    .map(|&index| {
                        let atom = surface.atoms[index as usize];
                        super::distance_squared(point, atom.center).sqrt() - atom.radius
                    })
                    .fold(2.0 * grid.spacing, f32::min);
                field.push(signed);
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
    let strides = [1, dims[0] as usize, dims[0] as usize * dims[1] as usize];
    let mut pending = Vec::new();
    state[0] = EXTERIOR;
    pending.push(0_usize);
    let mut visited = 0_usize;
    while let Some(index) = pending.pop() {
        if visited.is_multiple_of(4096) {
            cancel.check()?;
        }
        visited += 1;
        for axis in 0..3 {
            let stride = strides[axis];
            let coordinate = index / stride % dims[axis] as usize;
            if coordinate > 0 && state[index - stride] == VACANT {
                state[index - stride] = EXTERIOR;
                pending.push(index - stride);
            }
            if coordinate + 1 < dims[axis] as usize && state[index + stride] == VACANT {
                state[index + stride] = EXTERIOR;
                pending.push(index + stride);
            }
        }
    }
    Ok(())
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
