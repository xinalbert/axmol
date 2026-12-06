use std::{error::Error, fmt, iter};

use crate::{Angstrom, PositionAngstrom};

const MAX_CANDIDATES: usize = 4096;

/// Crystallographic unit cell expressed in angstroms and degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitCell {
    lengths_angstrom: [Angstrom; 3],
    angles_degrees: [f64; 3],
    b: [Angstrom; 2],
    c: PositionAngstrom,
}

impl UnitCell {
    /// Builds a unit cell with positive finite lengths and non-degenerate angles.
    ///
    /// # Errors
    ///
    /// Returns [`UnitCellError`] when the lengths or angles cannot define a unit cell.
    pub fn new(
        lengths_angstrom: [Angstrom; 3],
        angles_degrees: [f64; 3],
    ) -> Result<Self, UnitCellError> {
        for (axis, length) in lengths_angstrom.into_iter().enumerate() {
            if !length.is_finite() || length <= 0.0 {
                return Err(UnitCellError::InvalidLength {
                    axis,
                    value: length,
                });
            }
        }
        for (axis, angle) in angles_degrees.into_iter().enumerate() {
            if !(angle.is_finite() && 0.0 < angle && angle < 180.0) {
                return Err(UnitCellError::InvalidAngle { axis, value: angle });
            }
        }

        // The four half-angle factors give the square root of the Gram
        // determinant without subtracting near-equal cosine products.
        let mut sorted = angles_degrees;
        sorted.sort_by(f64::total_cmp);
        let [small, middle, large] = sorted;
        let triangle_margin = small - (large - middle);
        let perimeter_margin = (180.0 - large) + (180.0 - middle) - small;
        if triangle_margin <= 0.0 || perimeter_margin <= 0.0 {
            return Err(UnitCellError::IncompatibleAngles { angles_degrees });
        }

        let [_, b, c] = lengths_angstrom;
        let [alpha, beta, gamma] = angles_degrees;
        if is_orthogonal(angles_degrees) {
            return Ok(Self {
                lengths_angstrom,
                angles_degrees,
                b: [0.0, b],
                c: [0.0, 0.0, c],
            });
        }

        let [cos_alpha, cos_beta, cos_gamma] = angles_degrees.map(cos_degrees);
        let sin_gamma = sin_degrees(gamma);
        let volume_factor = 2.0
            * [
                perimeter_margin * 0.5,
                triangle_margin * 0.5,
                (large - middle + small) * 0.5,
                (large - small + middle) * 0.5,
            ]
            .into_iter()
            .map(|angle| sin_degrees(angle).sqrt())
            .product::<f64>();
        // This factorization also keeps c_y accurate when alpha and beta are
        // almost equal and gamma is small.
        let mean = (alpha + beta) * 0.5;
        let half_difference = ((alpha - beta) * 0.5).to_radians();
        let cy = if gamma < 90.0 {
            let cos_difference = -2.0 * sin_degrees(mean) * half_difference.sin();
            cos_difference / sin_gamma + cos_beta * (gamma * 0.5).to_radians().tan()
        } else if gamma > 90.0 {
            let mean_offset = ((90.0 - alpha) + (90.0 - beta)) * 0.5;
            let cos_sum = 2.0 * mean_offset.to_radians().sin() * half_difference.cos();
            cos_sum / sin_gamma - cos_beta * ((180.0 - gamma) * 0.5).to_radians().tan()
        } else {
            cos_alpha
        };
        Ok(Self {
            lengths_angstrom,
            angles_degrees,
            b: [b * cos_gamma, b * sin_gamma],
            c: [c * cos_beta, c * cy, c * (volume_factor / sin_gamma)],
        })
    }

    /// Returns the a, b, c lengths in angstroms.
    #[must_use]
    pub const fn lengths_angstrom(&self) -> [Angstrom; 3] {
        self.lengths_angstrom
    }

    /// Returns alpha, beta, gamma angles in degrees.
    #[must_use]
    pub const fn angles_degrees(&self) -> [f64; 3] {
        self.angles_degrees
    }

    /// Converts fractional coordinates to angstroms with **a** along x and **b**
    /// in the xy plane. Coordinates may lie outside the primary cell.
    #[must_use]
    pub fn fractional_to_cartesian(&self, [u, v, w]: [f64; 3]) -> PositionAngstrom {
        [
            u * self.lengths_angstrom[0] + v * self.b[0] + w * self.c[0],
            v * self.b[1] + w * self.c[1],
            w * self.c[2],
        ]
    }

    /// Returns the shortest distance in angstroms over all periodic images of
    /// a Cartesian displacement, with **a** along x and **b** in the xy plane.
    ///
    /// Returns `None` if the displacement or basis cannot be evaluated in
    /// double precision, or if a highly skewed cell exceeds the bounded search.
    #[must_use]
    pub fn minimum_image_distance(&self, delta: PositionAngstrom) -> Option<Angstrom> {
        let [x, y, z] = delta;
        if !delta.iter().all(|value| value.is_finite()) {
            return None;
        }
        if is_orthogonal(self.angles_degrees) {
            let [length_x, length_y, length_z] = self.lengths_angstrom;
            return Some(
                axis_distance(x, length_x)
                    .hypot(axis_distance(y, length_y))
                    .hypot(axis_distance(z, length_z)),
            );
        }
        let [a, _, _] = self.lengths_angstrom;
        let [bx, by] = self.b;
        let [cx, cy, cz] = self.c;
        if !(bx.is_finite()
            && by.is_finite()
            && by > 0.0
            && cx.is_finite()
            && cy.is_finite()
            && cz.is_finite()
            && cz > 0.0)
        {
            return None;
        }

        // Enumerate c and b shifts in order of increasing Cartesian residual.
        // Their residuals bound the distance even after the best a shift.
        let mut remaining = MAX_CANDIDATES;
        let mut best = f64::INFINITY;
        for (c_shift, dz) in axis_images(z, cz)? {
            if dz.abs() >= best {
                break;
            }
            remaining = remaining.checked_sub(1)?;
            let y = (-c_shift).mul_add(cy, y);
            let x = (-c_shift).mul_add(cx, x);
            for (b_shift, dy) in axis_images(y, by)? {
                let yz = dy.hypot(dz);
                if yz >= best {
                    break;
                }
                remaining = remaining.checked_sub(1)?;
                let dx = axis_distance((-b_shift).mul_add(bx, x), a);
                let distance = dx.hypot(yz);
                if !distance.is_finite() {
                    return None;
                }
                best = best.min(distance);
            }
        }
        best.is_finite().then_some(best)
    }
}

#[expect(
    clippy::float_cmp,
    reason = "only exact right angles have zero lattice shear"
)]
fn is_orthogonal(angles: [f64; 3]) -> bool {
    angles == [90.0; 3]
}

fn sin_degrees(angle: f64) -> f64 {
    angle.min(180.0 - angle).to_radians().sin()
}

fn cos_degrees(angle: f64) -> f64 {
    (90.0 - angle).to_radians().sin()
}

fn axis_distance(offset: f64, length: f64) -> f64 {
    let remainder = (offset % length).abs();
    remainder.min(length - remainder)
}

fn axis_images(offset: f64, spacing: f64) -> Option<impl Iterator<Item = (f64, f64)>> {
    let mut center = (offset / spacing).round();
    // Reserve room for the enumerated shifts so consecutive integers are exact.
    if !center.is_finite() || center.abs() >= 4_503_599_627_370_496.0 {
        return None;
    }
    let mut residual = (-center).mul_add(spacing, offset);
    if residual.abs() > spacing - residual.abs() {
        center += residual.signum();
        residual = (-center).mul_add(spacing, offset);
    }
    let direction = residual.signum();
    let shifts = iter::once(0.0).chain((1_u32..).flat_map(move |step| {
        let shift = f64::from(step) * direction;
        [shift, -shift]
    }));
    Some(shifts.map(move |shift| (center + shift, (-shift).mul_add(spacing, residual))))
}

/// Failure while creating a [`UnitCell`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnitCellError {
    /// A length must be finite and greater than zero.
    InvalidLength {
        /// a/b/c axis index.
        axis: usize,
        /// Invalid source value.
        value: Angstrom,
    },
    /// An angle must be finite and strictly between zero and 180 degrees.
    InvalidAngle {
        /// alpha/beta/gamma axis index.
        axis: usize,
        /// Invalid source value.
        value: f64,
    },
    /// Individually valid angles cannot form a non-degenerate unit cell together.
    IncompatibleAngles {
        /// alpha, beta, gamma in degrees.
        angles_degrees: [f64; 3],
    },
}

impl fmt::Display for UnitCellError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength { axis, value } => {
                write!(
                    formatter,
                    "unit-cell length at axis {axis} is invalid: {value}"
                )
            }
            Self::InvalidAngle { axis, value } => {
                write!(
                    formatter,
                    "unit-cell angle at axis {axis} is invalid: {value}"
                )
            }
            Self::IncompatibleAngles { angles_degrees } => {
                write!(
                    formatter,
                    "unit-cell angles cannot form a non-degenerate cell: {angles_degrees:?}"
                )
            }
        }
    }
}

impl Error for UnitCellError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_volume_at_both_angular_boundaries() {
        for angles_degrees in [[120.0; 3], [10.0, 20.0, 30.0], [50.0, 160.0, 160.0]] {
            assert_eq!(
                UnitCell::new([10.0; 3], angles_degrees),
                Err(UnitCellError::IncompatibleAngles { angles_degrees })
            );
        }
        assert!(UnitCell::new([10.0; 3], [119.999_999; 3]).is_ok());
    }

    #[test]
    fn wraps_unwrapped_orthogonal_distances_and_includes_half_box() {
        let cell = UnitCell::new([10.0, 20.0, 30.0], [90.0; 3]).unwrap();
        assert_eq!(cell.minimum_image_distance([25.0, -40.0, 90.0]), Some(5.0));
        assert_eq!(cell.minimum_image_distance([f64::INFINITY, 0.0, 0.0]), None);
    }

    #[test]
    fn triclinic_search_matches_explicit_images() {
        let angles: [f64; 3] = [50.0, 65.0, 70.0];
        let [alpha, beta, gamma] = angles.map(f64::to_radians);
        let bx = 9.0 * gamma.cos();
        let by = 9.0 * gamma.sin();
        let cx = 11.0 * beta.cos();
        let cy = 11.0 * (alpha.cos() - beta.cos() * gamma.cos()) / gamma.sin();
        let cz = (121.0 - cx * cx - cy * cy).sqrt();
        let cell = UnitCell::new([6.0, 9.0, 11.0], angles).unwrap();
        for x in -10..=10 {
            for y in -10..=10 {
                for z in [-9.5, -1.25, 0.0, 1.25, 9.5] {
                    let (x, y) = (f64::from(x), f64::from(y));
                    let mut expected = f64::INFINITY;
                    for shift_a in -5..=5 {
                        for shift_b in -5..=5 {
                            for shift_c in -5..=5 {
                                let shift_a = f64::from(shift_a);
                                let shift_b = f64::from(shift_b);
                                let shift_c = f64::from(shift_c);
                                let dx = x - 6.0 * shift_a - bx * shift_b - cx * shift_c;
                                let dy = y - by * shift_b - cy * shift_c;
                                let dz = z - cz * shift_c;
                                expected = expected.min(dx.hypot(dy).hypot(dz));
                            }
                        }
                    }
                    let actual = cell.minimum_image_distance([x, y, z]).unwrap();
                    assert!((actual - expected).abs() < 1e-11, "{x}, {y}, {z}");
                }
            }
        }
    }

    #[test]
    fn near_singular_search_returns_an_explicit_failure_when_over_budget() {
        let cell = UnitCell::new([10.0; 3], [90.0, 90.0, 0.000_01]).unwrap();
        assert_eq!(cell.minimum_image_distance([5.0, 0.0, 0.0]), None);
    }
}
