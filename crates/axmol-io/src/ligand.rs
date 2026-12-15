use std::{collections::HashMap, error::Error, fmt};

use axmol_core::{
    AtomKey, AtomMask, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec,
    CoordinateFrame, Element, FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder,
};

use crate::{
    ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportProvenance, ImportedStructure,
};

pub(super) mod cml;
pub(super) mod maestro;
pub(super) mod mdl;
pub(super) mod mol2;
pub(super) mod molecular_graph;
pub(super) mod repair;
pub(super) mod xyz;

/// Coordinate dimension supplied by a molecular record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateDimension {
    Two,
    Three,
}

/// Source of a file-supplied partial charge. The force field may be unspecified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartialChargeSource {
    /// Charge stored by the PDBQT source.
    Pdbqt,
    /// Charge stored by the PQR source.
    Pqr,
    /// Charge decoded from an AMBER topology.
    AmberTopology,
    /// Charge stored by a CHARMM PSF.
    CharmmTopology,
    /// GROMACS TPR A-state atomic partial charge in elementary charge units.
    Tpr,
    /// Maestro primary per-atom partial charge in elementary charge units.
    Maestro,
}

/// Optional fields from a molecular record, indexed by topology atom order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AtomAnnotation {
    /// Partial charge in elementary-charge units. Formal charge belongs to the topology.
    pub partial_charge: Option<f64>,
    /// File format supplying the charge when tracked by the importer.
    pub partial_charge_source: Option<PartialChargeSource>,
    /// Source-supplied atom radius in angstroms.
    pub radius_angstrom: Option<f64>,
    /// Source atom type, such as Tripos `C.ar`.
    pub source_type: Option<String>,
    /// MDL atom parity (V2000) or atom CFG (V3000), in the source convention.
    pub stereo_code: Option<u8>,
    /// Explicit isotope mass number, if supplied as an absolute value.
    pub isotope: Option<u16>,
}

/// Optional fields from a molecular record, indexed by topology bond order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BondAnnotation {
    /// Source bond type before normalization.
    pub source_type: String,
    /// MDL directional stereo code, relative to the topology bond's ordered endpoints.
    pub stereo_code: Option<u8>,
}

/// Source details associated with an independent molecular record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordMetadata {
    pub name: String,
    pub dimension: Option<CoordinateDimension>,
    /// Source record properties in file order, including duplicate names and multiline values.
    pub properties: Vec<(String, String)>,
    pub atoms: Vec<AtomAnnotation>,
    pub bonds: Vec<BondAnnotation>,
}

/// A molecular-record error at a one-based source line.
#[derive(Debug)]
pub struct LigandImportError {
    format: ImportFormat,
    line: usize,
    message: String,
    pub(crate) cancelled: bool,
}

impl fmt::Display for LigandImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} line {}: {}", self.format, self.line, self.message)
    }
}

impl Error for LigandImportError {}

type Result<T> = std::result::Result<T, LigandImportError>;
type Line<'a> = (usize, &'a str);

struct Atom {
    line: usize,
    id: u32,
    source_id: Option<String>,
    name: String,
    element: Element,
    position: [f64; 3],
    formal_charge: Option<i8>,
    residue: Option<(u32, String)>,
    annotation: AtomAnnotation,
}

struct Bond {
    line: usize,
    first: u32,
    second: u32,
    order: BondOrder,
    annotation: BondAnnotation,
}

struct Record {
    format: ImportFormat,
    line: usize,
    name: String,
    dimension: Option<CoordinateDimension>,
    mdl: Option<mdl::MdlMetadata>,
    mol2_molecule_type: Option<String>,
    properties: Vec<(String, String)>,
    atoms: Vec<Atom>,
    bonds: Vec<Bond>,
}

impl Record {
    fn new(format: ImportFormat, line: usize, name: &str) -> Self {
        Self {
            format,
            line,
            name: name.trim().to_owned(),
            dimension: None,
            mdl: None,
            mol2_molecule_type: None,
            properties: Vec::new(),
            atoms: Vec::new(),
            bonds: Vec::new(),
        }
    }

    fn normalize(self) -> Result<ImportedStructure> {
        self.normalize_cancellable(&|| false)
    }

    fn normalize_cancellable(self, cancelled: &impl Fn() -> bool) -> Result<ImportedStructure> {
        let Self {
            format,
            line,
            name,
            dimension,
            mdl,
            mol2_molecule_type,
            properties,
            atoms,
            bonds,
        } = self;
        if atoms.is_empty() {
            return Err(fail(format, line, "record has no atoms"));
        }
        let mut builder = TopologyBuilder::new();
        let chain = builder
            .add_chain(ChainSpec::default())
            .map_err(|error| fail(format, line, error))?;
        let mut residues = HashMap::new();
        let mut keys = HashMap::new();
        let mut positions = Vec::with_capacity(atoms.len());
        let mut atom_annotations = Vec::with_capacity(atoms.len());
        for (index, mut atom) in atoms.into_iter().enumerate() {
            check_cancelled(cancelled, index, format, atom.line)?;
            if keys.contains_key(&atom.id) {
                return Err(fail(
                    format,
                    atom.line,
                    format!("duplicate atom id {}", atom.id),
                ));
            }
            let (id, label) = atom.residue.take().unwrap_or_else(|| (0, "LIG".to_owned()));
            let residue = match residues.entry(id) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    let (existing, key) = entry.get();
                    if *existing != label {
                        return Err(fail(
                            format,
                            atom.line,
                            format!("conflicting names for substructure {id}"),
                        ));
                    }
                    *key
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let key = builder
                        .add_residue(ResidueSpec {
                            chain,
                            name: label.clone(),
                            auth_sequence: (id != 0).then(|| ResidueNumber::new(id.to_string())),
                            label_sequence: None,
                            insertion_code: None,
                        })
                        .map_err(|error| fail(format, atom.line, error))?;
                    entry.insert((label, key));
                    key
                }
            };
            let mut spec = AtomSpec::new(atom.name, atom.element, residue);
            spec.formal_charge = atom.formal_charge;
            spec.source_ids.file_atom_id =
                Some(atom.source_id.unwrap_or_else(|| atom.id.to_string()));
            let key = builder
                .add_atom(spec)
                .map_err(|error| fail(format, atom.line, error))?;
            keys.insert(atom.id, key);
            positions.push(atom.position);
            atom_annotations.push(atom.annotation);
        }
        let bond_annotations = normalize_bonds(format, &mut builder, &keys, bonds, cancelled)?;
        let topology = builder.build().map_err(|error| fail(format, line, error))?;
        let present = AtomMask::all(positions.len());
        let frame = CoordinateFrame::new(&topology, positions, present, FrameProperties::default())
            .map_err(|error| fail(format, line, error))?;
        let mut structure = ImportedStructure::new(
            topology,
            vec![frame],
            ImportProvenance::new(format, vec![None]),
        );
        structure.mdl = mdl;
        structure.mol2_molecule_type = mol2_molecule_type;
        structure.record = Some(RecordMetadata {
            name,
            dimension,
            properties,
            atoms: atom_annotations,
            bonds: bond_annotations,
        });
        Ok(structure)
    }
}

fn normalize_bonds(
    format: ImportFormat,
    builder: &mut TopologyBuilder,
    keys: &HashMap<u32, AtomKey>,
    bonds: Vec<Bond>,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<BondAnnotation>> {
    let mut annotations = Vec::with_capacity(bonds.len());
    for (index, bond) in bonds.into_iter().enumerate() {
        check_cancelled(cancelled, index, format, bond.line)?;
        let endpoint = |id| {
            keys.get(&id).copied().ok_or_else(|| {
                fail(
                    format,
                    bond.line,
                    format!("bond references unknown atom id {id}"),
                )
            })
        };
        builder
            .add_bond(BondSpec {
                atom_a: endpoint(bond.first)?,
                atom_b: endpoint(bond.second)?,
                kind: BondKind::Covalent,
                order: bond.order,
                source: BondSource::ExplicitFile,
            })
            .map_err(|error| fail(format, bond.line, error))?;
        annotations.push(bond.annotation);
    }
    Ok(annotations)
}

fn fail(format: ImportFormat, line: usize, message: impl fmt::Display) -> LigandImportError {
    LigandImportError {
        format,
        line,
        message: message.to_string(),
        cancelled: false,
    }
}

fn check_cancelled(
    cancelled: &impl Fn() -> bool,
    index: usize,
    format: ImportFormat,
    line: usize,
) -> Result<()> {
    if index % 1024 == 0 && cancelled() {
        Err(LigandImportError {
            cancelled: true,
            ..fail(format, line, "import cancelled")
        })
    } else {
        Ok(())
    }
}

fn parse<T: std::str::FromStr>(
    format: ImportFormat,
    line: usize,
    value: &str,
    field: &str,
) -> Result<T> {
    value
        .trim()
        .parse()
        .map_err(|_| fail(format, line, format!("invalid {field}: {value:?}")))
}

fn position(format: ImportFormat, line: usize, fields: [&str; 3]) -> Result<[f64; 3]> {
    let xyz = [
        parse(format, line, fields[0], "X coordinate")?,
        parse(format, line, fields[1], "Y coordinate")?,
        parse(format, line, fields[2], "Z coordinate")?,
    ];
    if !xyz.iter().all(|coordinate: &f64| coordinate.is_finite()) {
        return Err(fail(format, line, "coordinates must be finite"));
    }
    Ok(xyz)
}

fn element(symbol: &str, line: usize, diagnostics: &mut Vec<ImportDiagnostic>) -> Element {
    if let Some(element) = Element::from_symbol(symbol) {
        element
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnknownElement,
            line,
            format!("unresolved element {symbol:?}"),
        ));
        Element::UNKNOWN
    }
}

fn unsupported(diagnostics: &mut Vec<ImportDiagnostic>, line: usize, field: &str) {
    diagnostics.push(ImportDiagnostic::warning(
        ImportDiagnosticCode::UnsupportedFeature,
        line,
        format!("unsupported field or feature {field}"),
    ));
}
