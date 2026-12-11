//! Coordinate-free molecular records and derived 2D drawing positions.

use std::{fmt, path::Path, sync::Mutex};

use chematic_core::{BondOrder, Chirality, Molecule};
use chematic_inchi::{rdkit_mol_from_inchi, standard_inchi};
use chematic_smiles::{SmilesParseLimits, parse_with_limits};

use crate::{
    FileImportError,
    file::{check_cancelled, inner_extension, read_structure_bytes_bounded},
};

const FILE_BYTE_LIMIT: usize = 4 * 1024 * 1024;
/// Maximum number of molecular graph records in a file or desktop collection.
pub const GRAPH_RECORD_LIMIT: usize = 512;
/// Maximum total number of atoms in a file or desktop collection.
pub const GRAPH_TOTAL_ATOM_LIMIT: usize = 8192;
const SOURCE_BYTE_LIMIT: usize = 4096;
const LINE_BYTE_LIMIT: usize = 8192;
const ATOM_LIMIT: usize = 512;
const BOND_LIMIT: usize = 1024;

// GetStructFromINCHI uses mutable static state in the vendored IUPAC library.
static INCHI_DECODER: Mutex<()> = Mutex::new(());

const SMILES_LIMITS: SmilesParseLimits = SmilesParseLimits {
    max_input_bytes: SOURCE_BYTE_LIMIT,
    max_atoms: ATOM_LIMIT,
    max_bonds: BOND_LIMIT,
};

/// Line-oriented chemical formats imported without structure coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphFormat {
    Smiles,
    Inchi,
}

impl fmt::Display for GraphFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Smiles => "SMILES",
            Self::Inchi => "InChI",
        })
    }
}

impl GraphFormat {
    /// Recognizes the graph format by suffix, including gzip wrappers.
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = inner_extension(path)?;
        if ext.eq_ignore_ascii_case("smi") || ext.eq_ignore_ascii_case("smiles") {
            Some(Self::Smiles)
        } else if ext.eq_ignore_ascii_case("inchi") {
            Some(Self::Inchi)
        } else {
            None
        }
    }

    fn decode(self, source: &str) -> Result<Molecule, String> {
        match self {
            Self::Smiles => {
                parse_with_limits(source, &SMILES_LIMITS).map_err(|error| error.to_string())
            }
            Self::Inchi => decode_inchi(source),
        }
    }

    fn invalid(self, line: usize, reason: impl Into<String>) -> FileImportError {
        let reason = reason.into();
        match self {
            Self::Smiles => FileImportError::Smiles { line, reason },
            Self::Inchi => FileImportError::Inchi { line, reason },
        }
    }
}

/// One molecular graph and its derived 2D drawing positions.
#[derive(Debug, PartialEq)]
pub struct MolecularGraphRecord {
    pub format: GraphFormat,
    pub name: Option<String>,
    pub source: String,
    pub atoms: Vec<GraphAtom>,
    pub bonds: Vec<GraphBond>,
    /// Drawing positions in arbitrary Y-down units, indexed like the atom array.
    pub drawing_positions: Vec<[f64; 2]>,
}

/// Writes the original molecular identifiers in the requested format, converting
/// through the chemical graph for records of a different source format.
///
/// # Errors
///
/// Rejects invalid identifiers, incompatible output paths, conversion errors,
/// and invalid titles. Failure preserves the destination.
pub fn export_graph_file(
    records: &[MolecularGraphRecord],
    format: GraphFormat,
    path: impl AsRef<Path>,
) -> Result<usize, crate::StructureExportError> {
    use crate::export::{invalid, write_output};

    let path = path.as_ref();
    if GraphFormat::from_path(path) != Some(format) {
        return Err(invalid("expected a filename matching the graph format"));
    }
    if records.is_empty() || records.len() > GRAPH_RECORD_LIMIT {
        return Err(invalid("invalid molecular graph record count"));
    }
    let gzip = path
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("gz"));
    write_output(path, gzip, |writer| {
        let mut total_bytes = 0;
        let mut total_atoms = 0;
        for record in records {
            let molecule = record.decode_source()?;
            let identifier = record.convert_identifier(format, &molecule)?;
            let name = record.name.as_deref().unwrap_or("").trim();
            if name.contains(['\r', '\n', '\0'])
                || (format == GraphFormat::Smiles && name.trim_start().starts_with('|'))
            {
                return Err(invalid("invalid molecular identifier title"));
            }
            let line_bytes = identifier.len() + if name.is_empty() { 0 } else { name.len() + 1 };
            total_bytes += line_bytes + 1;
            total_atoms += molecule.atom_count();
            if identifier.len() > SOURCE_BYTE_LIMIT
                || line_bytes > LINE_BYTE_LIMIT
                || total_bytes > FILE_BYTE_LIMIT
                || total_atoms > GRAPH_TOTAL_ATOM_LIMIT
            {
                return Err(invalid(
                    "molecular identifier output exceeds its format limits",
                ));
            }
            if name.is_empty() {
                writeln!(writer, "{identifier}")?;
            } else {
                writeln!(writer, "{identifier}\t{name}")?;
            }
        }
        Ok(())
    })?;
    Ok(records.len())
}

impl MolecularGraphRecord {
    /// Returns an identifier derived from this record's original source string.
    /// Use the fields on the returned graph for in-memory analysis.
    ///
    /// # Errors
    ///
    /// Fails if the source cannot be decoded or represented in the target format.
    pub fn identifier(&self, format: GraphFormat) -> Result<String, crate::StructureExportError> {
        self.convert_identifier(format, &self.decode_source()?)
    }

    fn decode_source(&self) -> Result<Molecule, crate::StructureExportError> {
        use crate::export::invalid;

        if self.source.is_empty() || self.source.chars().any(char::is_whitespace) {
            return Err(invalid("expected one molecular identifier"));
        }
        let molecule = self.format.decode(&self.source).map_err(invalid)?;
        if molecule.atom_count() == 0
            || molecule.atom_count() > ATOM_LIMIT
            || molecule.bond_count() > BOND_LIMIT
        {
            return Err(invalid("invalid molecular graph size"));
        }
        Ok(molecule)
    }

    fn convert_identifier(
        &self,
        format: GraphFormat,
        molecule: &Molecule,
    ) -> Result<String, crate::StructureExportError> {
        use crate::export::invalid;

        if self.format == format {
            return Ok(self.source.clone());
        }
        match format {
            GraphFormat::Smiles => Ok(chematic_smiles::write(molecule)),
            GraphFormat::Inchi => {
                let _guard = INCHI_DECODER
                    .lock()
                    .map_err(|_| invalid("InChI library is unavailable"))?;
                standard_inchi(molecule).map_err(|error| invalid(error.to_string()))
            }
        }
    }

    /// Writes a V3000 MOL or SDF record with the derived 2D layout in angstroms
    /// as an XY depiction. Supports ordinary atoms, formal charges, isotopes
    /// and covalent single, double, triple and aromatic bonds.
    ///
    /// # Errors
    ///
    /// Rejects features that this 2D conversion cannot preserve, including
    /// stereo, atom maps, wildcard atoms, radicals and bracket hydrogen counts.
    pub fn export_mdl_depiction(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<usize, crate::StructureExportError> {
        use crate::export::invalid;

        let path = path.as_ref();
        let extension = inner_extension(path);
        let sdf = extension.is_some_and(|ext| ext.eq_ignore_ascii_case("sdf"));
        if !sdf && !extension.is_some_and(|ext| ext.eq_ignore_ascii_case("mol")) {
            return Err(invalid("expected .mol or .sdf (optional .gz)"));
        }
        let molecule = self.decode_source()?;
        let graph = prepare_record(
            self.format,
            &self.source,
            self.name.as_deref().unwrap_or(""),
            &molecule,
        )
        .map_err(invalid)?;
        if graph.atoms.iter().any(|atom| {
            atom.atomic_number == 0
                || atom.chirality.is_some()
                || atom.atom_map.is_some()
                || atom.hydrogen_count.is_some()
        }) || graph
            .bonds
            .iter()
            .any(|bond| bond.direction.is_some() || bond.order == GraphBondOrder::Quadruple)
        {
            return Err(invalid("graph contains unsupported 2D MDL features"));
        }
        export_graph_depiction(&graph, path)
    }
}

fn export_graph_depiction(
    graph: &MolecularGraphRecord,
    path: &Path,
) -> Result<usize, crate::StructureExportError> {
    use axmol_core::{
        AtomSpec, BondKind, BondSource, BondSpec, ChainSpec, CoordinateFrame, Element,
        FrameProperties, ResidueSpec, TopologyBuilder,
    };

    use crate::export::{invalid, structure_from_frames};
    use crate::{CoordinateDimension, ExportFrames, RecordMetadata, export_structure_frames};

    let mut builder = TopologyBuilder::new();
    let chain = builder
        .add_chain(ChainSpec::default())
        .map_err(|error| invalid(error.to_string()))?;
    let residue = builder
        .add_residue(ResidueSpec {
            chain,
            name: "LIG".into(),
            auth_sequence: None,
            label_sequence: None,
            insertion_code: None,
        })
        .map_err(|error| invalid(error.to_string()))?;
    let mut keys = Vec::with_capacity(graph.atoms.len());
    for (index, atom) in graph.atoms.iter().enumerate() {
        let element = Element::from_atomic_number(atom.atomic_number)
            .map_err(|error| invalid(error.to_string()))?;
        let mut spec = AtomSpec::new(format!("{}{index}", atom.symbol), element, residue);
        spec.formal_charge = Some(atom.formal_charge);
        keys.push(
            builder
                .add_atom(spec)
                .map_err(|error| invalid(error.to_string()))?,
        );
    }
    for bond in &graph.bonds {
        let order = match bond.order {
            GraphBondOrder::Single => axmol_core::BondOrder::Single,
            GraphBondOrder::Double => axmol_core::BondOrder::Double,
            GraphBondOrder::Triple => axmol_core::BondOrder::Triple,
            GraphBondOrder::Aromatic => axmol_core::BondOrder::Aromatic,
            GraphBondOrder::Quadruple => return Err(invalid("unsupported MDL bond order")),
        };
        let [atom_a, atom_b] = bond.atoms.map(|index| keys[index]);
        builder
            .add_bond(BondSpec {
                atom_a,
                atom_b,
                order,
                kind: BondKind::Covalent,
                source: BondSource::ExplicitFile,
            })
            .map_err(|error| invalid(error.to_string()))?;
    }
    let topology = builder
        .build()
        .map_err(|error| invalid(error.to_string()))?;
    let frame = CoordinateFrame::from_optional_positions(
        &topology,
        graph
            .drawing_positions
            .iter()
            .map(|&[x, y]| Some([x, y, 0.0]))
            .collect(),
        FrameProperties::empty(),
    )
    .map_err(|error| invalid(error.to_string()))?;
    let mut structure = structure_from_frames(&topology, &[frame])?;
    structure.record = Some(RecordMetadata {
        name: graph.name.clone().unwrap_or_else(|| "AXMol".into()),
        dimension: Some(CoordinateDimension::Two),
        properties: Vec::new(),
        atoms: graph
            .atoms
            .iter()
            .map(|atom| crate::AtomAnnotation {
                isotope: atom.isotope,
                ..Default::default()
            })
            .collect(),
        bonds: Vec::new(),
    });
    export_structure_frames(&structure, ExportFrames::All, None, path)
}

/// Properties of one atom in the parsed or reconstructed graph.
#[derive(Debug, PartialEq, Eq)]
pub struct GraphAtom {
    pub symbol: &'static str,
    pub atomic_number: u8,
    pub isotope: Option<u16>,
    pub formal_charge: i8,
    /// Encoded or reconstructed attached hydrogens, if known.
    pub hydrogen_count: Option<u8>,
    pub aromatic: bool,
    pub atom_map: Option<u16>,
    /// A SMILES-style parity token relative to the graph neighbor order.
    pub chirality: Option<String>,
}

/// Bond endpoints and the parsed or reconstructed bond order.
#[derive(Debug, PartialEq, Eq)]
pub struct GraphBond {
    pub atoms: [usize; 2],
    pub order: GraphBondOrder,
    /// SMILES-style double-bond direction and its starting atom, when available.
    pub direction: Option<(char, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphBondOrder {
    Single,
    Double,
    Triple,
    Quadruple,
    Aromatic,
}

/// Recognizes .smi and .smiles, including gzip wrappers and mixed-case suffixes.
pub fn is_smiles_path(path: &Path) -> bool {
    GraphFormat::from_path(path) == Some(GraphFormat::Smiles)
}

/// Loads a UTF-8 SMILES file with cancellation during decoding and between records.
///
/// # Errors
/// Returns I/O, compression, encoding, cancellation or line-specific SMILES errors.
pub fn import_smiles_file_cancellable(
    path: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<MolecularGraphRecord>, FileImportError> {
    import_graph_file_cancellable(path, GraphFormat::Smiles, cancelled)
}

/// Parses one SMILES and optional title per line, in source order.
///
/// # Errors
/// Returns a diagnostic for invalid, empty or oversized input.
pub fn import_smiles_text(input: &str) -> Result<Vec<MolecularGraphRecord>, FileImportError> {
    import_smiles_text_cancellable(input, &|| false)
}

/// Parses SMILES text and checks for cancellation before parsing and laying out each record.
///
/// # Errors
/// Returns the same errors as the non-cancellable entry point, or cancellation.
pub fn import_smiles_text_cancellable(
    input: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<MolecularGraphRecord>, FileImportError> {
    import_graph_text_cancellable(input, GraphFormat::Smiles, cancelled)
}

/// Loads a UTF-8 molecular graph file with cancellation during decoding and between records.
///
/// # Errors
/// Returns I/O, compression, encoding, cancellation or line-specific errors.
pub fn import_graph_file_cancellable(
    path: impl AsRef<Path>,
    format: GraphFormat,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<MolecularGraphRecord>, FileImportError> {
    let bytes = read_structure_bytes_bounded(path.as_ref(), FILE_BYTE_LIMIT, cancelled)?;
    let input = std::str::from_utf8(&bytes).map_err(FileImportError::InvalidText)?;
    import_graph_text_cancellable(input, format, cancelled)
}

/// Parses one molecular identifier and optional title per line, with cancellation.
///
/// # Errors
/// Returns cancellation or a diagnostic for invalid, empty or oversized input.
pub fn import_graph_text_cancellable(
    input: &str,
    format: GraphFormat,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<MolecularGraphRecord>, FileImportError> {
    check_cancelled(cancelled)?;
    if input.len() > FILE_BYTE_LIMIT {
        return Err(FileImportError::TooLarge {
            limit: FILE_BYTE_LIMIT,
        });
    }
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut records = Vec::new();
    let mut atom_count = 0;
    for (index, line) in input.lines().enumerate() {
        check_cancelled(cancelled)?;
        let line_number = index + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if records.len() == GRAPH_RECORD_LIMIT {
            return Err(format.invalid(line_number, "record limit exceeded"));
        }
        if line.len() > LINE_BYTE_LIMIT {
            return Err(format.invalid(
                line_number,
                format!("record exceeds {LINE_BYTE_LIMIT} bytes"),
            ));
        }
        let (source, title) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(source, title)| (source, title.trim()));
        if format == GraphFormat::Smiles
            && (source.contains(['>', '<', '|']) || title.starts_with('|'))
        {
            return Err(format.invalid(line_number, "expected molecular SMILES"));
        }
        let molecule = format
            .decode(source)
            .map_err(|reason| format.invalid(line_number, reason))?;
        if molecule.atom_count() == 0 {
            return Err(format.invalid(line_number, "empty molecular graph"));
        }
        if molecule.atom_count() > ATOM_LIMIT || molecule.bond_count() > BOND_LIMIT {
            return Err(format.invalid(
                line_number,
                format!("graph exceeds {ATOM_LIMIT} atoms or {BOND_LIMIT} bonds"),
            ));
        }
        atom_count += molecule.atom_count();
        if atom_count > GRAPH_TOTAL_ATOM_LIMIT {
            return Err(format.invalid(line_number, "total atom limit exceeded"));
        }
        check_cancelled(cancelled)?;
        records.push(
            prepare_record(format, source, title, &molecule)
                .map_err(|reason| format.invalid(line_number, reason))?,
        );
    }
    check_cancelled(cancelled)?;
    if records.is_empty() {
        return Err(format.invalid(1, format!("no {format} records")));
    }
    Ok(records)
}

fn prepare_record(
    format: GraphFormat,
    source: &str,
    title: &str,
    molecule: &Molecule,
) -> Result<MolecularGraphRecord, &'static str> {
    let atoms = molecule
        .atoms()
        .map(|(index, atom)| {
            let chirality = if molecule.is_allene_stereo(index) {
                Some(if atom.chirality == Chirality::Clockwise {
                    "@AL2".into()
                } else {
                    "@AL1".into()
                })
            } else {
                (atom.chirality != Chirality::None).then(|| atom.chirality.smiles_token())
            };
            GraphAtom {
                symbol: if atom.wildcard {
                    "*"
                } else {
                    atom.element.symbol()
                },
                atomic_number: if atom.wildcard {
                    0
                } else {
                    atom.element.atomic_number()
                },
                isotope: atom.isotope,
                formal_charge: atom.charge,
                hydrogen_count: atom.hydrogen_count,
                aromatic: atom.aromatic,
                atom_map: atom.atom_map,
                chirality,
            }
        })
        .collect();
    let bonds = molecule
        .bonds()
        .map(|(index, bond)| {
            let order = match bond.order {
                BondOrder::Single | BondOrder::Up | BondOrder::Down => GraphBondOrder::Single,
                BondOrder::Double => GraphBondOrder::Double,
                BondOrder::Triple => GraphBondOrder::Triple,
                BondOrder::Quadruple => GraphBondOrder::Quadruple,
                BondOrder::Aromatic => GraphBondOrder::Aromatic,
                _ => return Err("unsupported molecular bond type"),
            };
            let direction =
                chematic_core::ez_markers::raw_direction(molecule, index).map(|(order, anchor)| {
                    (
                        if order == BondOrder::Up { '/' } else { '\\' },
                        anchor.0 as usize,
                    )
                });
            Ok(GraphBond {
                atoms: [bond.atom1.0 as usize, bond.atom2.0 as usize],
                order,
                direction,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let layout = chematic_depict::compute_layout(molecule);
    let drawing_positions: Vec<_> = molecule
        .atoms()
        .map(|(index, _)| {
            let point = layout.get(index);
            [point.x, point.y]
        })
        .collect();
    if drawing_positions
        .iter()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err("could not lay out the molecular graph");
    }
    Ok(MolecularGraphRecord {
        format,
        name: (!title.is_empty()).then(|| title.to_owned()),
        source: source.into(),
        atoms,
        bonds,
        drawing_positions,
    })
}

fn decode_inchi(source: &str) -> Result<Molecule, String> {
    let value = source
        .strip_prefix("InChI=1S/")
        .or_else(|| source.strip_prefix("InChI=1/"))
        .filter(|value| !value.is_empty())
        .ok_or("expected InChI=1S/ or InChI=1/ followed by a molecular identifier")?;
    if source.len() > SOURCE_BYTE_LIMIT {
        return Err(format!("identifier exceeds {SOURCE_BYTE_LIMIT} bytes"));
    }
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/.,;*+-()?!".contains(&byte))
    {
        return Err("invalid character in InChI identifier".into());
    }
    if value.split('/').any(|layer| layer.starts_with('z')) {
        return Err("InChI polymer extensions are unsupported".into());
    }
    let _guard = INCHI_DECODER
        .lock()
        .map_err(|_| "InChI decoder is unavailable")?;
    rdkit_mol_from_inchi(source).map_err(|error| error.to_string())
}
