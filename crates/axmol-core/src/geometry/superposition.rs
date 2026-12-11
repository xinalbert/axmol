//! Least-squares rigid fitting in Å using Horn's unit-quaternion formulation.

use std::{error::Error, fmt};

use crate::{CoordinateFrame, CoordinateFrameError, PositionAngstrom};

use super::{cartesian_distance, cross, dot, subtract};

type Point = PositionAngstrom;

/// Corresponding coordinates from the moving and reference structures, in Å.
#[derive(Clone, Copy, Debug)]
pub struct PointPair {
    /// Point to move.
    pub mobile: Point,
    /// Matching point in the reference system.
    pub target: Point,
}

/// Proper Cartesian rotation and translation from the mobile frame to the target frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigidTransform {
    mobile_center: Point,
    target_center: Point,
    rotation: [Point; 3],
}

impl RigidTransform {
    /// Validates a row-major rotation matrix and translation vector in Å.
    ///
    /// # Errors
    ///
    /// Rejects a non-finite translation or a rotation whose row products or
    /// determinant differ by more than 1e-10 from those of a proper rotation.
    pub fn new(rotation: [[f64; 3]; 3], translation: PositionAngstrom) -> Result<Self, FitError> {
        let [x, y, z] = rotation;
        let terms = [
            dot(x, x) - 1.0,
            dot(y, y) - 1.0,
            dot(z, z) - 1.0,
            dot(x, y),
            dot(x, z),
            dot(y, z),
            dot(x, cross(y, z)) - 1.0,
        ];
        if !terms.into_iter().all(|term| term.abs() <= 1e-10) {
            return Err(FitError::InvalidRotation);
        }
        if !translation.into_iter().all(f64::is_finite) {
            return Err(FitError::NumericRange);
        }
        Ok(Self {
            mobile_center: [0.0; 3],
            target_center: translation,
            rotation,
        })
    }

    /// Returns the row-major rotation matrix.
    #[must_use]
    pub const fn rotation(&self) -> [[f64; 3]; 3] {
        self.rotation
    }

    /// Returns the translation vector in Å for the equation `target = R * mobile + t`.
    #[must_use]
    pub fn translation(&self) -> PositionAngstrom {
        self.apply([0.0; 3])
    }

    /// Transforms a Cartesian point in Å. Unrepresentable results may be non-finite.
    #[must_use]
    pub fn apply(&self, point: PositionAngstrom) -> PositionAngstrom {
        let local = subtract(point, self.mobile_center);
        std::array::from_fn(|axis| self.target_center[axis] + dot(self.rotation[axis], local))
    }

    /// Transforms the frame's present coordinates and retains the frame metadata.
    ///
    /// The stored unit cell stays in its original reference axes. This operation
    /// is a Cartesian fit of the atoms within that reference frame.
    ///
    /// # Errors
    ///
    /// Reports an unrepresentable transformed coordinate.
    pub fn apply_to_frame(
        &self,
        frame: &CoordinateFrame,
    ) -> Result<CoordinateFrame, CoordinateFrameError> {
        let updates: Vec<_> = frame
            .present_positions()
            .map(|(index, point)| (index, self.apply(point)))
            .collect();
        frame.with_updated_positions(&updates)
    }
}

/// Least-squares superposition and fit statistics. RMSD values are in Å.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Superposition {
    /// Transform from mobile coordinates to the target coordinate system.
    pub transform: RigidTransform,
    /// RMSD of the final retained pairs after applying the transform.
    pub rmsd: f64,
    /// Number of pairs used by the final fit.
    pub pairs: usize,
    /// RMSD after the initial fit on all supplied pairs.
    pub initial_rmsd: f64,
    /// Number of pairs initially supplied.
    pub initial_pairs: usize,
    /// Number of refinement cycles that removed an outlier and refit the transform.
    pub cycles: usize,
}

/// Invalid input or an underdetermined least-squares fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitError {
    /// Fewer than three pairs were supplied or retained.
    InsufficientPairs,
    /// A coordinate in a pair was non-finite. The index is zero-based.
    NonFinitePair(usize),
    /// The fitted rotation could not be determined uniquely.
    Degenerate,
    /// The fit, transform or residual exceeds the numeric range.
    NumericRange,
    /// A refinement cutoff must be positive and finite.
    InvalidCutoff,
    /// A supplied matrix did not describe a proper rotation.
    InvalidRotation,
}

impl fmt::Display for FitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientPairs => {
                formatter.write_str("align requires at least three matching atom pairs")
            }
            Self::NonFinitePair(index) => {
                write!(formatter, "point pair {index} has non-finite coordinates")
            }
            Self::Degenerate => {
                formatter.write_str("align rotation is ambiguous for the matched atom coordinates")
            }
            Self::NumericRange => {
                formatter.write_str("rigid transform or RMSD exceeds the numeric range")
            }
            Self::InvalidCutoff => {
                formatter.write_str("align cutoff must be positive and finite in Å")
            }
            Self::InvalidRotation => {
                formatter.write_str("matrix must be a finite, right-handed, orthonormal rotation")
            }
        }
    }
}

impl Error for FitError {}

/// Fits corresponding mobile and target coordinates by a least-squares proper rotation.
///
/// # Errors
///
/// Reports too few pairs, non-finite coordinates, an ambiguous rotation or an
/// unrepresentable result.
pub fn superpose(pairs: &[PointPair]) -> Result<Superposition, FitError> {
    if let Some(index) = pairs.iter().position(|pair| {
        !pair
            .mobile
            .into_iter()
            .chain(pair.target)
            .all(f64::is_finite)
    }) {
        return Err(FitError::NonFinitePair(index));
    }
    let transform = fit(pairs)?;
    let rmsd = rmsd(&transform, pairs)?;
    Ok(Superposition {
        transform,
        rmsd,
        pairs: pairs.len(),
        initial_rmsd: rmsd,
        initial_pairs: pairs.len(),
        cycles: 0,
    })
}

/// Fits all pairs, then refits after discarding residuals above a cutoff in Å.
///
/// # Errors
///
/// Reports an invalid cutoff or a failed fit, including too few pairs after
/// rejection. A zero cycle limit keeps the initial fit.
pub fn refine_superposition(
    mut pairs: Vec<PointPair>,
    cutoff_angstrom: f64,
    cycles: usize,
) -> Result<Superposition, FitError> {
    if !cutoff_angstrom.is_finite() || cutoff_angstrom <= 0.0 {
        return Err(FitError::InvalidCutoff);
    }
    let mut result = superpose(&pairs)?;
    for _ in 0..cycles {
        let count = pairs.len();
        pairs.retain(|pair| {
            cartesian_distance(result.transform.apply(pair.mobile), pair.target) <= cutoff_angstrom
        });
        if pairs.len() == count {
            break;
        }
        result.transform = fit(&pairs)?;
        result.rmsd = rmsd(&result.transform, &pairs)?;
        result.pairs = pairs.len();
        result.cycles += 1;
    }
    Ok(result)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "allocated atom-pair counts fit exactly in f64"
)]
fn rmsd(transform: &RigidTransform, pairs: &[PointPair]) -> Result<f64, FitError> {
    let scale = (pairs.len() as f64).sqrt().recip();
    let value = pairs.iter().fold(0.0_f64, |norm, pair| {
        norm.hypot(cartesian_distance(transform.apply(pair.mobile), pair.target) * scale)
    });
    if value.is_finite() {
        Ok(value)
    } else {
        Err(FitError::NumericRange)
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "allocated atom-pair counts fit exactly in f64"
)]
fn fit(pairs: &[PointPair]) -> Result<RigidTransform, FitError> {
    if pairs.len() < 3 {
        return Err(FitError::InsufficientPairs);
    }
    let center = |point: fn(&PointPair) -> Point| {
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
    let transform = RigidTransform {
        mobile_center,
        target_center,
        rotation,
    };
    if !transform.translation().into_iter().all(f64::is_finite) {
        return Err(FitError::NumericRange);
    }
    Ok(transform)
}

fn largest_eigenvector(mut matrix: [[f64; 4]; 4]) -> Result<[f64; 4], FitError> {
    const OFF_DIAGONAL: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    if !matrix.iter().flatten().all(|value| value.is_finite()) {
        return Err(FitError::NumericRange);
    }
    let scale = matrix
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(0.0, f64::max);
    if scale == 0.0 {
        return Err(FitError::Degenerate);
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
            .ok_or(FitError::Degenerate)?;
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
        return Err(FitError::Degenerate);
    }
    Ok(vectors.map(|row| row[indices[0]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitted_rotation_and_translation_match_the_known_points() {
        let mobile = [[1., 2., 3.], [4., -5., 6.], [3., 4., -1.], [8., 9., -2.]];
        let result = refine_superposition(
            mobile
                .map(|[x, y, z]| PointPair {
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
        let pairs = [[0.0; 3], [1.0; 3], [2.0; 3]].map(|point| PointPair {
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
            .map(|point| PointPair {
                mobile: point,
                target: point,
            })
            .to_vec();
        pairs[6].target[2] = 7.0;
        let all = refine_superposition(pairs.clone(), 2.0, 0).unwrap();
        assert_eq!(all.pairs, 7);
        assert!(all.rmsd > 2.0);
        let refined = refine_superposition(pairs, 2.0, 5).unwrap();
        assert_eq!(
            (refined.initial_pairs, refined.pairs, refined.cycles),
            (7, 6, 1)
        );
        assert!(refined.rmsd < 1e-12);
    }
}
