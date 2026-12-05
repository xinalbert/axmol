#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! File-format adapters that normalize molecular structures into `axmol-core`.
//!
//! Parsers retain source-specific semantics only long enough to create stable
//! topology and coordinate-frame values. No PDB or mmCIF parser type appears in
//! the returned domain model.

mod diagnostic;
mod dx;
mod export;
mod file;
mod gro;
mod gromacs;
mod ligand;
pub mod mmcif;
pub mod pdb;
mod secondary_structure;
#[cfg(feature = "session")]
pub mod session;
mod trajectory;
mod trr;
mod xtc;

use std::{error::Error, fmt, sync::Arc};

use axmol_core::{CoordinateFrame, ResidueKey, Topology};

pub use diagnostic::{
    ImportDiagnostic, ImportDiagnosticCode, ImportDiagnosticSeverity, ImportLocation,
};
pub use dx::{DX_POINT_LIMIT, DxGrid, import_dx_file, import_dx_text};
pub use export::{
    ExportFrames, StructureExportError, export_sdf_records, export_structure_file,
    export_structure_frames,
};
pub use file::{FileImportError, TEXT_BYTE_LIMIT, detect_text_format, import_file};
pub use gro::{GroImportError, import_gro_text};
pub use ligand::xyz::import_xyz_text;
pub use ligand::{
    AtomAnnotation, BondAnnotation, CoordinateDimension, LigandImportError, RecordMetadata,
};
pub use mmcif::{MmcifImportError, import_mmcif_reader, import_mmcif_text};
pub use pdb::{PdbImportError, import_pdb_reader, import_pdb_text};
pub use secondary_structure::{SecondaryStructureKind, SecondaryStructureSegment};
pub use trajectory::{MdcrdBox, TrajectoryFormat, TrajectoryImportError, TrajectorySource};
pub use trajectory::{TrajectoryImportError as XtcImportError, TrajectorySource as XtcSource};
pub use xtc::XTC_DECODED_BYTE_LIMIT;

/// Source format requested from the format-dispatch entry point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// Protein Data Bank fixed-column text format.
    Pdb,
    /// Macromolecular Crystallographic Information File text format.
    Mmcif,
    /// MDL MOL single-molecule file.
    Mol,
    /// MDL SD file with one or more molecular records.
    Sdf,
    /// Tripos MOL2 molecular records.
    Mol2,
    /// GROMACS coordinate snapshot.
    Gro,
    /// Plain XYZ Cartesian coordinates in angstroms.
    Xyz,
}

impl fmt::Display for ImportFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pdb => formatter.write_str("PDB"),
            Self::Mmcif => formatter.write_str("mmCIF"),
            Self::Mol => formatter.write_str("MOL"),
            Self::Sdf => formatter.write_str("SDF"),
            Self::Mol2 => formatter.write_str("MOL2"),
            Self::Gro => formatter.write_str("GRO"),
            Self::Xyz => formatter.write_str("XYZ"),
        }
    }
}

/// Source facts retained for one normalized structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProvenance {
    format: ImportFormat,
    model_numbers: Vec<Option<i32>>,
}

impl ImportProvenance {
    pub(crate) fn new(format: ImportFormat, model_numbers: Vec<Option<i32>>) -> Self {
        Self {
            format,
            model_numbers,
        }
    }

    /// Returns the source format used for this import.
    #[must_use]
    pub const fn format(&self) -> ImportFormat {
        self.format
    }

    /// Returns source MODEL numbers in frame order; `None` is an implicit model.
    #[must_use]
    pub fn model_numbers(&self) -> &[Option<i32>] {
        &self.model_numbers
    }
}

/// One normalized topology with all compatible coordinate frames from an import.
#[derive(Debug, Clone)]
pub struct ImportedStructure {
    topology: Arc<Topology>,
    frames: Vec<CoordinateFrame>,
    provenance: ImportProvenance,
    record: Option<RecordMetadata>,
    secondary_structure: Vec<SecondaryStructureSegment>,
    chain_terminations: Vec<Vec<ResidueKey>>,
    coordinate_records: Vec<CoordinateRecord>,
    cif_labels: Vec<CifLabels>,
    mdl: Option<ligand::mdl::MdlMetadata>,
    mol2_molecule_type: Option<String>,
    trajectory_source: Option<TrajectorySource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoordinateRecord {
    Atom,
    Hetatm,
    Other,
}

#[derive(Debug, Clone, Default)]
struct CifLabels {
    atom: String,
    residue: String,
}

impl ImportedStructure {
    pub(crate) fn new(
        topology: Topology,
        frames: Vec<CoordinateFrame>,
        provenance: ImportProvenance,
    ) -> Self {
        Self {
            topology: Arc::new(topology),
            frames,
            provenance,
            record: None,
            secondary_structure: Vec::new(),
            chain_terminations: Vec::new(),
            coordinate_records: Vec::new(),
            cif_labels: Vec::new(),
            mdl: None,
            mol2_molecule_type: None,
            trajectory_source: None,
        }
    }

    /// Returns molecular-record annotations aligned with this structure, if present.
    #[must_use]
    pub const fn record(&self) -> Option<&RecordMetadata> {
        self.record.as_ref()
    }

    /// Whether the format explicitly enumerates all bonds, even when it lists zero.
    #[must_use]
    pub const fn has_explicit_bond_table(&self) -> bool {
        matches!(
            self.provenance.format(),
            ImportFormat::Mol | ImportFormat::Sdf | ImportFormat::Mol2
        )
    }

    /// Returns the immutable atom, residue, chain, and bond topology.
    #[must_use]
    pub fn topology(&self) -> &Topology {
        &self.topology
    }

    /// Shares this immutable topology with another owner without copying its data.
    #[must_use]
    pub fn shared_topology(&self) -> Arc<Topology> {
        Arc::clone(&self.topology)
    }

    /// Returns frames stored inline, aligned with [`Self::topology`].
    /// Use [`Self::load_frame`] to access frames in indexed trajectories.
    #[must_use]
    pub fn frames(&self) -> &[CoordinateFrame] {
        &self.frames
    }

    /// Counts both inline and indexed frames.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.trajectory_source
            .as_ref()
            .map_or(self.frames.len(), TrajectorySource::frame_count)
    }

    /// Loads the zero-based frame aligned with this topology.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid index or an unavailable or invalid indexed frame.
    pub fn load_frame(&self, index: usize) -> std::io::Result<Arc<CoordinateFrame>> {
        if let Some(result) = self
            .trajectory_source
            .as_ref()
            .and_then(|source| source.load_indexed_frame(index, &self.topology))
        {
            return result.map_err(std::io::Error::other);
        }
        self.frames
            .get(index)
            .cloned()
            .map(Arc::new)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("frame must be 1–{}", self.frame_count()),
                )
            })
    }

    /// File-declared protein helices and beta strands, in source order.
    #[must_use]
    pub fn secondary_structure(&self) -> &[SecondaryStructureSegment] {
        &self.secondary_structure
    }

    /// Residues followed by a source chain termination in the given frame.
    #[must_use]
    pub fn chain_terminations(&self, frame: usize) -> &[ResidueKey] {
        let frame = if self.trajectory_source.is_some() && frame < self.frame_count() {
            0
        } else {
            frame
        };
        self.chain_terminations
            .get(frame)
            .map_or(&[], Vec::as_slice)
    }

    /// Returns retained source-format and source-model facts.
    #[must_use]
    pub const fn provenance(&self) -> &ImportProvenance {
        &self.provenance
    }

    /// Describes a trajectory attached by explicit source atom order, when present.
    #[must_use]
    pub const fn trajectory_source(&self) -> Option<&TrajectorySource> {
        self.trajectory_source.as_ref()
    }

    /// Returns the XTC source when the record has an XTC attachment.
    #[must_use]
    pub const fn xtc_source(&self) -> Option<&XtcSource> {
        match self.trajectory_source() {
            Some(source) if matches!(source.format(), TrajectoryFormat::Xtc) => Some(source),
            _ => None,
        }
    }
}

/// Successful import output, including every non-fatal diagnostic.
#[derive(Debug, Clone)]
pub struct ImportResult {
    structures: Vec<ImportedStructure>,
    diagnostics: Vec<ImportDiagnostic>,
}

impl ImportResult {
    pub(crate) fn new(
        structures: Vec<ImportedStructure>,
        diagnostics: Vec<ImportDiagnostic>,
    ) -> Self {
        Self {
            structures,
            diagnostics,
        }
    }

    /// Returns normalized structures, split when source models have incompatible topologies.
    #[must_use]
    pub fn structures(&self) -> &[ImportedStructure] {
        &self.structures
    }

    /// Returns all recoverable parser and normalization diagnostics.
    #[must_use]
    pub fn diagnostics(&self) -> &[ImportDiagnostic] {
        &self.diagnostics
    }
}

/// Failure from the format-dispatch entry point.
#[derive(Debug)]
pub enum ImportError {
    /// The requested format has no adapter in this build.
    UnsupportedFormat(ImportFormat),
    /// mmCIF parsing or normalization failed.
    Mmcif(MmcifImportError),
    /// PDB parsing or normalization failed.
    Pdb(PdbImportError),
    /// MOL/SDF, MOL2 or XYZ parsing or normalization failed.
    Ligand(LigandImportError),
    /// GRO parsing or normalization failed.
    Gro(GroImportError),
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(format) => {
                write!(formatter, "{format} import is not implemented")
            }
            Self::Mmcif(error) => error.fmt(formatter),
            Self::Pdb(error) => error.fmt(formatter),
            Self::Ligand(error) => error.fmt(formatter),
            Self::Gro(error) => error.fmt(formatter),
        }
    }
}

impl Error for ImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Mmcif(error) => Some(error),
            Self::Pdb(error) => Some(error),
            Self::Ligand(error) => Some(error),
            Self::Gro(error) => Some(error),
            Self::UnsupportedFormat(_) => None,
        }
    }
}

impl From<PdbImportError> for ImportError {
    fn from(error: PdbImportError) -> Self {
        Self::Pdb(error)
    }
}

impl From<MmcifImportError> for ImportError {
    fn from(error: MmcifImportError) -> Self {
        Self::Mmcif(error)
    }
}

/// Imports text through the selected available format adapter.
///
/// # Errors
///
/// Returns [`ImportError::UnsupportedFormat`] for formats without an adapter,
/// or a format-specific error when source text cannot be normalized safely.
pub fn import_text(format: ImportFormat, text: &str) -> Result<ImportResult, ImportError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match format {
        ImportFormat::Pdb => import_pdb_text(text).map_err(Into::into),
        ImportFormat::Mmcif => import_mmcif_text(text).map_err(Into::into),
        ImportFormat::Mol | ImportFormat::Sdf => {
            ligand::mdl::import(format, text).map_err(ImportError::Ligand)
        }
        ImportFormat::Mol2 => ligand::mol2::import(text).map_err(ImportError::Ligand),
        ImportFormat::Gro => import_gro_text(text).map_err(ImportError::Gro),
        ImportFormat::Xyz => import_xyz_text(text).map_err(ImportError::Ligand),
    }
}
