use std::{error::Error, fmt};

use crate::{AtomIndex, Topology, TopologyId, TopologyRevision};

/// Scalar distance expressed in angstroms.
pub type Angstrom = f64;

/// Cartesian coordinate expressed in angstroms.
pub type PositionAngstrom = [Angstrom; 3];

/// Compact atom-presence mask for a coordinate frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomMask {
    len: usize,
    words: Vec<u64>,
}

impl AtomMask {
    /// Creates a mask in which every atom is absent.
    #[must_use]
    pub fn none(atom_count: usize) -> Self {
        Self {
            len: atom_count,
            words: vec![0; word_count(atom_count)],
        }
    }

    /// Creates a mask in which every atom is present.
    #[must_use]
    pub fn all(atom_count: usize) -> Self {
        let mut mask = Self {
            len: atom_count,
            words: vec![u64::MAX; word_count(atom_count)],
        };
        mask.clear_unused_tail_bits();
        mask
    }

    /// Returns the atom capacity represented by this mask.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns true when this mask has no atom positions.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns whether the atom at `index` is present; out-of-range indices are absent.
    #[must_use]
    pub fn contains(&self, index: AtomIndex) -> bool {
        let raw_index = index.get();
        if raw_index >= self.len {
            return false;
        }
        let word = raw_index / u64::BITS as usize;
        let bit = raw_index % u64::BITS as usize;
        self.words[word] & (1_u64 << bit) != 0
    }

    /// Marks an atom as present or absent.
    ///
    /// # Errors
    ///
    /// Returns [`AtomMaskError::OutOfBounds`] when `index` exceeds the mask capacity.
    pub fn set(&mut self, index: AtomIndex, present: bool) -> Result<(), AtomMaskError> {
        let raw_index = index.get();
        if raw_index >= self.len {
            return Err(AtomMaskError::OutOfBounds {
                index: raw_index,
                atom_count: self.len,
            });
        }

        let word = raw_index / u64::BITS as usize;
        let bit = raw_index % u64::BITS as usize;
        let bit_mask = 1_u64 << bit;
        if present {
            self.words[word] |= bit_mask;
        } else {
            self.words[word] &= !bit_mask;
        }
        Ok(())
    }

    /// Returns the number of present atoms.
    #[must_use]
    pub fn count_present(&self) -> usize {
        self.words
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }

    fn clear_unused_tail_bits(&mut self) {
        let remaining = self.len % u64::BITS as usize;
        if remaining == 0 || self.words.is_empty() {
            return;
        }
        let mask = (1_u64 << remaining) - 1;
        if let Some(last_word) = self.words.last_mut() {
            *last_word &= mask;
        }
    }
}

const fn word_count(atom_count: usize) -> usize {
    atom_count.div_ceil(u64::BITS as usize)
}

/// Failure while changing an [`AtomMask`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomMaskError {
    /// The compact atom index does not exist in this mask.
    OutOfBounds {
        /// Attempted index.
        index: usize,
        /// Size of the mask.
        atom_count: usize,
    },
}

impl fmt::Display for AtomMaskError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds { index, atom_count } => {
                write!(
                    formatter,
                    "atom index {index} is outside a mask of {atom_count} atoms"
                )
            }
        }
    }
}

impl Error for AtomMaskError {}

/// Axis reported for an invalid coordinate value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateAxis {
    /// X coordinate.
    X,
    /// Y coordinate.
    Y,
    /// Z coordinate.
    Z,
}

impl fmt::Display for CoordinateAxis {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let axis = match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        };
        formatter.write_str(axis)
    }
}

/// Optional per-frame observables aligned to compact atom indices.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameProperties {
    occupancy: Option<Vec<Option<f32>>>,
    b_factor: Option<Vec<Option<f32>>>,
}

impl FrameProperties {
    /// Creates empty per-frame properties.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Replaces the occupancy column. Each entry corresponds to one compact atom index.
    #[must_use]
    pub fn with_occupancy(mut self, occupancy: Vec<Option<f32>>) -> Self {
        self.occupancy = Some(occupancy);
        self
    }

    /// Replaces the B-factor column. Each entry corresponds to one compact atom index.
    #[must_use]
    pub fn with_b_factor(mut self, b_factor: Vec<Option<f32>>) -> Self {
        self.b_factor = Some(b_factor);
        self
    }

    /// Returns a present occupancy value for one atom.
    #[must_use]
    pub fn occupancy(&self, index: AtomIndex) -> Option<f32> {
        self.occupancy
            .as_ref()
            .and_then(|values| values.get(index.get()))
            .copied()
            .flatten()
    }

    /// Returns a present B-factor value for one atom.
    #[must_use]
    pub fn b_factor(&self, index: AtomIndex) -> Option<f32> {
        self.b_factor
            .as_ref()
            .and_then(|values| values.get(index.get()))
            .copied()
            .flatten()
    }

    fn validate(&self, atom_count: usize) -> Result<(), FramePropertiesError> {
        validate_column("occupancy", self.occupancy.as_deref(), atom_count)?;
        validate_column("b_factor", self.b_factor.as_deref(), atom_count)
    }
}

fn validate_column(
    property: &'static str,
    values: Option<&[Option<f32>]>,
    atom_count: usize,
) -> Result<(), FramePropertiesError> {
    let Some(values) = values else {
        return Ok(());
    };
    if values.len() != atom_count {
        return Err(FramePropertiesError::LengthMismatch {
            property,
            expected: atom_count,
            actual: values.len(),
        });
    }
    for (index, value) in values.iter().enumerate() {
        if let Some(value) = value
            && !value.is_finite()
        {
            return Err(FramePropertiesError::NonFiniteValue { property, index });
        }
    }
    Ok(())
}

/// Failure while validating per-frame observables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FramePropertiesError {
    /// A property column is not aligned to topology atoms.
    LengthMismatch {
        /// Property name.
        property: &'static str,
        /// Expected topology atom count.
        expected: usize,
        /// Actual property count.
        actual: usize,
    },
    /// A present property cannot be NaN or infinite.
    NonFiniteValue {
        /// Property name.
        property: &'static str,
        /// Compact atom index.
        index: usize,
    },
}

impl fmt::Display for FramePropertiesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LengthMismatch {
                property,
                expected,
                actual,
            } => write!(
                formatter,
                "{property} has {actual} values; expected {expected}"
            ),
            Self::NonFiniteValue { property, index } => {
                write!(formatter, "{property} at atom index {index} is not finite")
            }
        }
    }
}

impl Error for FramePropertiesError {}

/// Crystallographic unit cell expressed in angstroms and degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitCell {
    lengths_angstrom: [Angstrom; 3],
    angles_degrees: [f64; 3],
}

impl UnitCell {
    /// Builds a unit cell with strictly positive finite lengths and angles between zero and 180 degrees.
    ///
    /// # Errors
    ///
    /// Returns [`UnitCellError`] when a source length or angle is invalid.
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
        if !cell_angles_have_positive_volume(angles_degrees) {
            return Err(UnitCellError::IncompatibleAngles { angles_degrees });
        }
        Ok(Self {
            lengths_angstrom,
            angles_degrees,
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
}

fn cell_angles_have_positive_volume(angles_degrees: [f64; 3]) -> bool {
    let [alpha, beta, gamma] = angles_degrees.map(f64::to_radians);
    let (cos_alpha, cos_beta, cos_gamma) = (alpha.cos(), beta.cos(), gamma.cos());
    let volume_factor = 1.0 + 2.0 * cos_alpha * cos_beta * cos_gamma
        - cos_alpha.powi(2)
        - cos_beta.powi(2)
        - cos_gamma.powi(2);
    volume_factor > 0.0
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

/// Axis-aligned bounds in angstroms computed only from present positions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundsAngstrom {
    min: PositionAngstrom,
    max: PositionAngstrom,
}

impl BoundsAngstrom {
    /// Returns the minimum x/y/z coordinate.
    #[must_use]
    pub const fn min(&self) -> PositionAngstrom {
        self.min
    }

    /// Returns the maximum x/y/z coordinate.
    #[must_use]
    pub const fn max(&self) -> PositionAngstrom {
        self.max
    }
}

/// Coordinates and observables for one topology-aligned state.
#[derive(Debug, Clone, PartialEq)]
pub struct CoordinateFrame {
    topology_id: TopologyId,
    topology_revision: TopologyRevision,
    positions_angstrom: Vec<PositionAngstrom>,
    present: AtomMask,
    properties: FrameProperties,
    cell: Option<UnitCell>,
    time_ps: Option<f64>,
}

impl CoordinateFrame {
    /// Creates a frame that is compatible with `topology`.
    ///
    /// All stored coordinates must be finite. Presence determines whether a
    /// coordinate participates in bounds, measurement, selection, or rendering.
    ///
    /// # Errors
    ///
    /// Returns [`CoordinateFrameError`] when coordinate, mask, or property columns are not
    /// topology-aligned or contain non-finite values.
    pub fn new(
        topology: &Topology,
        positions_angstrom: Vec<PositionAngstrom>,
        present: AtomMask,
        properties: FrameProperties,
    ) -> Result<Self, CoordinateFrameError> {
        let atom_count = topology.atom_count();
        if positions_angstrom.len() != atom_count {
            return Err(CoordinateFrameError::PositionCountMismatch {
                expected: atom_count,
                actual: positions_angstrom.len(),
            });
        }
        if present.len() != atom_count {
            return Err(CoordinateFrameError::PresenceMaskLengthMismatch {
                expected: atom_count,
                actual: present.len(),
            });
        }
        validate_positions(&positions_angstrom)?;
        properties
            .validate(atom_count)
            .map_err(CoordinateFrameError::InvalidProperties)?;

        Ok(Self {
            topology_id: topology.identity(),
            topology_revision: topology.revision(),
            positions_angstrom,
            present,
            properties,
            cell: None,
            time_ps: None,
        })
    }

    /// Creates a frame from optional coordinates, using absent mask bits for `None` entries.
    ///
    /// # Errors
    ///
    /// Returns [`CoordinateFrameError`] when the position count differs from `topology`, a
    /// present coordinate is non-finite, or properties are invalid.
    pub fn from_optional_positions(
        topology: &Topology,
        positions: Vec<Option<PositionAngstrom>>,
        properties: FrameProperties,
    ) -> Result<Self, CoordinateFrameError> {
        let atom_count = topology.atom_count();
        if positions.len() != atom_count {
            return Err(CoordinateFrameError::PositionCountMismatch {
                expected: atom_count,
                actual: positions.len(),
            });
        }

        let mut present = AtomMask::none(atom_count);
        let mut normalized_positions = Vec::with_capacity(atom_count);
        for (raw_index, position) in positions.into_iter().enumerate() {
            match position {
                Some(position) => {
                    let word_index = raw_index / u64::BITS as usize;
                    let bit_index = raw_index % u64::BITS as usize;
                    if let Some(word) = present.words.get_mut(word_index) {
                        *word |= 1_u64 << bit_index;
                    }
                    normalized_positions.push(position);
                }
                None => normalized_positions.push([0.0; 3]),
            }
        }
        Self::new(topology, normalized_positions, present, properties)
    }

    /// Adds a validated unit cell to this frame.
    #[must_use]
    pub fn with_unit_cell(mut self, cell: UnitCell) -> Self {
        self.cell = Some(cell);
        self
    }

    /// Adds a finite simulation time in picoseconds to this frame.
    ///
    /// # Errors
    ///
    /// Returns [`CoordinateFrameError::NonFiniteTime`] when `time_ps` is NaN or infinite.
    pub fn with_time_ps(mut self, time_ps: f64) -> Result<Self, CoordinateFrameError> {
        if !time_ps.is_finite() {
            return Err(CoordinateFrameError::NonFiniteTime { time_ps });
        }
        self.time_ps = Some(time_ps);
        Ok(self)
    }

    /// Returns the topology revision this frame requires.
    #[must_use]
    pub const fn topology_revision(&self) -> TopologyRevision {
        self.topology_revision
    }

    /// Returns the immutable topology identity this frame requires.
    #[must_use]
    pub const fn topology_id(&self) -> TopologyId {
        self.topology_id
    }

    /// Returns whether this frame belongs to the supplied immutable topology.
    #[must_use]
    pub fn is_compatible_with(&self, topology: &Topology) -> bool {
        self.topology_id == topology.identity()
            && self.topology_revision == topology.revision()
            && self.positions_angstrom.len() == topology.atom_count()
    }

    /// Returns the mask that distinguishes present from missing source coordinates.
    #[must_use]
    pub const fn present(&self) -> &AtomMask {
        &self.present
    }

    /// Returns a coordinate only when its atom is present in this frame.
    #[must_use]
    pub fn position(&self, index: AtomIndex) -> Option<PositionAngstrom> {
        self.present
            .contains(index)
            .then(|| self.positions_angstrom[index.get()])
    }

    /// Iterates over compact atom indices and present coordinates only.
    pub fn present_positions(&self) -> impl Iterator<Item = (AtomIndex, PositionAngstrom)> + '_ {
        self.positions_angstrom
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, position)| {
                let index = AtomIndex::from_usize(index);
                self.present.contains(index).then_some((index, position))
            })
    }

    /// Computes bounds over present coordinates; an entirely missing frame has no bounds.
    #[must_use]
    pub fn bounds(&self) -> Option<BoundsAngstrom> {
        let (_, first_position) = self.present_positions().next()?;
        let mut bounds = BoundsAngstrom {
            min: first_position,
            max: first_position,
        };
        for (_, position) in self.present_positions().skip(1) {
            for (axis, coordinate) in position.iter().copied().enumerate() {
                bounds.min[axis] = bounds.min[axis].min(coordinate);
                bounds.max[axis] = bounds.max[axis].max(coordinate);
            }
        }
        Some(bounds)
    }

    /// Returns frame occupancy for a present or absent atom when supplied by the source.
    #[must_use]
    pub fn occupancy(&self, index: AtomIndex) -> Option<f32> {
        self.properties.occupancy(index)
    }

    /// Returns frame B-factor for a present or absent atom when supplied by the source.
    #[must_use]
    pub fn b_factor(&self, index: AtomIndex) -> Option<f32> {
        self.properties.b_factor(index)
    }

    /// Returns the optional unit cell.
    #[must_use]
    pub const fn unit_cell(&self) -> Option<UnitCell> {
        self.cell
    }

    /// Returns the optional simulation time in picoseconds.
    #[must_use]
    pub const fn time_ps(&self) -> Option<f64> {
        self.time_ps
    }
}

fn validate_positions(positions: &[PositionAngstrom]) -> Result<(), CoordinateFrameError> {
    for (index, position) in positions.iter().enumerate() {
        for (raw_axis, coordinate) in position.iter().enumerate() {
            if !coordinate.is_finite() {
                let axis = match raw_axis {
                    0 => CoordinateAxis::X,
                    1 => CoordinateAxis::Y,
                    2 => CoordinateAxis::Z,
                    _ => unreachable!("a position always has three axes"),
                };
                return Err(CoordinateFrameError::NonFiniteCoordinate { index, axis });
            }
        }
    }
    Ok(())
}

/// Failure while constructing a [`CoordinateFrame`].
#[derive(Debug, Clone, PartialEq)]
pub enum CoordinateFrameError {
    /// Coordinate count differs from the topology's compact atom count.
    PositionCountMismatch {
        /// Expected atom count.
        expected: usize,
        /// Actual coordinate count.
        actual: usize,
    },
    /// Presence mask length differs from the topology's compact atom count.
    PresenceMaskLengthMismatch {
        /// Expected atom count.
        expected: usize,
        /// Actual mask capacity.
        actual: usize,
    },
    /// A stored coordinate cannot be NaN or infinite, including absent sentinel storage.
    NonFiniteCoordinate {
        /// Compact atom index.
        index: usize,
        /// Coordinate axis.
        axis: CoordinateAxis,
    },
    /// Per-frame values are not aligned or finite.
    InvalidProperties(FramePropertiesError),
    /// Frame time cannot be NaN or infinite.
    NonFiniteTime {
        /// Invalid source value.
        time_ps: f64,
    },
}

impl fmt::Display for CoordinateFrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PositionCountMismatch { expected, actual } => {
                write!(
                    formatter,
                    "frame has {actual} coordinates; expected {expected}"
                )
            }
            Self::PresenceMaskLengthMismatch { expected, actual } => {
                write!(
                    formatter,
                    "frame mask has {actual} atoms; expected {expected}"
                )
            }
            Self::NonFiniteCoordinate { index, axis } => {
                write!(
                    formatter,
                    "coordinate {axis} at atom index {index} is not finite"
                )
            }
            Self::InvalidProperties(error) => error.fmt(formatter),
            Self::NonFiniteTime { time_ps } => {
                write!(formatter, "frame time is not finite: {time_ps}")
            }
        }
    }
}

impl Error for CoordinateFrameError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidProperties(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{AtomSpec, ChainSpec, Element, FrameProperties, ResidueSpec, TopologyBuilder};

    use super::*;

    fn topology_with_two_atoms() -> Topology {
        let mut builder = TopologyBuilder::new();
        let chain = builder
            .add_chain(ChainSpec::default())
            .expect("chain should be created");
        let residue = builder
            .add_residue(ResidueSpec {
                chain,
                name: "GLY".to_owned(),
                auth_sequence: None,
                label_sequence: None,
                insertion_code: None,
            })
            .expect("residue should be created");
        builder
            .add_atom(AtomSpec::new("N", Element::UNKNOWN, residue))
            .expect("first atom should be created");
        builder
            .add_atom(AtomSpec::new("CA", Element::UNKNOWN, residue))
            .expect("second atom should be created");
        builder.build().expect("topology should be built")
    }

    #[test]
    fn missing_coordinates_do_not_participate_in_positions_or_bounds() {
        let topology = topology_with_two_atoms();
        let frame = CoordinateFrame::from_optional_positions(
            &topology,
            vec![Some([-1.0, 2.0, 4.0]), None],
            FrameProperties::empty(),
        )
        .expect("frame should be valid");

        assert_eq!(
            frame.position(AtomIndex::from_usize(0)),
            Some([-1.0, 2.0, 4.0])
        );
        assert_eq!(frame.position(AtomIndex::from_usize(1)), None);
        assert_eq!(frame.present_positions().count(), 1);
        assert_eq!(
            frame.bounds(),
            Some(BoundsAngstrom {
                min: [-1.0, 2.0, 4.0],
                max: [-1.0, 2.0, 4.0],
            })
        );
    }

    #[test]
    fn frame_rejects_misaligned_or_non_finite_data() {
        let topology = topology_with_two_atoms();
        assert_eq!(
            CoordinateFrame::new(
                &topology,
                vec![[0.0, 0.0, 0.0]],
                AtomMask::all(1),
                FrameProperties::empty(),
            ),
            Err(CoordinateFrameError::PositionCountMismatch {
                expected: 2,
                actual: 1,
            })
        );
        assert_eq!(
            CoordinateFrame::new(
                &topology,
                vec![[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]],
                AtomMask::all(2),
                FrameProperties::empty(),
            ),
            Err(CoordinateFrameError::NonFiniteCoordinate {
                index: 1,
                axis: CoordinateAxis::X,
            })
        );
    }

    #[test]
    fn frame_properties_remain_aligned_to_topology_indices() {
        let topology = topology_with_two_atoms();
        let properties = FrameProperties::empty().with_occupancy(vec![Some(1.0)]);
        assert_eq!(
            CoordinateFrame::new(
                &topology,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                AtomMask::all(2),
                properties,
            ),
            Err(CoordinateFrameError::InvalidProperties(
                FramePropertiesError::LengthMismatch {
                    property: "occupancy",
                    expected: 2,
                    actual: 1,
                }
            ))
        );
    }

    #[test]
    fn unit_cell_and_frame_time_validate_values() {
        assert_eq!(
            UnitCell::new([10.0, 10.0, 0.0], [90.0, 90.0, 90.0]),
            Err(UnitCellError::InvalidLength {
                axis: 2,
                value: 0.0,
            })
        );
        assert_eq!(
            UnitCell::new([10.0, 10.0, 10.0], [10.0, 10.0, 170.0]),
            Err(UnitCellError::IncompatibleAngles {
                angles_degrees: [10.0, 10.0, 170.0],
            })
        );
        let topology = topology_with_two_atoms();
        let frame = CoordinateFrame::new(
            &topology,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            AtomMask::all(2),
            FrameProperties::empty(),
        )
        .expect("frame should be valid");
        assert_eq!(
            frame.with_time_ps(f64::INFINITY),
            Err(CoordinateFrameError::NonFiniteTime {
                time_ps: f64::INFINITY,
            })
        );
    }

    #[test]
    fn atom_mask_keeps_unused_tail_bits_clear() {
        let mask = AtomMask::all(65);
        assert_eq!(mask.count_present(), 65);
        assert!(!mask.contains(AtomIndex::from_usize(65)));
    }

    #[test]
    fn frames_reject_a_different_topology_with_the_same_atom_count() {
        let source_topology = topology_with_two_atoms();
        let frame = CoordinateFrame::new(
            &source_topology,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            AtomMask::all(2),
            FrameProperties::empty(),
        )
        .expect("frame should be valid");
        let other_topology = topology_with_two_atoms();

        assert_eq!(source_topology.revision(), other_topology.revision());
        assert_ne!(source_topology.identity(), other_topology.identity());
        assert!(!frame.is_compatible_with(&other_topology));
    }
}
