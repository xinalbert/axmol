//! Coordinate-free molecular records and derived 2D drawing positions.

use std::{fmt, path::Path, sync::Mutex};

use chematic_core::{BondOrder, Chirality, Molecule};
use chematic_inchi::rdkit_mol_from_inchi;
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
        if line.len() > 8192 {
            return Err(format.invalid(line_number, "record exceeds 8192 bytes"));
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
