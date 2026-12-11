//! Cartesian measurements, rigid transformations, and least-squares fitting.

mod superposition;

use std::{error::Error, fmt};

use crate::PositionAngstrom;

pub use superposition::{
    FitError, PointPair, RigidTransform, Superposition, refine_superposition, superpose,
};

/// Returns the Euclidean distance in Å. A distance outside the numeric range
/// is infinite. Non-finite coordinates are subject to IEEE floating-point rules.
#[must_use]
pub fn cartesian_distance(first: PositionAngstrom, second: PositionAngstrom) -> f64 {
    length(subtract(first, second))
}

/// Returns the angle A–B–C in degrees, from 0 to 180.
///
/// # Errors
///
/// Reports non-finite coordinates, an unrepresentable displacement, or a zero-length arm.
pub fn angle_degrees([a, b, c]: [PositionAngstrom; 3]) -> Result<f64, MeasurementError> {
    let left = direction(subtract(a, b))?;
    let right = direction(subtract(c, b))?;
    Ok(length(cross(left, right))
        .atan2(dot(left, right))
        .to_degrees())
}

/// Returns the signed dihedral A–B–C–D in degrees, from −180 to 180.
///
/// The sign follows the right-hand rotation from the first plane normal to
/// the second about the directed B–C axis.
///
/// # Errors
///
/// Reports invalid displacements or a collinear plane.
pub fn dihedral_degrees([a, b, c, d]: [PositionAngstrom; 4]) -> Result<f64, MeasurementError> {
    let axis = direction(subtract(c, b))?;
    let left = cross(axis, direction(subtract(a, b))?);
    let right = cross(axis, direction(subtract(d, c))?);
    if length(left) <= 1e-12 || length(right) <= 1e-12 {
        return Err(MeasurementError::Collinear);
    }
    Ok(dot(axis, cross(left, right))
        .atan2(dot(left, right))
        .to_degrees())
}

/// Invalid coordinates for an angle or dihedral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasurementError {
    /// A required displacement is zero or non-finite.
    InvalidDisplacement,
    /// A dihedral plane is undefined because its atoms are collinear.
    Collinear,
}

impl fmt::Display for MeasurementError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidDisplacement => {
                "measurement needs distinct positions and finite displacement"
            }
            Self::Collinear => "dihedral plane is undefined for collinear atoms",
        })
    }
}

impl Error for MeasurementError {}

fn subtract(left: PositionAngstrom, right: PositionAngstrom) -> PositionAngstrom {
    std::array::from_fn(|axis| left[axis] - right[axis])
}

fn length([x, y, z]: PositionAngstrom) -> f64 {
    x.hypot(y).hypot(z)
}

fn direction(value: PositionAngstrom) -> Result<PositionAngstrom, MeasurementError> {
    let scale = value.into_iter().map(f64::abs).fold(0.0, f64::max);
    if scale == 0.0 || !value.into_iter().all(f64::is_finite) {
        return Err(MeasurementError::InvalidDisplacement);
    }
    let scaled = value.map(|coordinate| coordinate / scale);
    Ok(scaled.map(|coordinate| coordinate / length(scaled)))
}

fn dot(left: PositionAngstrom, right: PositionAngstrom) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

fn cross(left: PositionAngstrom, right: PositionAngstrom) -> PositionAngstrom {
    [
        left[1] * right[2] - left[2] * right[1],
        left[2] * right[0] - left[0] * right[2],
        left[0] * right[1] - left[1] * right[0],
    ]
}
