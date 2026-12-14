use std::{
    error::Error,
    fmt,
    io::{self, BufWriter, Write},
    ops::Range,
    path::Path,
};

use axmol_core::{Atom, AtomIndex, Bond, CoordinateFrame, Topology};
use flate2::{Compression, write::GzEncoder};

use crate::{ImportedStructure, TEXT_BYTE_LIMIT};

mod mdl;
mod mmcif;
mod mol2;
mod pdb;
mod pdbqt;
mod pqr;
mod xyz;

#[derive(Debug, Clone, Copy)]
enum Format {
    Pdb,
    Mmcif,
    Mol2,
    Mol,
    Sdf,
    Xyz,
    Pdbqt,
    Pqr,
}

/// Coordinate frames from one topology to include in an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFrames {
    /// One frame, identified by its zero-based index.
    One(usize),
    /// All frames in input order.
    All,
}

/// Record layout for exporting an already prepared PDBQT structure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PdbqtExportMode {
    /// General PDBQT output, including available model, cell and bond records.
    #[default]
    Standard,
    /// Uncompressed single-ligand input for `AutoDock` Vina 1.2.7.
    VinaLigand,
    /// Uncompressed rigid-receptor input for `AutoDock` Vina 1.2.7.
    VinaRigidReceptor,
}

/// Options for writing a single structure frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct StructureExportOptions {
    /// A Vina mode requires an uncompressed `.pdbqt` destination.
    pub pdbqt_mode: PdbqtExportMode,
}

/// A structure export failed before replacing its destination.
#[derive(Debug)]
pub enum StructureExportError {
    /// The format, frame, selection or a field could not be written.
    Invalid(String),
    /// Creating, writing or replacing the output file failed.
    Io(io::Error),
}

impl fmt::Display for StructureExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => formatter.write_str(message),
            Self::Io(source) => source.fmt(formatter),
        }
    }
}

impl Error for StructureExportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::Invalid(_) => None,
        }
    }
}

impl From<io::Error> for StructureExportError {
    fn from(source: io::Error) -> Self {
        Self::Io(source)
    }
}

type Result<T> = std::result::Result<T, StructureExportError>;

pub(crate) fn invalid(message: impl Into<String>) -> StructureExportError {
    StructureExportError::Invalid(message.into())
}

/// Writes one frame in original coordinate space and returns its exported atom count.
///
/// The frame index is zero-based. See [`export_structure_frames`] for path and
/// selection arguments.
///
/// # Errors
///
/// Returns an error for unavailable frames, empty or incompatible selections,
/// unrepresentable fields, or filesystem failures. The destination is replaced
/// only after writing the complete file.
pub fn export_structure_file(
    structure: &ImportedStructure,
    frame_index: usize,
    selection: Option<&[bool]>,
    path: impl AsRef<Path>,
) -> Result<usize> {
    export_structure_frames(structure, ExportFrames::One(frame_index), selection, path)
}

/// Writes one frame using the requested export options and returns its atom count.
///
/// Vina modes require all atoms of an imported PDBQT pose with Vina-supported
/// source atom types. Both omit `MODEL`, `ENDMDL`, `CRYST1` and `CONECT`.
/// A ligand must have a single complete torsion tree with `TORSDOF` and is
/// written without `END`. A rigid receptor must have no torsion trees.
///
/// # Errors
///
/// Returns the same errors as [`export_structure_file`], and rejects a Vina mode
/// with an incompatible destination or torsion layout. Failure preserves the destination.
pub fn export_structure_file_with_options(
    structure: &ImportedStructure,
    frame_index: usize,
    selection: Option<&[bool]>,
    path: impl AsRef<Path>,
    options: StructureExportOptions,
) -> Result<usize> {
    export_frames(
        structure,
        ExportFrames::One(frame_index),
        selection,
        path.as_ref(),
        options.pdbqt_mode,
    )
}

/// Writes caller-built topology and matching coordinate frames to PDB, mmCIF,
/// MOL, SDF or XYZ. Indices are zero-based and positions are in angstroms.
/// PDB and mmCIF use HETATM by default. Set the per-atom `polymer_atoms`
/// mask to true for atoms that should use ATOM. MOL and SDF use V3000.
///
/// # Errors
///
/// Rejects incompatible frames, a mismatched atom mask, missing coordinates,
/// unrepresentable fields or output failures.
pub fn export_topology_frames(
    topology: &Topology,
    frames: &[CoordinateFrame],
    polymer_atoms: Option<&[bool]>,
    path: impl AsRef<Path>,
) -> Result<usize> {
    let path = path.as_ref();
    let (format, _) = output_format(path)?;
    if matches!(format, Format::Mol2 | Format::Pdbqt | Format::Pqr) {
        return Err(invalid("output format requires source atom annotations"));
    }
    let mut structure = structure_from_frames(topology, frames)?;
    if polymer_atoms.is_some_and(|mask| mask.len() != topology.atoms().len()) {
        return Err(invalid(
            "ATOM record mask differs from the topology atom count",
        ));
    }
    structure.coordinate_records = (0..topology.atoms().len())
        .map(|index| {
            if polymer_atoms.is_some_and(|mask| mask[index]) {
                crate::CoordinateRecord::Atom
            } else {
                crate::CoordinateRecord::Hetatm
            }
        })
        .collect();
    export_structure_frames(&structure, ExportFrames::All, None, path)
}

pub(crate) fn structure_from_frames(
    topology: &Topology,
    frames: &[CoordinateFrame],
) -> Result<ImportedStructure> {
    if frames.is_empty()
        || frames
            .iter()
            .any(|frame| !frame.is_compatible_with(topology))
    {
        return Err(invalid(
            "expected at least one frame compatible with the topology",
        ));
    }
    let mut structure = ImportedStructure::new(
        topology.clone(),
        frames.to_vec(),
        crate::ImportProvenance::new(crate::ImportFormat::Xyz, vec![None; frames.len()]),
    );
    structure.mdl = Some(crate::ligand::mdl::MdlMetadata {
        version: crate::ligand::mdl::MdlVersion::V3000,
        chiral: 0,
        first_unsupported_line: None,
    });
    Ok(structure)
}

/// Writes frames in original coordinate space and returns the atom count per frame.
///
/// The extension chooses PDB, mmCIF, MOL2, MOL, SDF, XYZ, PQR or PDBQT. PDBQT
/// requires a source pose and its full atom table. A trailing gzip extension compresses
/// the result. The optional selection has one flag per topology atom and applies
/// to every frame.
///
/// # Errors
///
/// Returns an error for unavailable frames, empty or incompatible selections,
/// changing unit cells (except for coordinate-only XYZ), missing selected coordinates, unrepresentable fields,
/// oversized output, or filesystem failures. Failure preserves the destination.
pub fn export_structure_frames(
    structure: &ImportedStructure,
    frames: ExportFrames,
    selection: Option<&[bool]>,
    path: impl AsRef<Path>,
) -> Result<usize> {
    export_frames(
        structure,
        frames,
        selection,
        path.as_ref(),
        PdbqtExportMode::Standard,
    )
}

fn export_frames(
    structure: &ImportedStructure,
    frames: ExportFrames,
    selection: Option<&[bool]>,
    path: &Path,
    pdbqt_mode: PdbqtExportMode,
) -> Result<usize> {
    let (format, gzip) = output_format(path)?;
    if pdbqt_mode != PdbqtExportMode::Standard && (gzip || !matches!(format, Format::Pdbqt)) {
        return Err(invalid(
            "Vina export requires an uncompressed .pdbqt destination",
        ));
    }
    let available = structure.frame_count();
    let frame_indices = match frames {
        ExportFrames::One(index) if index < available => index..index + 1,
        ExportFrames::One(_) => return Err(invalid(format!("frame must be 1–{available}"))),
        ExportFrames::All if available != 0 => 0..available,
        ExportFrames::All => return Err(invalid("structure has no coordinate frames")),
    };
    if matches!(format, Format::Mol) && frame_indices.len() != 1 {
        return Err(invalid(
            "MOL requires one frame; use SDF for multiple frames",
        ));
    }
    if !matches!(format, Format::Xyz) {
        check_cells(structure, format, &frame_indices)?;
    }
    let ExportRows { atoms, serials } = export_rows(structure.topology(), selection)?;
    write_output(path, gzip, |writer| match format {
        Format::Pdb => pdb::write(writer, structure, &frame_indices, &atoms, serials),
        Format::Mmcif => mmcif::write(writer, structure, &frame_indices, &atoms, &serials),
        Format::Mol2 => mol2::write(writer, structure, &frame_indices, &atoms, &serials),
        Format::Xyz => xyz::write(writer, structure, frame_indices, &atoms),
        Format::Pdbqt => pdbqt::write(writer, structure, frame_indices, &atoms, pdbqt_mode),
        Format::Pqr => pqr::write(writer, structure, frame_indices, &atoms),
        Format::Mol | Format::Sdf => mdl::write(
            writer,
            structure,
            frame_indices,
            &atoms,
            &serials,
            matches!(format, Format::Sdf),
        ),
    })?;
    Ok(atoms.len())
}

/// Writes independent MDL records in order to an SDF file and returns the number of records.
///
/// Every record must contain one frame. The path must end in `.sdf` or `.sdf.gz`.
///
/// # Errors
///
/// Returns an error for empty input, an incompatible format or record, oversized output,
/// or filesystem failures. Failure preserves the destination.
pub fn export_sdf_records(
    structures: &[ImportedStructure],
    path: impl AsRef<Path>,
) -> Result<usize> {
    let path = path.as_ref();
    let (format, gzip) = output_format(path)?;
    if !matches!(format, Format::Sdf) {
        return Err(invalid("multiple records require a .sdf or .sdf.gz output"));
    }
    if structures.is_empty() {
        return Err(invalid("no records to export"));
    }
    write_output(path, gzip, |writer| {
        for (index, structure) in structures.iter().enumerate() {
            let mut write_record = || -> Result<()> {
                if structure.frame_count() != 1 {
                    return Err(invalid("expected one frame per independent record"));
                }
                check_cells(structure, format, &(0..1))?;
                let rows = export_rows(structure.topology(), None)?;
                mdl::write(writer, structure, 0..1, &rows.atoms, &rows.serials, true)
            };
            match write_record() {
                Err(StructureExportError::Invalid(message)) => {
                    return Err(invalid(format!("record {}: {message}", index + 1)));
                }
                result => result?,
            }
        }
        Ok(())
    })?;
    Ok(structures.len())
}

fn output_format(path: &Path) -> Result<(Format, bool)> {
    let extension = |path: &Path| {
        path.extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let mut suffix = extension(path);
    let gzip = suffix == "gz";
    if gzip {
        suffix = extension(Path::new(path.file_stem().unwrap_or_default()));
    }
    let format = match suffix.as_str() {
        "pdb" | "ent" => Format::Pdb,
        "cif" | "mmcif" => Format::Mmcif,
        "mol2" => Format::Mol2,
        "mol" => Format::Mol,
        "sdf" => Format::Sdf,
        "xyz" => Format::Xyz,
        "pdbqt" => Format::Pdbqt,
        "pqr" => Format::Pqr,
        _ => {
            return Err(invalid(
                "expected .pdb, .ent, .cif, .mmcif, .mol2, .mol, .sdf, .xyz, .pqr or .pdbqt (optional .gz)",
            ));
        }
    };
    Ok((format, gzip))
}

struct ExportRows<'a> {
    atoms: Vec<ExportAtom<'a>>,
    serials: Vec<Option<usize>>,
}

fn export_rows<'a>(topology: &'a Topology, selection: Option<&[bool]>) -> Result<ExportRows<'a>> {
    if selection.is_some_and(|mask| mask.len() != topology.atoms().len()) {
        return Err(invalid(
            "selection length differs from the topology atom count",
        ));
    }
    let mut atoms = Vec::new();
    let mut serials = vec![None; topology.atoms().len()];
    for (slot, atom) in topology.atoms().iter().enumerate() {
        if selection.is_some_and(|mask| !mask[slot]) {
            continue;
        }
        let index = topology
            .atom_index(atom.key())
            .ok_or_else(|| invalid(format!("{} has no topology index", atom.key())))?;
        serials[slot] = Some(atoms.len() + 1);
        atoms.push(ExportAtom { atom, index });
    }
    if atoms.is_empty() {
        return Err(invalid("no atoms selected for export"));
    }
    Ok(ExportRows { atoms, serials })
}

pub(crate) fn write_output(
    path: &Path,
    gzip: bool,
    write_structure: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    write_atomic(path, gzip, |writer| {
        write_structure(&mut BoundedOutput {
            writer,
            remaining: TEXT_BYTE_LIMIT,
        })
    })
}

pub(crate) fn write_atomic(
    path: &Path,
    gzip: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    let mut output = BufWriter::new(temporary.as_file_mut());
    if gzip {
        let mut encoder = GzEncoder::new(&mut output, Compression::default());
        write(&mut encoder)?;
        encoder.finish()?;
    } else {
        write(&mut output)?;
    }
    output.flush()?;
    drop(output);
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn check_cells(structure: &ImportedStructure, format: Format, frames: &Range<usize>) -> Result<()> {
    let first = structure.load_frame(frames.start)?.unit_cell();
    for index in frames.clone().skip(1) {
        if structure.load_frame(index)?.unit_cell() != first {
            return Err(invalid(format!("unit cell changes in frame {}", index + 1)));
        }
    }
    if matches!(format, Format::Mol2) && first.is_some() {
        return Err(invalid("MOL2 export cannot preserve a unit cell"));
    }
    if matches!(format, Format::Mol | Format::Sdf) && first.is_some() {
        return Err(invalid("MDL export cannot preserve a unit cell"));
    }
    Ok(())
}

struct ExportAtom<'a> {
    atom: &'a Atom,
    index: AtomIndex,
}

impl ExportAtom<'_> {
    fn position(&self, frame: &CoordinateFrame, frame_index: usize) -> Result<[f64; 3]> {
        frame.position(self.index).ok_or_else(|| {
            invalid(format!(
                "{} ({}) has no coordinates in frame {}",
                self.atom.key(),
                self.atom.name(),
                frame_index + 1
            ))
        })
    }
}

struct BoundedOutput<'a> {
    writer: &'a mut dyn Write,
    remaining: usize,
}

impl Write for BoundedOutput<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other(format!(
                "structure output exceeds the {TEXT_BYTE_LIMIT}-byte text limit"
            )));
        }
        let written = self.writer.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

fn bond_serials(topology: &Topology, bond: &Bond, serials: &[Option<usize>]) -> Option<[usize; 2]> {
    let first = topology.atom_index(bond.atom_a())?;
    let second = topology.atom_index(bond.atom_b())?;
    Some([serials[first.get()]?, serials[second.get()]?])
}

#[cfg(test)]
mod tests {
    use std::fs;

    use axmol_core::{FrameProperties, UnitCell};

    use super::*;
    use crate::{ImportFormat, import_file, import_text};

    #[test]
    fn mol2_export_writes_independent_named_records_for_each_frame() {
        let input = include_str!("../tests/fixtures/ligands/basic.mol2");
        let mut file = import_text(ImportFormat::Mol2, input).unwrap();
        let mut source = file.structures.remove(0);
        let positions = source.frames()[0]
            .present_positions()
            .map(|(_, [x, y, z])| Some([x + 5.0, y, z]))
            .collect();
        source.frames.push(
            CoordinateFrame::from_optional_positions(
                source.topology(),
                positions,
                FrameProperties::empty(),
            )
            .unwrap(),
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("models.mol2.gz");
        assert_eq!(
            export_structure_frames(&source, ExportFrames::All, None, &path).unwrap(),
            source.topology().atoms().len()
        );
        let result = import_file(path).unwrap();
        assert_eq!(result.diagnostics(), []);
        assert_eq!(result.structures().len(), 2);
        let original_name = &source.record().unwrap().name;
        for (index, record) in result.structures().iter().enumerate() {
            let metadata = record.record().unwrap();
            assert_eq!(
                metadata.name,
                format!("{original_name} [frame {}]", index + 1)
            );
            assert_eq!(metadata.atoms, source.record().unwrap().atoms);
            assert_eq!(metadata.bonds, source.record().unwrap().bonds);
            assert!(
                record.frames()[0]
                    .present_positions()
                    .eq(source.frames()[index].present_positions())
            );
        }
    }

    #[test]
    fn failed_ensemble_export_preserves_the_destination() {
        let input =
            "ATOM      1  N   ALA A   1      11.125   2.000   3.000                       N\n";
        let mut file = import_text(ImportFormat::Pdb, input).unwrap();
        let mut source = file.structures.remove(0);
        source.frames.push(
            CoordinateFrame::from_optional_positions(
                source.topology(),
                vec![None],
                FrameProperties::empty(),
            )
            .unwrap(),
        );
        let directory = tempfile::tempdir().unwrap();
        for extension in ["pdb", "cif.gz"] {
            let path = directory.path().join(format!("existing.{extension}"));
            fs::write(&path, b"keep this").unwrap();
            let error =
                export_structure_frames(&source, ExportFrames::All, None, &path).unwrap_err();
            assert!(error.to_string().contains("has no coordinates in frame 2"));
            assert_eq!(fs::read(&path).unwrap(), b"keep this");
        }

        let cell = UnitCell::new([10.0; 3], [90.0; 3]).unwrap();
        source.frames[1] = source.frames[0].clone().with_unit_cell(cell);
        let path = directory.path().join("existing.cif.gz");
        let error = export_structure_frames(&source, ExportFrames::All, None, &path).unwrap_err();
        assert!(error.to_string().contains("unit cell changes in frame 2"));
        assert_eq!(fs::read(path).unwrap(), b"keep this");
    }
}
