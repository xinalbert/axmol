//! Global protein sequence alignment with affine gap penalties.

use super::SelectedResidue;

// Henikoff and Henikoff (1992), DOI 10.1073/pnas.89.22.10915.
// The 20 standard residue rows and columns are in NCBI BLOSUM62 order.
const AMINO_ACIDS: &[u8; 20] = b"ARNDCQEGHILKMFPSTWYV";
const BLOSUM62: [[i8; 20]; 20] = [
    [
        4, -1, -2, -2, 0, -1, -1, 0, -2, -1, -1, -1, -1, -2, -1, 1, 0, -3, -2, 0,
    ],
    [
        -1, 5, 0, -2, -3, 1, 0, -2, 0, -3, -2, 2, -1, -3, -2, -1, -1, -3, -2, -3,
    ],
    [
        -2, 0, 6, 1, -3, 0, 0, 0, 1, -3, -3, 0, -2, -3, -2, 1, 0, -4, -2, -3,
    ],
    [
        -2, -2, 1, 6, -3, 0, 2, -1, -1, -3, -4, -1, -3, -3, -1, 0, -1, -4, -3, -3,
    ],
    [
        0, -3, -3, -3, 9, -3, -4, -3, -3, -1, -1, -3, -1, -2, -3, -1, -1, -2, -2, -1,
    ],
    [
        -1, 1, 0, 0, -3, 5, 2, -2, 0, -3, -2, 1, 0, -3, -1, 0, -1, -2, -1, -2,
    ],
    [
        -1, 0, 0, 2, -4, 2, 5, -2, 0, -3, -3, 1, -2, -3, -1, 0, -1, -3, -2, -2,
    ],
    [
        0, -2, 0, -1, -3, -2, -2, 6, -2, -4, -4, -2, -3, -3, -2, 0, -2, -2, -3, -3,
    ],
    [
        -2, 0, 1, -1, -3, 0, 0, -2, 8, -3, -3, -1, -2, -1, -2, -1, -2, -2, 2, -3,
    ],
    [
        -1, -3, -3, -3, -1, -3, -3, -4, -3, 4, 2, -3, 1, 0, -3, -2, -1, -3, -1, 3,
    ],
    [
        -1, -2, -3, -4, -1, -2, -3, -4, -3, 2, 4, -2, 2, 0, -3, -2, -1, -2, -1, 1,
    ],
    [
        -1, 2, 0, -1, -3, 1, 1, -2, -1, -3, -2, 5, -1, -3, -1, 0, -1, -3, -2, -2,
    ],
    [
        -1, -1, -2, -3, -1, 0, -2, -3, -2, 1, 2, -1, 5, 0, -2, -1, -1, -1, -1, 1,
    ],
    [
        -2, -3, -3, -3, -2, -3, -3, -3, -1, 0, 0, -3, 0, 6, -4, -2, -2, 1, 3, -1,
    ],
    [
        -1, -2, -2, -1, -3, -1, -1, -2, -2, -3, -3, -1, -2, -4, 7, -1, -1, -4, -3, -2,
    ],
    [
        1, -1, 1, 0, -1, 0, 0, 0, -1, -2, -2, 0, -1, -2, -1, 4, 1, -3, -2, -2,
    ],
    [
        0, -1, 0, -1, -1, -1, -1, -2, -2, -1, -1, -1, -1, -2, -1, 1, 5, -2, -2, 0,
    ],
    [
        -3, -3, -4, -4, -2, -2, -3, -2, -2, -3, -2, -3, -1, 1, -4, -3, -2, 11, 2, -3,
    ],
    [
        -2, -2, -2, -3, -2, -1, -2, -3, 2, -1, -1, -2, -1, 3, -3, -2, -2, 2, 7, -1,
    ],
    [
        0, -3, -3, -3, -1, -2, -2, -3, -3, 3, 1, -2, 1, -1, -2, -2, 0, -3, -1, 4,
    ],
];

const MATCH: usize = 0;
const MOBILE_ONLY: usize = 1;
const TARGET_ONLY: usize = 2;
const UNREACHABLE: [f64; 3] = [f64::NEG_INFINITY; 3];
// The score uses two rows. Traceback uses one byte per grid cell.
const MAX_CELLS: usize = 16_000_000;

pub(super) fn match_residues(
    mobile: &[SelectedResidue<'_>],
    target: &[SelectedResidue<'_>],
    gap: f64,
    extend: f64,
) -> Result<Vec<(usize, usize)>, String> {
    let residues = |chain: &[SelectedResidue<'_>]| {
        chain
            .iter()
            .map(|residue| {
                AMINO_ACIDS
                    .iter()
                    .position(|&code| code == residue.code)
                    .ok_or("unsupported residue code for BLOSUM62")
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let mobile = residues(mobile)?;
    let target = residues(target)?;
    if target.len() <= mobile.len() {
        align(&mobile, &target, gap, extend)
    } else {
        Ok(align(&target, &mobile, gap, extend)?
            .into_iter()
            .map(|(target, mobile)| (mobile, target))
            .collect())
    }
}

fn align(
    mobile: &[usize],
    target: &[usize],
    gap: f64,
    extend: f64,
) -> Result<Vec<(usize, usize)>, String> {
    let columns = target.len() + 1;
    let cells = (mobile.len() + 1)
        .checked_mul(columns)
        .filter(|&cells| cells <= MAX_CELLS)
        .ok_or("selected chains exceed the alignment matrix budget")?;
    let mut trace = vec![0_u8; cells];
    let mut previous = vec![UNREACHABLE; columns];
    let mut current = vec![UNREACHABLE; columns];
    previous[0][MATCH] = 0.0;
    for j in 1..columns {
        let (score, state) = advance_gap(previous[j - 1], TARGET_ONLY, gap, extend);
        previous[j][TARGET_ONLY] = score;
        trace[j] = state << (2 * TARGET_ONLY);
    }
    for (i, &residue) in mobile.iter().enumerate() {
        let row = (i + 1) * columns;
        let (score, state) = advance_gap(previous[0], MOBILE_ONLY, gap, extend);
        current[0] = [f64::NEG_INFINITY, score, f64::NEG_INFINITY];
        trace[row] = state << (2 * MOBILE_ONLY);
        for (index, &target_residue) in target.iter().enumerate() {
            let j = index + 1;
            let (diagonal, match_state) = best(previous[j - 1]);
            let substitution = f64::from(BLOSUM62[residue][target_residue]);
            let (mobile_score, mobile_state) = advance_gap(previous[j], MOBILE_ONLY, gap, extend);
            let (target_score, target_state) =
                advance_gap(current[j - 1], TARGET_ONLY, gap, extend);
            current[j] = [diagonal + substitution, mobile_score, target_score];
            trace[row + j] =
                match_state | mobile_state << (2 * MOBILE_ONLY) | target_state << (2 * TARGET_ONLY);
        }
        std::mem::swap(&mut previous, &mut current);
    }

    let (score, mut state) = best(previous[columns - 1]);
    if !score.is_finite() {
        return Err("align gap penalties exceed the supported score range".into());
    }
    let (mut i, mut j) = (mobile.len(), target.len());
    let mut pairs = Vec::new();
    while i > 0 || j > 0 {
        let predecessor = (trace[i * columns + j] >> (2 * state)) & 3;
        match usize::from(state) {
            MATCH => {
                i -= 1;
                j -= 1;
                pairs.push((i, j));
            }
            MOBILE_ONLY => i -= 1,
            _ => j -= 1,
        }
        state = predecessor;
    }
    pairs.reverse();
    Ok(pairs)
}

fn best([paired, mobile, target]: [f64; 3]) -> (f64, u8) {
    if mobile > paired && mobile >= target {
        (mobile, 1)
    } else if target > paired {
        (target, 2)
    } else {
        (paired, 0)
    }
}

fn advance_gap(mut scores: [f64; 3], state: usize, gap: f64, extend: f64) -> (f64, u8) {
    for (previous, score) in scores.iter_mut().enumerate() {
        *score += if previous == state { extend } else { gap };
    }
    best(scores)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contiguous_insertion_preserves_flanking_matches() {
        let indices = |seq: &str| {
            seq.bytes()
                .map(|code| AMINO_ACIDS.iter().position(|&acid| acid == code).unwrap())
                .collect::<Vec<_>>()
        };
        let mobile = indices("MQKEWRV");
        let target = indices("MQKEHHHWRV");
        assert_eq!(
            align(&mobile, &target, -10.0, -0.5).unwrap(),
            [(0, 0), (1, 1), (2, 2), (3, 3), (4, 7), (5, 8), (6, 9)]
        );
    }
}
