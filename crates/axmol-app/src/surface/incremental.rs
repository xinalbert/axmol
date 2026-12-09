use super::PreparedSurface;
#[cfg(feature = "desktop")]
use super::{SurfaceGrid, flatten};

#[cfg(feature = "offscreen")]
pub(crate) struct SurfaceChanges {
    pub field_bins: Vec<u32>,
    pub mesh_mask: Option<Vec<u32>>,
}

impl PreparedSurface {
    /// Finds bins whose sampled atom inputs differ, including their existing
    /// field-support padding. Indices are compared as well as atom data since
    /// the GPU field packs indices into the current atom table.
    pub(super) fn changed_atom_bins(&self, previous: &Self) -> Option<Vec<bool>> {
        if self.grid != previous.grid {
            return None;
        }
        Some(
            (0..self.bin_offsets.len() - 1)
                .map(|bin| {
                    let current = self.bin_atoms(bin);
                    let old = previous.bin_atoms(bin);
                    current != old
                        || current
                            .iter()
                            .any(|&atom| self.atoms[atom as usize] != previous.atoms[atom as usize])
                })
                .collect(),
        )
    }

    fn bin_atoms(&self, bin: usize) -> &[u32] {
        &self.bin_atom_indices[self.bin_offsets[bin] as usize..self.bin_offsets[bin + 1] as usize]
    }

    /// GPU field samples can be copied on an identical lattice. SES additionally
    /// invalidates changed exterior bits and points within reach of changed seeds.
    #[cfg(feature = "desktop")]
    pub(crate) fn changes(&self, previous: &Self) -> Option<SurfaceChanges> {
        if self.gaussian != previous.gaussian
            || (self.atoms.len() <= 65_536) != (previous.atoms.len() <= 65_536)
        {
            return None;
        }
        let mut changed = self.changed_atom_bins(previous)?;
        match (&self.ses, &previous.ses) {
            (Some(current), Some(old)) => current.mark_changes(old, self.grid, &mut changed),
            (None, None) => {}
            _ => return None,
        }
        let bin_count = changed.len();
        let field_bins: Vec<_> = changed
            .into_iter()
            .enumerate()
            .filter(|&(_, changed)| changed)
            .map(|(bin, _)| u32::try_from(bin).expect("bounded surface bin index"))
            .collect();
        if field_bins.len() * 2 >= bin_count {
            return None;
        }
        // Cells use corner samples and an extra grid point for each normal
        // component. Include the neighboring bins when retaining triangles.
        // A corner without a contributor can use atom zero as a fallback.
        let mesh_mask = (self.atoms.first() == previous.atoms.first())
            .then(|| {
                let mut mask = vec![0; bin_count];
                for &bin in &field_bins {
                    for_neighboring_bins(bin, 1, self.grid.bins, |index| mask[index] = 1);
                }
                mask
            })
            .filter(|mask| mask.iter().filter(|&&dirty| dirty != 0).count() * 2 < bin_count);
        Some(SurfaceChanges {
            field_bins,
            mesh_mask,
        })
    }
}

#[cfg(feature = "desktop")]
impl super::SesSeeds {
    fn mark_changes(&self, old: &Self, grid: SurfaceGrid, changed: &mut [bool]) {
        use super::BIN_CELLS;

        let dims = grid.cells.map(|cells| cells + 1);
        let point_count = dims.into_iter().map(|dim| dim as usize).product::<usize>();
        let words = point_count.div_ceil(32);
        for (word, (&current, &old)) in self.grid[..words]
            .iter()
            .zip(&old.grid[..words])
            .enumerate()
        {
            let mut difference = current ^ old;
            while difference != 0 {
                let index = word * 32 + difference.trailing_zeros() as usize;
                let point = coordinate(u32::try_from(index).expect("bounded surface point"), dims);
                changed[flatten(point.map(|axis| axis / BIN_CELLS), grid.bins)] = true;
                difference &= difference - 1;
            }
        }
        // Match ses_distance in WGSL. At least one cell of the reach covers
        // the offset between a seed and the lower lattice endpoint of its bin.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive bounded SES probe and spacing"
        )]
        let reach = ((self.probe / grid.spacing + 2.0).ceil() as u32 + 1).div_ceil(BIN_CELLS);
        let seeds = |offsets: &[u32], bin: usize| offsets[bin] as usize..offsets[bin + 1] as usize;
        for bin in 0..changed.len() {
            if self.positions[seeds(&self.grid[words..], bin)]
                == old.positions[seeds(&old.grid[words..], bin)]
            {
                continue;
            }
            for_neighboring_bins(
                u32::try_from(bin).expect("bounded surface bin"),
                reach,
                grid.bins,
                |index| changed[index] = true,
            );
        }
    }
}

#[cfg(feature = "desktop")]
fn for_neighboring_bins(bin: u32, reach: u32, dims: [u32; 3], mut visit: impl FnMut(usize)) {
    let center = coordinate(bin, dims);
    let lo = center.map(|axis| axis.saturating_sub(reach));
    let hi: [u32; 3] = std::array::from_fn(|axis| (center[axis] + reach).min(dims[axis] - 1));
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                visit(flatten([x, y, z], dims));
            }
        }
    }
}

#[cfg(feature = "desktop")]
fn coordinate(index: u32, dims: [u32; 3]) -> [u32; 3] {
    [
        index % dims[0],
        index / dims[0] % dims[1],
        index / (dims[0] * dims[1]),
    ]
}
