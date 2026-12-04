#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! File-format adapters that normalize molecular structures into `axmol-core`.
//!
//! Parsers retain source-specific semantics only long enough to create stable
//! topology and coordinate-frame values. No PDB or mmCIF parser type appears in
//! the returned domain model.

mod diagnostic;
pub mod mmcif;
pub mod pdb;

use std::{error::Error, fmt};

use axmol_core::{CoordinateFrame, Topology};

pub use diagnostic::{
    ImportDiagnostic, ImportDiagnosticCode, ImportDiagnosticSeverity, ImportLocation,
};
pub use mmcif::{MmcifImportError, import_mmcif_reader, import_mmcif_text};
pub use pdb::{PdbImportError, import_pdb_reader, import_pdb_text};

/// Source format requested from the format-dispatch entry point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// Protein Data Bank fixed-column text format.
    Pdb,
    /// Macromolecular Crystallographic Information File text format.
    Mmcif,
}

impl fmt::Display for ImportFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pdb => formatter.write_str("PDB"),
            Self::Mmcif => formatter.write_str("mmCIF"),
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
    topology: Topology,
    frames: Vec<CoordinateFrame>,
    provenance: ImportProvenance,
}

impl ImportedStructure {
    pub(crate) fn new(
        topology: Topology,
        frames: Vec<CoordinateFrame>,
        provenance: ImportProvenance,
    ) -> Self {
        Self {
            topology,
            frames,
            provenance,
        }
    }

    /// Returns the immutable atom, residue, chain, and bond topology.
    #[must_use]
    pub const fn topology(&self) -> &Topology {
        &self.topology
    }

    /// Returns coordinate frames aligned with [`Self::topology`].
    #[must_use]
    pub fn frames(&self) -> &[CoordinateFrame] {
        &self.frames
    }

    /// Returns retained source-format and source-model facts.
    #[must_use]
    pub const fn provenance(&self) -> &ImportProvenance {
        &self.provenance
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
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(format) => {
                write!(formatter, "{format} import is not implemented")
            }
            Self::Mmcif(error) => error.fmt(formatter),
            Self::Pdb(error) => error.fmt(formatter),
        }
    }
}

impl Error for ImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Mmcif(error) => Some(error),
            Self::Pdb(error) => Some(error),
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
    match format {
        ImportFormat::Pdb => import_pdb_text(text).map_err(Into::into),
        ImportFormat::Mmcif => import_mmcif_text(text).map_err(Into::into),
    }
}
