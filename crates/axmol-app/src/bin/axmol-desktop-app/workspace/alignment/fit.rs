//! Least-squares rigid fitting in Å using Horn's unit-quaternion formulation.

use axmol_core::PositionAngstrom;

type Point = PositionAngstrom;

#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    pub mobile: Point,
    pub target: Point,
}

#[derive(Debug)]
pub(super) struct Transform {
    mobile_center: Point,
    target_center: Point,
    rotation: [Point; 3],
}

impl Transform {
    pub(super) fn apply(&self, point: Point) -> Point {
        let local = subtract(point, self.mobile_center);
        std::array::from_fn(|axis| self.target_center[axis] + dot(self.rotation[axis], local))
    }

    fn squared_error(&self, pair: Pair) -> f64 {
        let delta = subtract(self.apply(pair.mobile), pair.target);
        dot(delta, delta)
    }
}

#[derive(Debug)]
pub(super) struct Fit {
    pub transform: Transform,
    pub rmsd: f64,
    pub pairs: usize,
    pub initial_rmsd: f64,
    pub initial_pairs: usize,
    pub cycles: usize,
}

pub(super) fn refine(mut pairs: Vec<Pair>, cutoff: f64, cycles: usize) -> Result<Fit, String> {
    let mut transform = fit(&pairs)?;
    let initial_rmsd = rmsd(&transform, &pairs);
    let initial_pairs = pairs.len();
    let mut completed = 0;
    let cutoff_squared = cutoff * cutoff;
    for _ in 0..cycles {
        let count = pairs.len();
        pairs.retain(|&pair| transform.squared_error(pair) <= cutoff_squared);
        if pairs.len() == count {
            break;
        }
        transform = fit(&pairs).map_err(|error| format!("align refinement: {error}"))?;
        completed += 1;
    }
    Ok(Fit {
        rmsd: rmsd(&transform, &pairs),
        transform,
        pairs: pairs.len(),
        initial_rmsd,
        initial_pairs,
        cycles: completed,
    })
}

#[expect(
    clippy::cast_precision_loss,
    reason = "allocated atom-pair counts fit exactly in f64"
)]
fn rmsd(transform: &Transform, pairs: &[Pair]) -> f64 {
    (pairs
        .iter()
        .map(|&pair| transform.squared_error(pair))
        .sum::<f64>()
        / pairs.len() as f64)
        .sqrt()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "allocated atom-pair counts fit exactly in f64"
)]
fn fit(pairs: &[Pair]) -> Result<Transform, &'static str> {
    if pairs.len() < 3 {
        return Err("align requires at least three matching atom pairs");
    }
    let center = |point: fn(&Pair) -> Point| {
        let total = pairs.iter().fold([0.0; 3], |total, pair| {
            let point = point(pair);
            std::array::from_fn(|axis| total[axis] + point[axis])
        });
        total.map(|coordinate| coordinate / pairs.len() as f64)
    };
    let mobile_center = center(|pair| pair.mobile);
    let target_center = center(|pair| pair.target);
    let mut covariance = [[0.0; 3]; 3];
    for pair in pairs {
        let mobile = subtract(pair.mobile, mobile_center);
        let target = subtract(pair.target, target_center);
        for (row, x) in covariance.iter_mut().zip(mobile) {
            for (value, y) in row.iter_mut().zip(target) {
                *value += x * y;
            }
        }
    }
    // Horn (1987), DOI 10.1364/JOSAA.4.000629, section 4.
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = covariance;
    let quaternion = largest_eigenvector([
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ])?;
    let [w, x, y, z] = quaternion;
    let rotation = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    Ok(Transform {
        mobile_center,
        target_center,
        rotation,
    })
}

fn largest_eigenvector(mut matrix: [[f64; 4]; 4]) -> Result<[f64; 4], &'static str> {
    const DEGENERATE: &str = "align rotation is ambiguous for the matched atom coordinates";
    const OFF_DIAGONAL: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let scale = matrix
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(0.0, f64::max);
    if scale == 0.0 || !scale.is_finite() {
        return Err(DEGENERATE);
    }
    for value in matrix.iter_mut().flatten() {
        *value /= scale;
    }
    let mut vectors: [[f64; 4]; 4] =
        std::array::from_fn(|row| std::array::from_fn(|col| if row == col { 1.0 } else { 0.0 }));
    for _ in 0..64 {
        let &(i, j) = OFF_DIAGONAL
            .iter()
            .max_by(|&&(a, b), &&(c, d)| matrix[a][b].abs().total_cmp(&matrix[c][d].abs()))
            .ok_or(DEGENERATE)?;
        let off = matrix[i][j];
        if off.abs() < 1e-14 {
            break;
        }
        let angle = 0.5 * (2.0 * off).atan2(matrix[i][i] - matrix[j][j]);
        let (sine, cosine) = angle.sin_cos();
        let rotate = |a, b| (cosine * a + sine * b, -sine * a + cosine * b);
        for row in &mut matrix {
            (row[i], row[j]) = rotate(row[i], row[j]);
        }
        let (left, right) = matrix.split_at_mut(j);
        for (a, b) in left[i].iter_mut().zip(&mut right[0]) {
            (*a, *b) = rotate(*a, *b);
        }
        for row in &mut vectors {
            (row[i], row[j]) = rotate(row[i], row[j]);
        }
    }
    let mut indices = [0, 1, 2, 3];
    indices.sort_by(|&a, &b| matrix[b][b].total_cmp(&matrix[a][a]));
    if matrix[indices[0]][indices[0]] - matrix[indices[1]][indices[1]] < 1e-12 {
        return Err(DEGENERATE);
    }
    Ok(vectors.map(|row| row[indices[0]]))
}

fn subtract(left: Point, right: Point) -> Point {
    std::array::from_fn(|axis| left[axis] - right[axis])
}

fn dot(left: Point, right: Point) -> f64 {
    left.into_iter().zip(right).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitted_rotation_and_translation_match_the_known_points() {
        let mobile = [[1., 2., 3.], [4., -5., 6.], [3., 4., -1.], [8., 9., -2.]];
        let result = refine(
            mobile
                .map(|[x, y, z]| Pair {
                    mobile: [x, y, z],
                    target: [9. - y, x - 2., z + 4.],
                })
                .to_vec(),
            2.0,
            5,
        )
        .unwrap();
        assert_eq!(result.pairs, 4);
        assert!(result.rmsd < 1e-12);
        let extra = result.transform.apply([4., 7., 3.]);
        assert!(
            subtract(extra, [2., 2., 7.])
                .iter()
                .all(|value| value.abs() < 1e-12)
        );
    }

    #[test]
    fn collinear_pairs_cannot_determine_a_rigid_rotation() {
        let pairs = [[0.0; 3], [1.0; 3], [2.0; 3]].map(|point| Pair {
            mobile: point,
            target: point,
        });
        assert!(fit(&pairs).is_err());
    }

    #[test]
    fn refinement_rejects_an_outlier_at_the_angstrom_cutoff() {
        let mobile = [
            [-2., 0., 0.],
            [2., 0., 0.],
            [0., -2., 0.],
            [0., 2., 0.],
            [0., 0., -2.],
            [0., 0., 2.],
            [0., 0., 0.],
        ];
        let mut pairs = mobile
            .map(|point| Pair {
                mobile: point,
                target: point,
            })
            .to_vec();
        pairs[6].target[2] = 7.0;
        let all = refine(pairs.clone(), 2.0, 0).unwrap();
        assert_eq!(all.pairs, 7);
        assert!(all.rmsd > 2.0);
        let refined = refine(pairs, 2.0, 5).unwrap();
        assert_eq!(
            (refined.initial_pairs, refined.pairs, refined.cycles),
            (7, 6, 1)
        );
        assert!(refined.rmsd < 1e-12);
    }
}
