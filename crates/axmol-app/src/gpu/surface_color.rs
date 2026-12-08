//! Bounded spatial index for surface fields with finite support.

const CELL_WIDTH: f32 = 6.0;
const HEADER_WORDS: usize = 8;
const MAX_CELLS: usize = 262_144;
const MAX_REFERENCES: usize = 4_000_000;

/// Each query cell contains the contributors in its own and adjacent cells,
/// in original contributor order. The shader still applies the exact cutoff.
/// An empty index requests the existing direct summation path.
#[expect(
    clippy::cast_possible_truncation,
    reason = "coordinates and cells are checked against bounded ranges"
)]
pub(super) fn local_index(kind: u32, contributors: &[[f32; 4]]) -> Option<Vec<u32>> {
    if !matches!(kind, 2..=5) {
        return None;
    }
    let stride = if kind == 3 { 2 } else { 1 };
    let count = contributors.len() / stride;
    if count < 64 || count.checked_mul(27)? > MAX_REFERENCES {
        return None;
    }
    let mut cells = Vec::with_capacity(count);
    let mut lower = [i32::MAX; 3];
    let mut upper = [i32::MIN; 3];
    for row in contributors.iter().step_by(stride) {
        let mut cell = [0; 3];
        for axis in 0..3 {
            if !row[axis].is_finite() || row[axis].abs() > 1_000_000.0 {
                return None;
            }
            cell[axis] = (row[axis] / CELL_WIDTH).floor() as i32;
            lower[axis] = lower[axis].min(cell[axis] - 1);
            upper[axis] = upper[axis].max(cell[axis] + 1);
        }
        cells.push(cell);
    }
    let dims = std::array::from_fn::<_, 3, _>(|axis| {
        usize::try_from(upper[axis] - lower[axis] + 1).unwrap()
    });
    let cell_count = dims.into_iter().try_fold(1_usize, usize::checked_mul)?;
    if cell_count > MAX_CELLS {
        return None;
    }
    let mut bins = vec![Vec::new(); cell_count];
    for (index, cell) in cells.into_iter().enumerate() {
        let [x, y, z] =
            std::array::from_fn(|axis| usize::try_from(cell[axis] - lower[axis]).unwrap());
        let index = u32::try_from(index).ok()?;
        for iz in z - 1..=z + 1 {
            for iy in y - 1..=y + 1 {
                for ix in x - 1..=x + 1 {
                    bins[(iz * dims[1] + iy) * dims[0] + ix].push(index);
                }
            }
        }
    }
    let start = HEADER_WORDS + cell_count + 1;
    let mut words = Vec::with_capacity(start + count * 27);
    words.extend(dims.map(|dim| u32::try_from(dim).unwrap()));
    words.push(0);
    words.extend(lower.map(|value| u32::from_ne_bytes(value.to_ne_bytes())));
    words.push(0);
    let mut offset = start;
    for bin in &bins {
        words.push(u32::try_from(offset).ok()?);
        offset += bin.len();
    }
    words.push(u32::try_from(offset).ok()?);
    words.extend(bins.into_iter().flatten());
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(
        clippy::cast_precision_loss,
        reason = "the test grid spans only a few cells"
    )]
    fn query_cells_contain_every_neighbor_in_original_order() {
        let positions: Vec<_> = (0..80_u16)
            .map(|i| {
                [
                    f32::from(i % 13) * 2.3 - 12.0,
                    f32::from(i / 13) * 1.7,
                    -5.9,
                    1.0,
                ]
            })
            .collect();
        let words = local_index(2, &positions).unwrap();
        let [nx, ny, nz] = [words[0], words[1], words[2]].map(|value| value as usize);
        let lower =
            [words[4], words[5], words[6]].map(|value| i32::from_ne_bytes(value.to_ne_bytes()));
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let cell = (z * ny + y) * nx + x;
                    let candidates = &words[words[HEADER_WORDS + cell] as usize
                        ..words[HEADER_WORDS + cell + 1] as usize];
                    assert!(candidates.windows(2).all(|pair| pair[0] < pair[1]));
                    for (i, row) in positions.iter().enumerate() {
                        let query = [x, y, z];
                        let gap_squared: f32 = (0..3)
                            .map(|axis| {
                                let lo = CELL_WIDTH
                                    * (lower[axis] + i32::try_from(query[axis]).unwrap()) as f32;
                                let gap =
                                    (lo - row[axis]).max(row[axis] - lo - CELL_WIDTH).max(0.0);
                                gap * gap
                            })
                            .sum();
                        if gap_squared < 25.0 {
                            assert!(candidates.contains(&u32::try_from(i).unwrap()));
                        }
                    }
                }
            }
        }
    }
}
