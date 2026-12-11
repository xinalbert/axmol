//! Solvent-accessible surface area estimated by sampling expanded atomic spheres.

use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    f64::consts::PI,
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

use axmol_core::{AtomKey, ChainKey, CoordinateFrame, PositionAngstrom, ResidueKey, Topology};

use crate::elements::vdw_radius;

const MAX_SAMPLES: u32 = 1_000_000;

/// Probe radius and the number of sample directions per atom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SasaOptions {
    /// Radius of the solvent probe in Å. Zero gives the exposed van der Waals area.
    pub probe_radius_angstrom: f64,
    /// Number of directions on each sphere. Valid values are 1 through 1,000,000.
    pub samples: u32,
}

impl Default for SasaOptions {
    fn default() -> Self {
        Self {
            probe_radius_angstrom: 1.4,
            samples: 960,
        }
    }
}

/// An atom center and its unexpanded van der Waals radius in Å.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtomSphere {
    /// Cartesian center.
    pub center_angstrom: PositionAngstrom,
    /// Positive van der Waals radius.
    pub radius_angstrom: f64,
}

#[derive(Clone, Copy)]
struct Sphere {
    center: PositionAngstrom,
    radius: f64,
}

/// Solvent-accessible areas in square ångströms, keyed by stable topology identity.
#[derive(Debug)]
pub struct Areas {
    atom: BTreeMap<AtomKey, f64>,
    residue: BTreeMap<ResidueKey, f64>,
    chain: BTreeMap<ChainKey, f64>,
    total: f64,
}

impl Areas {
    /// Returns areas for participating atoms in topology order.
    pub fn atoms(&self) -> impl ExactSizeIterator<Item = (AtomKey, f64)> + '_ {
        self.atom.iter().map(|(&key, &area)| (key, area))
    }

    /// Returns sums over participating atoms for each residue in topology order.
    pub fn residues(&self) -> impl ExactSizeIterator<Item = (ResidueKey, f64)> + '_ {
        self.residue.iter().map(|(&key, &area)| (key, area))
    }

    /// Returns sums over participating atoms for each chain in topology order.
    pub fn chains(&self) -> impl ExactSizeIterator<Item = (ChainKey, f64)> + '_ {
        self.chain.iter().map(|(&key, &area)| (key, area))
    }

    /// Returns the sum of all participating atomic areas.
    #[must_use]
    pub const fn total(&self) -> f64 {
        self.total
    }
}

/// An invalid SASA input or a cancelled calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SasaError {
    /// The coordinate frame belongs to a different topology or revision.
    FrameTopologyMismatch,
    /// A participating atom has no owning residue in the supplied topology.
    MissingResidue(AtomKey),
    /// A mask must have one flag per atom slot.
    MaskLengthMismatch,
    /// Probe radius must be finite and nonnegative.
    InvalidProbeRadius,
    /// The number of samples is outside the supported range.
    InvalidSampleCount,
    /// A sphere has invalid coordinates or radius, or the result is unrepresentable.
    InvalidSphere(usize),
    /// Participating atoms in a residue contain more than one alternate label.
    AmbiguousConformer(ResidueKey),
    /// The caller requested cancellation.
    Cancelled,
}

impl fmt::Display for SasaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTopologyMismatch => {
                formatter.write_str("SASA frame does not match topology")
            }
            Self::MissingResidue(atom) => {
                write!(formatter, "SASA could not resolve the residue for {atom}")
            }
            Self::MaskLengthMismatch => {
                formatter.write_str("SASA mask must have one flag per atom slot")
            }
            Self::InvalidProbeRadius => {
                formatter.write_str("SASA probe radius in Å must be finite and nonnegative")
            }
            Self::InvalidSampleCount => write!(
                formatter,
                "SASA samples must be between 1 and {MAX_SAMPLES}"
            ),
            Self::InvalidSphere(slot) => write!(
                formatter,
                "SASA sphere at atom slot {slot} has an invalid center or radius"
            ),
            Self::AmbiguousConformer(key) => write!(
                formatter,
                "SASA requires a single conformer for {key}; pass an inclusion mask"
            ),
            Self::Cancelled => formatter.write_str("task cancelled"),
        }
    }
}

impl Error for SasaError {}

/// Computes atomic SASA and residue and chain sums with the `AXMol` element radii.
///
/// The optional inclusion mask determines both reporting and occlusion.
/// Atoms with absent coordinates or unknown elements are omitted. Shared
/// atoms can be included with one explicit alternate label per residue.
/// Coordinates are Cartesian and the calculation uses no periodic images.
///
/// # Errors
///
/// Reports an incompatible frame or mask, ambiguous conformers, invalid
/// options or coordinates, or cancellation.
pub fn calculate(
    topology: &Topology,
    frame: &CoordinateFrame,
    included: Option<&[bool]>,
    options: SasaOptions,
    cancelled: &AtomicBool,
) -> Result<Areas, SasaError> {
    check_cancelled(cancelled)?;
    if !frame.is_compatible_with(topology) {
        return Err(SasaError::FrameTopologyMismatch);
    }
    check_mask(included, topology.atom_count())?;
    let mut conformers = HashMap::new();
    let mut spheres = vec![None; topology.atom_count()];
    for (slot, center) in frame.present_positions() {
        if slot.get().is_multiple_of(1024) {
            check_cancelled(cancelled)?;
        }
        if included.is_some_and(|mask| !mask[slot.get()]) {
            continue;
        }
        let atom = &topology.atoms()[slot.get()];
        let Some(radius) = atom.element().atomic_number().and_then(vdw_radius) else {
            continue;
        };
        if let Some(alt) = atom.alternate_location()
            && conformers
                .insert(atom.residue(), alt)
                .is_some_and(|previous| previous != alt)
        {
            return Err(SasaError::AmbiguousConformer(atom.residue()));
        }
        spheres[slot.get()] = Some(AtomSphere {
            center_angstrom: center,
            radius_angstrom: f64::from(radius),
        });
    }
    let values = calculate_spheres(&spheres, None, options, cancelled)?;
    let mut areas = Areas {
        atom: BTreeMap::new(),
        residue: BTreeMap::new(),
        chain: BTreeMap::new(),
        total: 0.0,
    };
    for (atom, value) in topology.atoms().iter().zip(values) {
        if let Some(area) = value {
            let residue = topology
                .residue(atom.residue())
                .ok_or(SasaError::MissingResidue(atom.key()))?;
            areas.atom.insert(atom.key(), area);
            *areas.residue.entry(residue.key()).or_default() += area;
            *areas.chain.entry(residue.chain()).or_default() += area;
            areas.total += area;
        }
    }
    Ok(areas)
}

/// Computes atomic SASA in input slot order for caller-supplied spheres.
///
/// All provided spheres occlude their neighbors. An optional reporting mask
/// limits which slots receive areas. Absent and unreported slots return
/// `None`, while fully buried spheres return `Some(0.0)`.
///
/// # Errors
///
/// Reports invalid options, a mismatched mask, non-finite or unrepresentable
/// sphere data, or cancellation.
pub fn calculate_spheres(
    atoms: &[Option<AtomSphere>],
    reported: Option<&[bool]>,
    options: SasaOptions,
    cancelled: &AtomicBool,
) -> Result<Vec<Option<f64>>, SasaError> {
    check_cancelled(cancelled)?;
    check_mask(reported, atoms.len())?;
    if !options.probe_radius_angstrom.is_finite() || options.probe_radius_angstrom < 0.0 {
        return Err(SasaError::InvalidProbeRadius);
    }
    if !(1..=MAX_SAMPLES).contains(&options.samples) {
        return Err(SasaError::InvalidSampleCount);
    }
    // Leave headroom for squared separations, spherical caps, and aggregate areas.
    let limit = f64::MAX.sqrt() / f64::from(u32::MAX);
    let mut spheres = Vec::with_capacity(atoms.len());
    for (slot, atom) in atoms.iter().enumerate() {
        if slot.is_multiple_of(1024) {
            check_cancelled(cancelled)?;
        }
        let sphere = if let Some(atom) = atom {
            let radius = atom.radius_angstrom + options.probe_radius_angstrom;
            if !atom.radius_angstrom.is_finite()
                || atom.radius_angstrom <= 0.0
                || radius > limit
                || !atom
                    .center_angstrom
                    .into_iter()
                    .all(|coordinate| coordinate.abs() <= limit)
            {
                return Err(SasaError::InvalidSphere(slot));
            }
            Some(Sphere {
                center: atom.center_angstrom,
                radius,
            })
        } else {
            None
        };
        spheres.push(sphere);
    }
    let width = 2.0
        * spheres
            .iter()
            .flatten()
            .map(|sphere| sphere.radius)
            .fold(1.0_f64, f64::max);
    let mut cells: HashMap<Cell, Vec<(usize, &Sphere)>> = HashMap::new();
    for (slot, sphere) in spheres.iter().enumerate() {
        if slot.is_multiple_of(1024) {
            check_cancelled(cancelled)?;
        }
        if let Some(sphere) = sphere {
            cells
                .entry(cell(sphere.center, width))
                .or_default()
                .push((slot, sphere));
        }
    }

    let directions = directions(options.samples);
    let mut areas = vec![None; spheres.len()];
    let mut neighbors = Vec::new();
    'atoms: for (slot, sphere) in spheres.iter().enumerate() {
        if slot.is_multiple_of(32) {
            check_cancelled(cancelled)?;
        }
        let Some(sphere) = sphere.filter(|_| reported.is_none_or(|mask| mask[slot])) else {
            continue;
        };
        neighbors.clear();
        let [x, y, z] = cell(sphere.center, width);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let neighbor = [
                        x.saturating_add(dx),
                        y.saturating_add(dy),
                        z.saturating_add(dz),
                    ];
                    if let Some(slots) = cells.get(&neighbor) {
                        for &(other, candidate) in slots {
                            if other == slot {
                                continue;
                            }
                            let displacement: [f64; 3] =
                                std::array::from_fn(|i| candidate.center[i] - sphere.center[i]);
                            let distance_squared: f64 = displacement.iter().map(|d| d * d).sum();
                            let radius_gap = candidate.radius - sphere.radius;
                            if radius_gap > 0.0 && distance_squared <= radius_gap.powi(2)
                                || distance_squared == 0.0 && radius_gap == 0.0 && other < slot
                            {
                                areas[slot] = Some(0.0);
                                continue 'atoms;
                            }
                            if distance_squared > radius_gap.powi(2)
                                && distance_squared < (sphere.radius + candidate.radius).powi(2)
                            {
                                // A sphere covers directions inside a spherical cap.
                                let threshold = (distance_squared + sphere.radius.powi(2)
                                    - candidate.radius.powi(2))
                                    / (2.0 * sphere.radius);
                                neighbors.push((displacement, threshold));
                            }
                        }
                    }
                }
            }
        }
        let mut visible = 0;
        for (sample, direction) in directions.iter().enumerate() {
            if sample > 0 && sample.is_multiple_of(1024) {
                check_cancelled(cancelled)?;
            }
            if !neighbors.iter().any(|(delta, threshold)| {
                delta[0] * direction[0] + delta[1] * direction[1] + delta[2] * direction[2]
                    > *threshold
            }) {
                visible += 1;
            }
        }
        areas[slot] = Some(
            4.0 * PI * sphere.radius.powi(2) * f64::from(visible) / f64::from(options.samples),
        );
    }
    Ok(areas)
}

fn check_mask(mask: Option<&[bool]>, atom_count: usize) -> Result<(), SasaError> {
    if mask.is_some_and(|mask| mask.len() != atom_count) {
        Err(SasaError::MaskLengthMismatch)
    } else {
        Ok(())
    }
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), SasaError> {
    if cancelled.load(Ordering::Relaxed) {
        Err(SasaError::Cancelled)
    } else {
        Ok(())
    }
}

type Cell = [i64; 3];

#[expect(
    clippy::cast_possible_truncation,
    reason = "integer cells from finite model coordinates"
)]
fn cell(center: [f64; 3], width: f64) -> Cell {
    center.map(|value| (value / width).floor() as i64)
}

fn directions(samples: u32) -> Vec<[f64; 3]> {
    let angle = PI * (3.0 - 5.0_f64.sqrt());
    (0..samples)
        .map(|index| {
            let index = f64::from(index);
            let z = 1.0 - (2.0 * index + 1.0) / f64::from(samples);
            let radial = (1.0 - z * z).sqrt();
            let (sine, cosine) = (angle * index).sin_cos();
            [radial * cosine, radial * sine, z]
        })
        .collect()
}
