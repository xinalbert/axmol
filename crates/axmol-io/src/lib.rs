#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]

//! File-format adapters that normalize molecular structures into `axmol-core`.
//!
//! Parsers retain source-specific semantics only long enough to create stable
//! topology and coordinate-frame values. No PDB or mmCIF parser type appears in
//! the returned domain model.

mod assembly;
mod coordinate_store;
mod diagnostic;
mod dx;
mod export;
mod fasta;
mod file;
mod gromacs;
mod ligand;
mod md_topology;
pub mod mmcif;
mod model_frame;
pub mod pdb;
mod secondary_structure;
mod sequence;
#[cfg(feature = "session")]
pub mod session;
mod structure_edit;
mod trajectory;
pub mod vina;
pub use coordinate_store::{CoordinateStore, CoordinateStoreWriter};

use std::{error::Error, fmt, sync::Arc};

use axmol_core::{CoordinateFrame, ResidueKey, Topology};

pub use diagnostic::{
    ImportDiagnostic, ImportDiagnosticCode, ImportDiagnosticSeverity, ImportLocation,
};
pub use dx::{DX_POINT_LIMIT, DxGrid, import_dx_file, import_dx_file_cancellable, import_dx_text};
pub use export::{
    ExportFrames, PdbqtExportMode, StructureExportError, StructureExportOptions,
    export_sdf_records, export_structure_file, export_structure_file_with_options,
    export_structure_frames, export_topology_frames,
};
pub use fasta::{
    FASTA_RECORD_LIMIT, FastaRecord, export_fasta_file, import_fasta_file,
    import_fasta_file_cancellable, import_fasta_text, is_fasta_path,
};
pub use file::{
    FileImportError, TEXT_BYTE_LIMIT, detect_text_format, import_file, import_file_cancellable,
};
pub use gromacs::gro::{GroImportError, import_gro_text};
pub use gromacs::topology::{
    GromacsTopologyError, import_gromacs_topology, import_gromacs_topology_cancellable,
};
pub use ligand::cml::import_cml_text;
pub use ligand::maestro::import_maestro_text;
pub use ligand::molecular_graph::{
    GRAPH_RECORD_LIMIT, GRAPH_TOTAL_ATOM_LIMIT, GraphAtom, GraphBond, GraphBondOrder, GraphFormat,
    MolecularGraphRecord, export_graph_file, import_graph_file_cancellable,
    import_graph_text_cancellable, import_smiles_file_cancellable, import_smiles_text,
    import_smiles_text_cancellable, is_smiles_path,
};
pub use ligand::molecular_graph::{
    GRAPH_RECORD_LIMIT as SMILES_RECORD_LIMIT, GRAPH_TOTAL_ATOM_LIMIT as SMILES_TOTAL_ATOM_LIMIT,
    GraphAtom as SmilesAtom, GraphBond as SmilesBond, GraphBondOrder as SmilesBondOrder,
    MolecularGraphRecord as SmilesRecord,
};
pub use ligand::repair::repair_ligand_sdf;
pub use ligand::xyz::import_xyz_text;
pub use ligand::{
    AtomAnnotation, BondAnnotation, CoordinateDimension, LigandImportError, PartialChargeSource,
    RecordMetadata,
};
pub use md_topology::{MdTopologyError, import_md_topology, import_md_topology_cancellable};
pub use mmcif::binary::{BinaryCifImportError, import_binary_cif};
pub use mmcif::{MmcifImportError, import_mmcif_reader, import_mmcif_text};
pub use pdb::variants::{
    PdbVariantImportError, PdbqtBranch, PdbqtTorsionTree, import_pdbqt_text, import_pqr_text,
};
pub use pdb::{PdbImportError, import_pdb_reader, import_pdb_text};
pub use secondary_structure::{SecondaryStructureKind, SecondaryStructureSegment};
pub use sequence::{ChainSequence, observed_chain_sequences};
pub use structure_edit::{BondEdit, EditedRecord, NewAtom, RecordEdit};
pub use trajectory::XTC_DECODED_BYTE_LIMIT;
pub use trajectory::{
    MdcrdBox, PreparedTrajectory, TrajectoryBinding, TrajectoryFormat, TrajectoryImportError,
    TrajectorySource, export_trajectory,
};
pub use trajectory::{TrajectoryImportError as XtcImportError, TrajectorySource as XtcSource};

/// Source format requested from the format-dispatch entry point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// Protein Data Bank fixed-column text format.
    Pdb,
    /// `AutoDock` coordinates, partial charges and atom types.
    Pdbqt,
    /// APBS coordinates with partial charges and radii.
    Pqr,
    /// PDBx/mmCIF structure data, including `BinaryCIF` input.
    Mmcif,
    /// Small-molecule crystal structure using coreCIF fractional atom sites.
    CrystalCif,
    /// MDL MOL single-molecule file.
    Mol,
    /// MDL SD file with one or more molecular records.
    Sdf,
    /// Tripos MOL2 molecular records.
    Mol2,
    /// Chemical Markup Language molecular records with source coordinates.
    Cml,
    /// Maestro full connection-table molecular records.
    Maestro,
    /// GROMACS coordinate snapshot.
    Gro,
    /// GROMACS TOP/ITP topology bound to a GRO coordinate snapshot.
    GroTopology,
    /// GROMACS portable run input containing topology and a snapshot.
    Tpr,
    /// AMBER topology bound to coordinates.
    AmberTopology,
    /// CHARMM PSF topology bound to coordinates.
    CharmmTopology,
    /// Plain XYZ Cartesian coordinates in angstroms.
    Xyz,
}

impl fmt::Display for ImportFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pdb => formatter.write_str("PDB"),
            Self::Pdbqt => formatter.write_str("PDBQT"),
            Self::Pqr => formatter.write_str("PQR"),
            Self::Mmcif => formatter.write_str("mmCIF"),
            Self::CrystalCif => formatter.write_str("Crystal CIF"),
            Self::Mol => formatter.write_str("MOL"),
            Self::Sdf => formatter.write_str("SDF"),
            Self::Mol2 => formatter.write_str("MOL2"),
            Self::Cml => formatter.write_str("CML"),
            Self::Maestro => formatter.write_str("Maestro"),
            Self::Gro => formatter.write_str("GRO"),
            Self::Tpr => formatter.write_str("GROMACS TPR"),
            Self::GroTopology => formatter.write_str("GROMACS topology + GRO"),
            Self::AmberTopology => formatter.write_str("AMBER topology"),
            Self::CharmmTopology => formatter.write_str("CHARMM PSF"),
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
    pdbqt_torsion_trees: Vec<PdbqtTorsionTree>,
    trajectory_source: Option<TrajectorySource>,
    coordinate_store: Option<CoordinateStore>,
    coordinate_revision: Arc<()>,
    bond_inference_override: Option<bool>,
    suppressed_bonds: Vec<[axmol_core::AtomKey; 2]>,
    declared_sequences: Arc<[ChainSequence]>,
    assemblies: Arc<assembly::Assemblies>,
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
            pdbqt_torsion_trees: Vec::new(),
            trajectory_source: None,
            coordinate_store: None,
            coordinate_revision: Arc::new(()),
            bond_inference_override: None,
            suppressed_bonds: Vec::new(),
            declared_sequences: Arc::default(),
            assemblies: Arc::default(),
        }
    }

    /// Returns molecular-record annotations aligned with this structure, if present.
    #[must_use]
    pub const fn record(&self) -> Option<&RecordMetadata> {
        self.record.as_ref()
    }

    /// Ordered, file-declared PDBQT torsion trees in this pose.
    #[must_use]
    pub fn pdbqt_torsion_trees(&self) -> &[PdbqtTorsionTree] {
        &self.pdbqt_torsion_trees
    }

    fn is_hydrogen_attachment(&self, bond: &axmol_core::Bond) -> bool {
        bond.kind() == axmol_core::BondKind::Covalent
            && matches!(
                bond.order(),
                axmol_core::BondOrder::Single | axmol_core::BondOrder::Unknown
            )
            && [bond.atom_a(), bond.atom_b()].into_iter().any(|key| {
                self.topology
                    .atom(key)
                    .is_some_and(|atom| atom.element().symbol() == Some("H"))
            })
    }

    /// Whether this record's incomplete connectivity is supplemented by distance.
    #[must_use]
    pub fn infers_missing_bonds(&self) -> bool {
        self.bond_inference_override.unwrap_or_else(|| {
            let format = self.provenance.format();
            let bonds = self.topology.bonds();
            if self.has_explicit_bond_table() || format == ImportFormat::CrystalCif {
                return false;
            }
            if bonds.is_empty() || format == ImportFormat::Pdbqt {
                return true;
            }
            // Explicit H attachments alone do not describe the protein backbone.
            let heavy_only = matches!(format, ImportFormat::Pdb | ImportFormat::Mmcif)
                && bonds.iter().any(|bond| self.is_hydrogen_attachment(bond));
            let atom_count = if heavy_only {
                self.topology
                    .atoms()
                    .iter()
                    .filter(|atom| atom.element().symbol() != Some("H"))
                    .count()
            } else {
                self.topology.atom_count()
            };
            bonds
                .iter()
                .filter(|bond| bond.source() != axmol_core::BondSource::ComponentDictionary)
                .filter(|bond| !heavy_only || !self.is_hydrogen_attachment(bond))
                .count()
                * 4
                < atom_count
        })
    }

    /// Atom pairs the user has removed from distance-derived connectivity.
    #[must_use]
    pub fn suppressed_bonds(&self) -> &[[axmol_core::AtomKey; 2]] {
        &self.suppressed_bonds
    }

    /// Whether this record needs session support for edited distance bonding.
    #[must_use]
    pub fn has_bond_inference_edits(&self) -> bool {
        self.bond_inference_override.is_some() || !self.suppressed_bonds.is_empty()
    }

    /// Whether the format explicitly enumerates all bonds, even when it lists zero.
    #[must_use]
    pub const fn has_explicit_bond_table(&self) -> bool {
        matches!(
            self.provenance.format(),
            ImportFormat::Mol
                | ImportFormat::Sdf
                | ImportFormat::Mol2
                | ImportFormat::Cml
                | ImportFormat::Maestro
                | ImportFormat::Tpr
                | ImportFormat::GroTopology
                | ImportFormat::AmberTopology
                | ImportFormat::CharmmTopology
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
    /// Use [`Self::load_frame`] for indexed trajectories and disk-backed coordinate edits.
    #[must_use]
    pub fn frames(&self) -> &[CoordinateFrame] {
        &self.frames
    }

    /// Replaces coordinates without changing topology, atom identity or record metadata.
    /// Indexed trajectories become inline snapshots; the source file is never changed.
    ///
    /// # Errors
    ///
    /// Rejects a changed frame count, incompatible topology, or PDBQT torsion trees.
    pub fn with_coordinate_frames(&self, frames: Vec<CoordinateFrame>) -> Result<Self, String> {
        if frames.len() != self.frame_count()
            || frames
                .iter()
                .any(|frame| !frame.is_compatible_with(&self.topology))
        {
            return Err("replacement coordinates must preserve frame count and topology".into());
        }
        if self.provenance.format() == ImportFormat::Pdbqt {
            return Err("coordinate smoothing is unavailable for PDBQT torsion trees".into());
        }
        let mut structure = self.clone();
        if structure.trajectory_source.take().is_some() {
            let terminations = self.chain_terminations(0).to_vec();
            structure.chain_terminations = vec![terminations; frames.len()];
            structure.provenance.model_numbers = vec![None; frames.len()];
        }
        structure.coordinate_revision = Arc::new(());
        structure.coordinate_store = None;
        structure.frames = frames;
        Ok(structure)
    }

    /// Counts inline, indexed and disk-edited frames.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.coordinate_store.as_ref().map_or_else(
            || {
                self.trajectory_source
                    .as_ref()
                    .map_or(self.frames.len(), TrajectorySource::frame_count)
            },
            CoordinateStore::frame_count,
        )
    }

    /// Loads the zero-based frame aligned with this topology.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid index or an unavailable or invalid indexed frame.
    pub fn load_frame(&self, index: usize) -> std::io::Result<Arc<CoordinateFrame>> {
        if let Some(store) = &self.coordinate_store {
            return store.load(index, &self.topology);
        }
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

    /// Keeps a single zero-based record and the original import diagnostics.
    #[must_use]
    pub fn into_record(self, index: usize) -> Option<Self> {
        let (structures, diagnostics) = self.into_parts();
        let structure = structures.into_iter().nth(index)?;
        Some(Self::new(vec![structure], diagnostics))
    }

    /// Remove one record while keeping the other records and their original order.
    pub fn remove_record(&mut self, index: usize) -> Option<ImportedStructure> {
        (index < self.structures.len()).then(|| self.structures.remove(index))
    }

    /// Replaces one record while retaining the other records and diagnostics.
    pub fn replace_record(&mut self, index: usize, structure: ImportedStructure) -> Option<()> {
        *self.structures.get_mut(index)? = structure;
        Some(())
    }

    /// Replaces coordinates of an editable inline frame with data from the same topology.
    ///
    /// # Errors
    ///
    /// Rejects external trajectories, PDBQT poses, invalid indices and incompatible frames.
    pub fn replace_inline_frame(
        &mut self,
        record: usize,
        frame: usize,
        data: CoordinateFrame,
    ) -> Result<(), String> {
        let structure = self.structures.get_mut(record).ok_or("unknown record")?;
        structure.validate_inline_edit(frame)?;
        if !data.is_compatible_with(&structure.topology) {
            return Err("replacement frame has a different topology".into());
        }
        structure.frames[frame] = data;
        structure.coordinate_revision = Arc::new(());
        Ok(())
    }

    /// Transfers the normalized structures and diagnostics to an application.
    #[must_use]
    pub fn into_parts(self) -> (Vec<ImportedStructure>, Vec<ImportDiagnostic>) {
        (self.structures, self.diagnostics)
    }
}

/// Failure from the format-dispatch entry point.
#[derive(Debug)]
pub enum ImportError {
    /// The caller cancelled the import.
    Cancelled,
    /// The requested format has no adapter in this build.
    UnsupportedFormat(ImportFormat),
    /// mmCIF parsing or normalization failed.
    Mmcif(MmcifImportError),
    /// `BinaryCIF` decoding or normalization failed.
    BinaryCif(BinaryCifImportError),
    /// PDB parsing or normalization failed.
    Pdb(PdbImportError),
    /// PDBQT or PQR parsing or normalization failed.
    PdbVariant(PdbVariantImportError),
    /// A molecular-record parser or normalization failed.
    Ligand(LigandImportError),
    /// GRO parsing or normalization failed.
    Gro(GroImportError),
    /// TPR decoding or normalization failed.
    Tpr(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("structure import cancelled"),
            Self::UnsupportedFormat(format) => {
                write!(formatter, "{format} import is not implemented")
            }
            Self::Mmcif(error) => error.fmt(formatter),
            Self::BinaryCif(error) => error.fmt(formatter),
            Self::Pdb(error) => error.fmt(formatter),
            Self::PdbVariant(error) => error.fmt(formatter),
            Self::Ligand(error) => error.fmt(formatter),
            Self::Gro(error) => error.fmt(formatter),
            Self::Tpr(reason) => write!(formatter, "GROMACS TPR: {reason}"),
        }
    }
}

impl Error for ImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Mmcif(error) => Some(error),
            Self::BinaryCif(error) => Some(error),
            Self::Pdb(error) => Some(error),
            Self::PdbVariant(error) => Some(error),
            Self::Ligand(error) => Some(error),
            Self::Gro(error) => Some(error),
            Self::Cancelled | Self::UnsupportedFormat(_) | Self::Tpr(_) => None,
        }
    }
}

impl From<PdbImportError> for ImportError {
    fn from(error: PdbImportError) -> Self {
        match error {
            PdbImportError::Cancelled => Self::Cancelled,
            error => Self::Pdb(error),
        }
    }
}

impl From<MmcifImportError> for ImportError {
    fn from(error: MmcifImportError) -> Self {
        match error {
            MmcifImportError::Cancelled => Self::Cancelled,
            error => Self::Mmcif(error),
        }
    }
}

/// Imports text through the selected available format adapter.
///
/// # Errors
///
/// Returns [`ImportError::UnsupportedFormat`] for formats without an adapter,
/// or a format-specific error when source text cannot be normalized safely.
pub fn import_text(format: ImportFormat, text: &str) -> Result<ImportResult, ImportError> {
    import_text_cancellable(format, text, &|| false)
}

/// Imports structure text with cancellation checks around dispatch and during
/// supported long-running parser loops.
///
/// # Errors
/// Returns a format error for damaged input or a cancellation diagnostic.
pub fn import_text_cancellable(
    format: ImportFormat,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, ImportError> {
    if cancelled() {
        return Err(ImportError::Cancelled);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let result = match format {
        ImportFormat::Pdb => pdb::import_cancellable(text, cancelled).map_err(Into::into),
        ImportFormat::Pdbqt => import_pdbqt_text(text).map_err(ImportError::PdbVariant),
        ImportFormat::Pqr => import_pqr_text(text).map_err(ImportError::PdbVariant),
        ImportFormat::Mmcif | ImportFormat::CrystalCif => {
            mmcif::import_mmcif_text_with_ccd(text, None, cancelled).map_err(Into::into)
        }
        ImportFormat::Mol | ImportFormat::Sdf => ligand::mdl::import(format, text, cancelled)
            .map_err(|error| {
                if error.cancelled {
                    ImportError::Cancelled
                } else {
                    ImportError::Ligand(error)
                }
            }),
        ImportFormat::Mol2 => ligand::mol2::import(text).map_err(ImportError::Ligand),
        ImportFormat::Cml => import_cml_text(text).map_err(ImportError::Ligand),
        ImportFormat::Maestro => {
            ligand::maestro::import_cancellable(text, cancelled).map_err(ImportError::Ligand)
        }
        ImportFormat::Gro => gromacs::gro::import_cancellable(text, cancelled).map_err(|error| {
            if error.cancelled {
                ImportError::Cancelled
            } else {
                ImportError::Gro(error)
            }
        }),
        ImportFormat::Tpr
        | ImportFormat::GroTopology
        | ImportFormat::AmberTopology
        | ImportFormat::CharmmTopology => Err(ImportError::UnsupportedFormat(format)),
        ImportFormat::Xyz => import_xyz_text(text).map_err(ImportError::Ligand),
    };
    if cancelled() {
        return Err(ImportError::Cancelled);
    }
    result
}
