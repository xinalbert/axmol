use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axmol_core::{CoordinateFrame, PositionAngstrom, Topology, UnitCell};

use crate::gromacs::invalid;
use crate::{ImportFormat, ImportResult, ImportedStructure};

mod dcd;
mod indexed;
mod projection;
pub use indexed::{PreparedTrajectory, TrajectoryBinding};
mod mdcrd;
mod netcdf;
mod trr;
mod write;
mod xtc;

pub use mdcrd::MdcrdBox;
pub use write::export_trajectory;
pub use xtc::XTC_DECODED_BYTE_LIMIT;

pub(crate) const DECODED_BYTE_LIMIT: usize = 256 * 1024 * 1024;
pub(crate) type DecodeError = (Option<usize>, io::Error);

/// Coordinate trajectory formats supported by the file index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrajectoryFormat {
    /// Compressed XTC.
    Xtc,
    /// Full-precision TRR.
    Trr,
    /// DCD coordinates from standard 32-bit Fortran records.
    Dcd,
    /// AMBER convention 1.0 in a classic `NetCDF` container.
    AmberNetcdf,
    /// AMBER ASCII coordinates in eight-column fields.
    AmberAscii,
}

impl fmt::Display for TrajectoryFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Xtc => "XTC",
            Self::Trr => "TRR",
            Self::Dcd => "DCD",
            Self::AmberNetcdf => "AMBER NetCDF",
            Self::AmberAscii => "AMBER ASCII",
        })
    }
}

pub(super) struct FrameLayout {
    pub(super) step: i32,
    pub(super) scanned_bytes: u64,
    pub(super) payload_bytes: u64,
    pub(super) coordinates: bool,
    pub(super) omitted: [bool; 4],
}

/// Source of a coordinate trajectory bound by source atom order.
#[derive(Debug, Clone)]
pub struct TrajectorySource {
    pub(super) path: PathBuf,
    pub(super) steps: Arc<[i32]>,
    pub(super) index: Option<Arc<indexed::IndexedTrajectory>>,
    pub(super) format: TrajectoryFormat,
    pub(super) notes: Arc<[String]>,
    pub(super) reference_cell: Option<UnitCell>,
    pub(super) projection: Option<Arc<projection::AtomProjection>>,
}

impl TrajectorySource {
    /// File format used for this attachment.
    #[must_use]
    pub const fn format(&self) -> TrajectoryFormat {
        self.format
    }

    /// Diagnostics from the adapter, including skipped data and inferred cell angles.
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// File used for the explicit attachment. Indexed sources use an absolute path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Number of coordinate frames in the trajectory.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.index
            .as_ref()
            .map_or(self.steps.len(), |index| index.frame_count())
    }

    /// Simulation step numbers in trajectory frame order, if provided by the format.
    /// AMBER ASCII and `NetCDF` sources expose an empty slice.
    #[must_use]
    pub fn steps(&self) -> &[i32] {
        &self.steps
    }

    /// Whether frames are resolved from a seekable file on demand.
    #[must_use]
    pub fn is_indexed(&self) -> bool {
        self.index.is_some()
    }

    /// Return the SHA-256 of the indexed file addressed by the given path.
    ///
    /// # Errors
    ///
    /// Fails if the source is not indexed, the path has been replaced, or the
    /// file changed since indexing or while it was being read.
    #[cfg(feature = "session")]
    pub fn indexed_sha256(&self, path: &Path) -> io::Result<String> {
        self.indexed_sha256_cancellable(path, &|| false)
    }

    /// Return the SHA-256 of the indexed file with cancellation checks between reads.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::indexed_sha256`], or an interrupted error
    /// when the caller requests cancellation.
    #[cfg(feature = "session")]
    pub fn indexed_sha256_cancellable(
        &self,
        path: &Path,
        cancelled: &impl Fn() -> bool,
    ) -> io::Result<String> {
        self.index
            .as_ref()
            .ok_or_else(|| invalid(format!("{} source is not indexed", self.format)))?
            .sha256(path, cancelled)
    }

    /// Reads a zero-based frame from the shared indexed cache, when attached.
    /// The topology must match the identity and revision used at attachment.
    pub fn load_indexed_frame(
        &self,
        index: usize,
        topology: &Topology,
    ) -> Option<Result<Arc<CoordinateFrame>, TrajectoryImportError>> {
        let indexed = self.index.as_ref()?;
        Some(
            self.read_projected_frame(index, topology)
                .map_err(|source| TrajectoryImportError {
                    path: self.path.clone(),
                    frame: indexed.source_frame(index).or_else(|| index.checked_add(1)),
                    source,
                }),
        )
    }
}

/// Failure while attaching a trajectory, with its path and, when known, frame number.
#[derive(Debug)]
pub struct TrajectoryImportError {
    pub(super) path: PathBuf,
    pub(super) frame: Option<usize>,
    pub(super) source: io::Error,
}

impl fmt::Display for TrajectoryImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.path.display())?;
        if let Some(frame) = self.frame {
            write!(formatter, " frame {frame}")?;
        }
        write!(formatter, ": {}", self.source)
    }
}

impl std::error::Error for TrajectoryImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

pub(super) fn trajectory_topology(
    structure: &ImportedStructure,
    format: TrajectoryFormat,
) -> io::Result<&Topology> {
    let topology = structure.topology();
    let complete = structure.trajectory_source.is_some()
        || structure
            .frames
            .first()
            .is_some_and(|frame| frame.present().count_present() == topology.atom_count());
    if !matches!(
        structure.provenance.format,
        ImportFormat::Gro
            | ImportFormat::GroTopology
            | ImportFormat::Tpr
            | ImportFormat::Pdb
            | ImportFormat::AmberTopology
            | ImportFormat::CharmmTopology
    ) || !complete
    {
        return Err(invalid(format!(
            "{format} requires a complete GROMACS, PDB, AMBER, or CHARMM structure"
        )));
    }
    Ok(topology)
}

pub(crate) fn trajectory_reference_cell(structure: &ImportedStructure) -> Option<UnitCell> {
    if let Some(source) = &structure.trajectory_source {
        return source.reference_cell;
    }
    structure
        .frames
        .first()
        .and_then(CoordinateFrame::unit_cell)
}

pub(super) fn decoded_frame_bytes(atoms: usize) -> Option<usize> {
    atoms
        .checked_mul(size_of::<PositionAngstrom>())
        .and_then(|bytes| bytes.checked_add(atoms.div_ceil(64) * size_of::<u64>()))
        .and_then(|bytes| bytes.checked_add(size_of::<CoordinateFrame>()))
}
