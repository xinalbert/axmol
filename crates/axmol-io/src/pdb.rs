//! PDB fixed-column reader and normalization adapter.

mod assembly;
pub(crate) mod variants;

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    io::Read,
};

use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainKey, ChainSpec,
    CoordinateFrame, CoordinateFrameError, Element, ResidueKey, ResidueNumber, ResidueSpec,
    SourceAtomIdentifiers, Topology, TopologyBuildError, TopologyBuilder, UnitCell,
};

use crate::SecondaryStructureKind;
use crate::secondary_structure::{self, Annotation, Endpoint};
use crate::{
    ChainSequence, ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportProvenance,
    ImportResult, ImportedStructure,
};

/// Imports PDB text from a byte reader.
/// At most [`crate::TEXT_BYTE_LIMIT`] bytes of text are accepted.
///
/// # Errors
///
/// Returns [`PdbImportError`] if input cannot be read, a required PDB field is
/// invalid, or the normalized topology/frame cannot be constructed safely.
pub fn import_pdb_reader(reader: impl Read) -> Result<ImportResult, PdbImportError> {
    let text = crate::file::read_text(reader, crate::TEXT_BYTE_LIMIT)
        .map_err(|source| PdbImportError::Read { source })?;
    import_pdb_text(&text)
}

/// Imports PDB fixed-column text into normalized `AXMol` structures.
///
/// Supports ATOM/HETATM, MODEL/ENDMDL, CRYST1, CONECT, TER, HELIX, SHEET and SEQRES.
/// Retains source numbering, insertion code, altloc, occupancy, B-factor and
/// explicit connection provenance.
///
/// # Errors
///
/// Returns [`PdbImportError`] for missing required atom data, malformed
/// coordinates, or a core invariant
/// failure while normalizing the parsed source.
pub fn import_pdb_text(text: &str) -> Result<ImportResult, PdbImportError> {
    import_cancellable(text, &|| false)
}

pub(crate) fn import_cancellable(
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, PdbImportError> {
    let mut diagnostics = Vec::new();
    let parsed = parse_document(text, &mut diagnostics, cancelled)?;
    let mut groups: Vec<ModelGroup> = Vec::new();

    for mut model in parsed.models {
        if cancelled() {
            return Err(PdbImportError::Cancelled);
        }
        if model.rows.is_empty() {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::EmptyModel,
                model.first_line,
                "model contains no ATOM or HETATM records and was ignored",
            ));
            continue;
        }
        distinguish_repeated_labels(&mut model, &mut diagnostics);

        if let Some(group) = groups.iter_mut().find(|group| group.accepts(&model)) {
            group.push_frame(&model, parsed.unit_cell)?;
            continue;
        }

        if !groups.is_empty() {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::ModelTopologySplit,
                model.first_line,
                "model atom identities differ from prior structures; imported as a separate topology",
            ));
        }
        groups.push(ModelGroup::new(
            &model,
            &parsed.connections,
            parsed.unit_cell,
            &mut diagnostics,
            cancelled,
        )?);
    }

    if groups.is_empty() {
        return Err(PdbImportError::EmptyStructure);
    }

    let sequences: std::sync::Arc<[_]> = parsed.sequences.into();
    let assemblies = std::sync::Arc::new(parsed.assemblies);
    let structures = groups
        .into_iter()
        .map(|group| {
            let mut structure =
                group.into_structure(ImportFormat::Pdb, &parsed.annotations, &mut diagnostics);
            structure.declared_sequences = sequences.clone();
            structure.assemblies = assemblies.clone();
            structure
        })
        .collect();
    Ok(ImportResult::new(structures, diagnostics))
}

/// Failure while reading or normalizing PDB source text.
#[derive(Debug)]
pub enum PdbImportError {
    /// The caller cancelled the import.
    Cancelled,
    /// The source reader did not provide all input text.
    Read {
        /// Underlying reader failure.
        source: std::io::Error,
    },
    /// A required PDB text field was blank.
    MissingRequiredField {
        /// One-based source line.
        line: usize,
        /// Field required by this adapter.
        field: &'static str,
    },
    /// A required PDB numeric field was malformed or non-finite.
    InvalidRequiredNumber {
        /// One-based source line.
        line: usize,
        /// Field required by this adapter.
        field: &'static str,
        /// Original trimmed value.
        value: String,
    },
    /// One model repeats the same atom identity, making correspondence ambiguous.
    DuplicateAtomIdentity {
        /// One-based source line of the repeated atom.
        line: usize,
        /// Source MODEL number, when supplied.
        model_number: Option<i32>,
    },
    /// A model accepted for a topology group did not map to one of its atom slots.
    ModelIdentityMismatch {
        /// One-based source line of the unmatched atom.
        line: usize,
        /// Source MODEL number, when supplied.
        model_number: Option<i32>,
    },
    /// The input did not yield any atom-bearing model.
    EmptyStructure,
    /// A normalized topology invariant could not be satisfied.
    Topology {
        /// Underlying core construction failure.
        source: TopologyBuildError,
    },
    /// A normalized coordinate-frame invariant could not be satisfied.
    CoordinateFrame {
        /// Source MODEL number, when supplied.
        model_number: Option<i32>,
        /// Underlying core construction failure.
        source: CoordinateFrameError,
    },
}

impl fmt::Display for PdbImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("PDB import cancelled"),
            Self::Read { source } => write!(formatter, "could not read PDB source: {source}"),
            Self::MissingRequiredField { line, field } => {
                write!(formatter, "PDB line {line} is missing required {field}")
            }
            Self::InvalidRequiredNumber { line, field, value } => {
                write!(formatter, "PDB line {line} has invalid {field}: {value:?}")
            }
            Self::DuplicateAtomIdentity { line, model_number } => {
                write!(
                    formatter,
                    "PDB line {line} repeats an atom label without distinct atom serials"
                )?;
                if let Some(model_number) = model_number {
                    write!(formatter, " in MODEL {model_number}")?;
                }
                Ok(())
            }
            Self::ModelIdentityMismatch { line, model_number } => {
                write!(
                    formatter,
                    "PDB line {line} does not match its topology atom identity"
                )?;
                if let Some(model_number) = model_number {
                    write!(formatter, " in MODEL {model_number}")?;
                }
                Ok(())
            }
            Self::EmptyStructure => formatter.write_str("PDB input contains no atom-bearing model"),
            Self::Topology { source } => {
                write!(formatter, "could not normalize PDB topology: {source}")
            }
            Self::CoordinateFrame {
                model_number,
                source,
            } => {
                write!(formatter, "could not normalize PDB coordinate frame")?;
                if let Some(model_number) = model_number {
                    write!(formatter, " for MODEL {model_number}")?;
                }
                write!(formatter, ": {source}")
            }
        }
    }
}

impl Error for PdbImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source } => Some(source),
            Self::Topology { source } => Some(source),
            Self::CoordinateFrame { source, .. } => Some(source),
            Self::Cancelled
            | Self::MissingRequiredField { .. }
            | Self::InvalidRequiredNumber { .. }
            | Self::DuplicateAtomIdentity { .. }
            | Self::ModelIdentityMismatch { .. }
            | Self::EmptyStructure => None,
        }
    }
}

#[derive(Debug)]
struct ParsedDocument {
    models: Vec<PdbModel>,
    connections: Vec<PdbConnection>,
    unit_cell: Option<UnitCell>,
    annotations: Vec<Annotation>,
    sequences: Vec<ChainSequence>,
    assemblies: crate::assembly::Assemblies,
}

#[derive(Debug)]
struct PdbModel {
    number: Option<i32>,
    explicit: bool,
    first_line: usize,
    rows: Vec<PdbAtom>,
    terminations: Vec<usize>,
}

impl PdbModel {
    fn implicit(first_line: usize) -> Self {
        Self {
            number: None,
            explicit: false,
            first_line,
            rows: Vec::new(),
            terminations: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PdbAtomRecord {
    Atom,
    Hetatm,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PdbResidueIdentity {
    chain: String,
    name: String,
    author_sequence: String,
    insertion_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PdbAtomIdentity {
    record: PdbAtomRecord,
    residue: PdbResidueIdentity,
    name: String,
    alternate_location: Option<String>,
    record_row: Option<RowIdentity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum RowIdentity {
    Serial(i32),
    // Source lines are unique across MODEL blocks, preventing ambiguous frame merges.
    Line(usize),
}

#[derive(Debug)]
struct PdbAtom {
    line: usize,
    identity: PdbAtomIdentity,
    serial: Option<i32>,
    element: Element,
    formal_charge: Option<i8>,
    position: [f64; 3],
    occupancy: Option<f32>,
    b_factor: Option<f32>,
}

#[derive(Debug, Clone)]
struct PdbConnection {
    line: usize,
    source_serial: i32,
    target_serials: Vec<i32>,
}

#[derive(Debug)]
struct ModelGroup {
    topology: Topology,
    identity_slots: HashMap<PdbAtomIdentity, usize>,
    frames: Vec<CoordinateFrame>,
    model_numbers: Vec<Option<i32>>,
    chain_terminations: Vec<Vec<ResidueKey>>,
}

impl ModelGroup {
    fn new(
        model: &PdbModel,
        connections: &[PdbConnection],
        unit_cell: Option<UnitCell>,
        diagnostics: &mut Vec<ImportDiagnostic>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, PdbImportError> {
        let (topology, identity_slots) =
            build_topology(model, connections, diagnostics, cancelled)?;
        let frame = build_frame(&topology, &identity_slots, model, unit_cell)?;
        let terminations = chain_terminations(&topology, &identity_slots, model);
        Ok(Self {
            topology,
            identity_slots,
            frames: vec![frame],
            model_numbers: vec![model.number],
            chain_terminations: vec![terminations],
        })
    }

    fn accepts(&self, model: &PdbModel) -> bool {
        crate::model_frame::matches_slots(
            &self.identity_slots,
            model.rows.iter().map(|row| &row.identity),
        )
    }

    fn push_frame(
        &mut self,
        model: &PdbModel,
        unit_cell: Option<UnitCell>,
    ) -> Result<(), PdbImportError> {
        let frame = build_frame(&self.topology, &self.identity_slots, model, unit_cell)?;
        self.frames.push(frame);
        self.model_numbers.push(model.number);
        self.chain_terminations.push(chain_terminations(
            &self.topology,
            &self.identity_slots,
            model,
        ));
        Ok(())
    }

    fn into_structure(
        self,
        format: ImportFormat,
        annotations: &[Annotation],
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) -> ImportedStructure {
        let secondary_structure =
            secondary_structure::resolve(&self.topology, annotations, diagnostics);
        let mut structure = ImportedStructure::new(
            self.topology,
            self.frames,
            ImportProvenance::new(format, self.model_numbers),
        );
        structure.secondary_structure = secondary_structure;
        structure.chain_terminations = self.chain_terminations;
        structure.coordinate_records =
            vec![crate::CoordinateRecord::Other; self.identity_slots.len()];
        for (identity, slot) in self.identity_slots {
            structure.coordinate_records[slot] = match identity.record {
                PdbAtomRecord::Atom => crate::CoordinateRecord::Atom,
                PdbAtomRecord::Hetatm => crate::CoordinateRecord::Hetatm,
            };
        }
        structure
    }
}

fn chain_terminations(
    topology: &Topology,
    slots: &HashMap<PdbAtomIdentity, usize>,
    model: &PdbModel,
) -> Vec<ResidueKey> {
    model
        .terminations
        .iter()
        .map(|&row| topology.atoms()[slots[&model.rows[row].identity]].residue())
        .collect()
}

fn parse_document(
    text: &str,
    diagnostics: &mut Vec<ImportDiagnostic>,
    cancelled: &impl Fn() -> bool,
) -> Result<ParsedDocument, PdbImportError> {
    let mut models = Vec::new();
    let mut current_model = PdbModel::implicit(1);
    let mut connections = Vec::new();
    let mut unit_cell = None;
    let mut annotations = Vec::new();
    let mut sequence_lines = Vec::new();
    let mut remarks = Vec::new();

    for (zero_based_line, line) in text.lines().enumerate() {
        if zero_based_line % 4096 == 0 && cancelled() {
            return Err(PdbImportError::Cancelled);
        }
        let line_number = zero_based_line + 1;
        match fixed_field(line, 0, 6).trim() {
            "ATOM" | "HETATM" => {
                let record = if fixed_field(line, 0, 6).trim() == "ATOM" {
                    PdbAtomRecord::Atom
                } else {
                    PdbAtomRecord::Hetatm
                };
                current_model
                    .rows
                    .push(parse_atom_record(record, line_number, line, diagnostics)?);
            }
            "MODEL" => {
                flush_model(&mut models, &mut current_model, diagnostics);
                let number =
                    parse_optional_i32(line, 10, 14, line_number, "MODEL number", diagnostics);
                if fixed_field(line, 10, 14).trim().is_empty() {
                    diagnostics.push(ImportDiagnostic::warning(
                        ImportDiagnosticCode::InvalidModelNumber,
                        line_number,
                        "MODEL record has no numeric model number; retained as an unnamed model",
                    ));
                }
                current_model = PdbModel {
                    number,
                    explicit: true,
                    first_line: line_number,
                    rows: Vec::new(),
                    terminations: Vec::new(),
                };
            }
            "ENDMDL" => {
                flush_model(&mut models, &mut current_model, diagnostics);
                current_model = PdbModel::implicit(line_number + 1);
            }
            "CRYST1" => {
                if unit_cell.is_some() {
                    diagnostics.push(ImportDiagnostic::warning(
                        ImportDiagnosticCode::DuplicateUnitCell,
                        line_number,
                        "later CRYST1 record was ignored; the first valid unit cell is retained",
                    ));
                } else if let Some(cell) = parse_unit_cell(line, line_number, diagnostics) {
                    unit_cell = Some(cell);
                }
            }
            "CONECT" => {
                if let Some(connection) = parse_connection(line, line_number, diagnostics) {
                    connections.push(connection);
                }
            }
            "TER" => {
                if let Some(row) = current_model.rows.len().checked_sub(1)
                    && current_model.terminations.last() != Some(&row)
                {
                    current_model.terminations.push(row);
                }
            }
            "HELIX" => annotations.push(parse_annotation(
                line,
                line_number,
                SecondaryStructureKind::Helix,
                [19, 31],
                2,
            )),
            "SHEET" => annotations.push(parse_annotation(
                line,
                line_number,
                SecondaryStructureKind::Strand,
                [21, 32],
                1,
            )),
            "SEQRES" => sequence_lines.push((line_number, line)),
            "REMARK" if fixed_field(line, 7, 10) == "350" => {
                remarks.push((line_number, line.get(10..).unwrap_or("").trim()));
            }
            "END" => break,
            _ => {}
        }
    }
    flush_model(&mut models, &mut current_model, diagnostics);

    Ok(ParsedDocument {
        models,
        connections,
        unit_cell,
        annotations,
        sequences: parse_seqres(sequence_lines, diagnostics),
        assemblies: assembly::read(remarks, diagnostics),
    })
}

fn parse_seqres(
    lines: Vec<(usize, &str)>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Vec<ChainSequence> {
    use std::collections::BTreeMap;

    let mut chains = BTreeMap::<_, (usize, usize, Vec<_>)>::new();
    for (line_number, line) in lines {
        let chain = fixed_field(line, 11, 12).trim();
        let entry = chains.entry(chain).or_insert((line_number, 0, Vec::new()));
        let row = fixed_field(line, 7, 10).trim().parse::<usize>();
        let count = fixed_field(line, 13, 17).trim().parse::<usize>();
        if let (Ok(row), Ok(count)) = (row, count) {
            let names = fixed_field(line, 19, 70).split_ascii_whitespace();
            entry.1 = if entry.1 == 0 || entry.1 == count {
                count
            } else {
                usize::MAX
            };
            entry
                .2
                .push((row, names.map(str::to_owned).collect::<Vec<_>>()));
        } else {
            entry.1 = usize::MAX;
        }
    }
    chains
        .into_iter()
        .filter_map(|(chain, (line, count, mut rows))| {
            rows.sort_by_key(|(row, _)| *row);
            let consecutive = rows.iter().enumerate().all(|(index, (row, names))| {
                *row == index + 1 && !names.is_empty() && names.len() <= 13
            });
            let monomers: Vec<_> = rows
                .into_iter()
                .flat_map(|(_, names)| names.into_iter().map(|name| vec![name]))
                .collect();
            if !consecutive || monomers.is_empty() || monomers.len() != count {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::InvalidOptionalField,
                    line,
                    format!("invalid SEQRES rows or residue count for chain {chain:?}"),
                ));
                return None;
            }
            Some(ChainSequence {
                author_chain: (!chain.is_empty()).then(|| chain.into()),
                label_chain: None,
                monomers: monomers.into(),
            })
        })
        .collect()
}

fn parse_annotation(
    line: &str,
    line_number: usize,
    kind: SecondaryStructureKind,
    starts: [usize; 2],
    sequence_offset: usize,
) -> Annotation {
    let author = Some(starts.map(|chain| {
        let seq = chain + sequence_offset;
        Endpoint {
            chain: fixed_field(line, chain, chain + 1).trim().to_owned(),
            sequence: fixed_field(line, seq, seq + 4).trim().to_owned(),
            insertion: optional_code(fixed_field(line, seq + 4, seq + 5)),
        }
    }));
    Annotation {
        kind,
        line: line_number,
        label: None,
        author,
    }
}

fn flush_model(
    models: &mut Vec<PdbModel>,
    current_model: &mut PdbModel,
    diagnostics: &mut Vec<ImportDiagnostic>,
) {
    let replacement = PdbModel::implicit(current_model.first_line);
    let model = std::mem::replace(current_model, replacement);
    if model.rows.is_empty() {
        if model.explicit {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::EmptyModel,
                model.first_line,
                "MODEL/ENDMDL block contains no ATOM or HETATM records",
            ));
        }
    } else {
        models.push(model);
    }
}

fn parse_atom_record(
    record: PdbAtomRecord,
    line_number: usize,
    line: &str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<PdbAtom, PdbImportError> {
    let mut atom = parse_fixed_atom(record, line_number, line, diagnostics)?;
    atom.element = parse_element(line, line_number, diagnostics);
    atom.formal_charge = parse_formal_charge(line, line_number, diagnostics);
    Ok(atom)
}

fn parse_fixed_atom(
    record: PdbAtomRecord,
    line_number: usize,
    line: &str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<PdbAtom, PdbImportError> {
    let name = required_text(line, 12, 16, line_number, "atom name")?;
    let residue_name = required_text(line, 17, 20, line_number, "residue name")?;
    let chain = fixed_field(line, 21, 22).trim().to_owned();
    let author_sequence = fixed_field(line, 22, 26).trim().to_owned();
    let insertion_code = optional_code(fixed_field(line, 26, 27));
    let alternate_location = optional_code(fixed_field(line, 16, 17));
    let serial = parse_optional_i32(line, 6, 11, line_number, "atom serial", diagnostics);
    if serial.is_none() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingSourceIdentifier,
            line_number,
            "atom has no usable PDB serial; CONECT cannot refer to it",
        ));
    }

    let position = [
        required_f64(line, 30, 38, line_number, "x coordinate")?,
        required_f64(line, 38, 46, line_number, "y coordinate")?,
        required_f64(line, 46, 54, line_number, "z coordinate")?,
    ];
    let occupancy = parse_optional_f32(line, 54, 60, line_number, "occupancy", diagnostics);
    let b_factor = parse_optional_f32(line, 60, 66, line_number, "B-factor", diagnostics);
    Ok(PdbAtom {
        line: line_number,
        identity: PdbAtomIdentity {
            record,
            residue: PdbResidueIdentity {
                chain,
                name: residue_name,
                author_sequence,
                insertion_code,
            },
            name,
            alternate_location,
            record_row: None,
        },
        serial,
        element: Element::UNKNOWN,
        formal_charge: None,
        position,
        occupancy,
        b_factor,
    })
}

fn parse_connection(
    line: &str,
    line_number: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<PdbConnection> {
    let source_serial = parse_optional_i32(
        line,
        6,
        11,
        line_number,
        "CONECT source serial",
        diagnostics,
    )?;
    let mut target_serials = Vec::new();
    for start in (11..line.len()).step_by(5) {
        let end = start.saturating_add(5);
        if let Some(serial) = parse_optional_i32(
            line,
            start,
            end,
            line_number,
            "CONECT target serial",
            diagnostics,
        ) {
            target_serials.push(serial);
        }
    }
    if target_serials.is_empty() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnresolvedConnection,
            line_number,
            "CONECT record has no usable target serial",
        ));
    }
    Some(PdbConnection {
        line: line_number,
        source_serial,
        target_serials,
    })
}

fn parse_unit_cell(
    line: &str,
    line_number: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<UnitCell> {
    let fields = [
        (6, 15, "a"),
        (15, 24, "b"),
        (24, 33, "c"),
        (33, 40, "alpha"),
        (40, 47, "beta"),
        (47, 54, "gamma"),
    ];
    let mut values = [0.0; 6];
    for (index, (start, end, name)) in fields.into_iter().enumerate() {
        let text = fixed_field(line, start, end).trim();
        let Ok(value) = text.parse::<f64>() else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidUnitCell,
                line_number,
                format!("CRYST1 {name} value is invalid: {text:?}"),
            ));
            return None;
        };
        values[index] = value;
    }

    match UnitCell::new(
        [values[0], values[1], values[2]],
        [values[3], values[4], values[5]],
    ) {
        Ok(cell) => Some(cell),
        Err(error) => {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidUnitCell,
                line_number,
                format!("CRYST1 does not describe a valid unit cell: {error}"),
            ));
            None
        }
    }
}

fn build_topology(
    model: &PdbModel,
    connections: &[PdbConnection],
    diagnostics: &mut Vec<ImportDiagnostic>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Topology, HashMap<PdbAtomIdentity, usize>), PdbImportError> {
    let mut builder = TopologyBuilder::new();
    let mut chain_keys = HashMap::<String, ChainKey>::new();
    let mut residue_keys = HashMap::<PdbResidueIdentity, ResidueKey>::new();
    let mut identity_slots = HashMap::new();
    let mut serial_to_atom = HashMap::<i32, AtomKey>::new();
    let mut duplicate_serials = HashSet::new();

    for (index, row) in model.rows.iter().enumerate() {
        if index.is_multiple_of(4096) && cancelled() {
            return Err(PdbImportError::Cancelled);
        }
        let chain = if let Some(key) = chain_keys.get(&row.identity.residue.chain) {
            *key
        } else {
            let key = builder
                .add_chain(ChainSpec {
                    auth_asym_id: Some(row.identity.residue.chain.clone()),
                    label_asym_id: None,
                })
                .map_err(|source| PdbImportError::Topology { source })?;
            chain_keys.insert(row.identity.residue.chain.clone(), key);
            key
        };
        let residue = if let Some(key) = residue_keys.get(&row.identity.residue) {
            *key
        } else {
            let key = builder
                .add_residue(ResidueSpec {
                    chain,
                    name: row.identity.residue.name.clone(),
                    auth_sequence: Some(ResidueNumber::new(
                        row.identity.residue.author_sequence.clone(),
                    )),
                    label_sequence: None,
                    insertion_code: row.identity.residue.insertion_code.clone(),
                })
                .map_err(|source| PdbImportError::Topology { source })?;
            residue_keys.insert(row.identity.residue.clone(), key);
            key
        };
        let atom = builder
            .add_atom(AtomSpec {
                residue,
                name: row.identity.name.clone(),
                element: row.element,
                alternate_location: row.identity.alternate_location.clone(),
                formal_charge: row.formal_charge,
                source_ids: SourceAtomIdentifiers {
                    serial: row.serial,
                    file_atom_id: None,
                },
            })
            .map_err(|source| PdbImportError::Topology { source })?;
        identity_slots.insert(row.identity.clone(), identity_slots.len());

        if let Some(serial) = row.serial {
            if duplicate_serials.contains(&serial) {
                continue;
            }
            if serial_to_atom.insert(serial, atom).is_some() {
                serial_to_atom.remove(&serial);
                duplicate_serials.insert(serial);
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::DuplicateSourceSerial,
                    row.line,
                    format!(
                        "PDB serial {serial} is duplicated; CONECT references to it were ignored"
                    ),
                ));
            }
        }
    }

    add_explicit_connections(&mut builder, connections, &serial_to_atom, diagnostics)?;

    let topology = builder
        .build()
        .map_err(|source| PdbImportError::Topology { source })?;
    Ok((topology, identity_slots))
}

fn add_explicit_connections(
    builder: &mut TopologyBuilder,
    connections: &[PdbConnection],
    serial_to_atom: &HashMap<i32, AtomKey>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<(), PdbImportError> {
    for connection in connections {
        let Some(&source) = serial_to_atom.get(&connection.source_serial) else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                connection.line,
                format!(
                    "CONECT source serial {} does not uniquely identify an atom",
                    connection.source_serial
                ),
            ));
            continue;
        };
        for target_serial in &connection.target_serials {
            let Some(&target) = serial_to_atom.get(target_serial) else {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnresolvedConnection,
                    connection.line,
                    format!(
                        "CONECT target serial {target_serial} does not uniquely identify an atom"
                    ),
                ));
                continue;
            };
            match builder.add_bond(BondSpec {
                atom_a: source,
                atom_b: target,
                order: BondOrder::Unknown,
                kind: BondKind::Covalent,
                source: BondSource::ExplicitFile,
            }) {
                Ok(()) => {}
                Err(TopologyBuildError::DuplicateBond { .. }) => {
                    diagnostics.push(ImportDiagnostic::warning(
                        ImportDiagnosticCode::DuplicateConnection,
                        connection.line,
                        format!(
                            "duplicate CONECT pair for serials {} and {target_serial} was ignored",
                            connection.source_serial
                        ),
                    ));
                }
                Err(source) => return Err(PdbImportError::Topology { source }),
            }
        }
    }
    Ok(())
}

fn build_frame(
    topology: &Topology,
    identity_slots: &HashMap<PdbAtomIdentity, usize>,
    model: &PdbModel,
    unit_cell: Option<UnitCell>,
) -> Result<CoordinateFrame, PdbImportError> {
    use crate::model_frame::{AtomRow, FrameError, assemble};

    let rows = model.rows.iter().map(|row| AtomRow {
        identity: &row.identity,
        line: row.line,
        position: row.position,
        occupancy: row.occupancy,
        b_factor: row.b_factor,
    });
    assemble(topology, identity_slots, rows, unit_cell).map_err(|error| match error {
        FrameError::MissingIdentity(line) => PdbImportError::ModelIdentityMismatch {
            line,
            model_number: model.number,
        },
        FrameError::InvalidFrame(source) => PdbImportError::CoordinateFrame {
            model_number: model.number,
            source,
        },
    })
}

fn distinguish_repeated_labels(model: &mut PdbModel, diagnostics: &mut Vec<ImportDiagnostic>) {
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
    let mut first = None;
    for row in &model.rows {
        if !seen.insert(&row.identity) {
            first.get_or_insert(row.line);
            repeated.insert(row.identity.clone());
        }
    }
    let Some(line) = first else { return };
    let mut serials = HashSet::new();
    let use_serials = model
        .rows
        .iter()
        .filter(|row| repeated.contains(&row.identity))
        .all(|row| {
            row.serial
                .is_some_and(|serial| serials.insert((&row.identity, serial)))
        });
    let mut count = 0;
    for row in &mut model.rows {
        if repeated.contains(&row.identity) {
            row.identity.record_row = match row.serial {
                Some(serial) if use_serials => Some(RowIdentity::Serial(serial)),
                _ => Some(RowIdentity::Line(row.line)),
            };
            count += 1;
        }
    }
    let reason = if use_serials {
        "distinguished by PDB serials"
    } else {
        "missing or repeated serials, kept by source line as an independent model"
    };
    diagnostics.push(ImportDiagnostic::warning(
        ImportDiagnosticCode::RepeatedAtomLabel,
        line,
        format!("Warning: kept {count} atoms with repeated labels ({reason})"),
    ));
}

fn required_text(
    line: &str,
    start: usize,
    end: usize,
    line_number: usize,
    field: &'static str,
) -> Result<String, PdbImportError> {
    let value = fixed_field(line, start, end).trim();
    if value.is_empty() {
        Err(PdbImportError::MissingRequiredField {
            line: line_number,
            field,
        })
    } else {
        Ok(value.to_owned())
    }
}

fn required_f64(
    line: &str,
    start: usize,
    end: usize,
    line_number: usize,
    field: &'static str,
) -> Result<f64, PdbImportError> {
    let value = fixed_field(line, start, end).trim();
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() => Ok(number),
        _ => Err(PdbImportError::InvalidRequiredNumber {
            line: line_number,
            field,
            value: value.to_owned(),
        }),
    }
}

fn parse_optional_i32(
    line: &str,
    start: usize,
    end: usize,
    line_number: usize,
    field: &'static str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<i32> {
    let value = fixed_field(line, start, end).trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(number) = value.parse() {
        Some(number)
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::InvalidOptionalField,
            line_number,
            format!("{field} is invalid and was omitted: {value:?}"),
        ));
        None
    }
}

fn parse_optional_f32(
    line: &str,
    start: usize,
    end: usize,
    line_number: usize,
    field: &'static str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<f32> {
    let value = fixed_field(line, start, end).trim();
    if value.is_empty() {
        return None;
    }
    match value.parse::<f32>() {
        Ok(number) if number.is_finite() => Some(number),
        _ => {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidOptionalField,
                line_number,
                format!("{field} is invalid and was omitted: {value:?}"),
            ));
            None
        }
    }
}

fn parse_formal_charge(
    line: &str,
    line_number: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<i8> {
    let field = fixed_field(line, 78, 80).trim();
    match field.as_bytes() {
        [] => None,
        [magnitude @ b'0'..=b'9', sign @ (b'+' | b'-')] => {
            let charge = i8::try_from(magnitude - b'0').ok()?;
            Some(if *sign == b'-' { -charge } else { charge })
        }
        _ => {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidOptionalField,
                line_number,
                format!("PDB formal charge is invalid and was omitted: {field:?}"),
            ));
            None
        }
    }
}

fn parse_element(
    line: &str,
    line_number: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Element {
    let source_symbol = fixed_field(line, 76, 78).trim();
    if source_symbol.is_empty() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement,
            line_number,
            "PDB element field is blank; retained as unknown instead of inferring from atom name",
        ));
        return Element::UNKNOWN;
    }
    if let Some(element) = element_from_symbol(source_symbol) {
        element
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnknownElement,
            line_number,
            format!("PDB element {source_symbol:?} is not recognized; retained as unknown"),
        ));
        Element::UNKNOWN
    }
}

#[allow(clippy::too_many_lines)] // The periodic table is intentionally explicit and audit-friendly.
pub(crate) fn element_from_symbol(symbol: &str) -> Option<Element> {
    let atomic_number = match symbol.to_ascii_lowercase().as_str() {
        "h" => 1,
        "he" => 2,
        "li" => 3,
        "be" => 4,
        "b" => 5,
        "c" => 6,
        "n" => 7,
        "o" => 8,
        "f" => 9,
        "ne" => 10,
        "na" => 11,
        "mg" => 12,
        "al" => 13,
        "si" => 14,
        "p" => 15,
        "s" => 16,
        "cl" => 17,
        "ar" => 18,
        "k" => 19,
        "ca" => 20,
        "sc" => 21,
        "ti" => 22,
        "v" => 23,
        "cr" => 24,
        "mn" => 25,
        "fe" => 26,
        "co" => 27,
        "ni" => 28,
        "cu" => 29,
        "zn" => 30,
        "ga" => 31,
        "ge" => 32,
        "as" => 33,
        "se" => 34,
        "br" => 35,
        "kr" => 36,
        "rb" => 37,
        "sr" => 38,
        "y" => 39,
        "zr" => 40,
        "nb" => 41,
        "mo" => 42,
        "tc" => 43,
        "ru" => 44,
        "rh" => 45,
        "pd" => 46,
        "ag" => 47,
        "cd" => 48,
        "in" => 49,
        "sn" => 50,
        "sb" => 51,
        "te" => 52,
        "i" => 53,
        "xe" => 54,
        "cs" => 55,
        "ba" => 56,
        "la" => 57,
        "ce" => 58,
        "pr" => 59,
        "nd" => 60,
        "pm" => 61,
        "sm" => 62,
        "eu" => 63,
        "gd" => 64,
        "tb" => 65,
        "dy" => 66,
        "ho" => 67,
        "er" => 68,
        "tm" => 69,
        "yb" => 70,
        "lu" => 71,
        "hf" => 72,
        "ta" => 73,
        "w" => 74,
        "re" => 75,
        "os" => 76,
        "ir" => 77,
        "pt" => 78,
        "au" => 79,
        "hg" => 80,
        "tl" => 81,
        "pb" => 82,
        "bi" => 83,
        "po" => 84,
        "at" => 85,
        "rn" => 86,
        "fr" => 87,
        "ra" => 88,
        "ac" => 89,
        "th" => 90,
        "pa" => 91,
        "u" => 92,
        "np" => 93,
        "pu" => 94,
        "am" => 95,
        "cm" => 96,
        "bk" => 97,
        "cf" => 98,
        "es" => 99,
        "fm" => 100,
        "md" => 101,
        "no" => 102,
        "lr" => 103,
        "rf" => 104,
        "db" => 105,
        "sg" => 106,
        "bh" => 107,
        "hs" => 108,
        "mt" => 109,
        "ds" => 110,
        "rg" => 111,
        "cn" => 112,
        "nh" => 113,
        "fl" => 114,
        "mc" => 115,
        "lv" => 116,
        "ts" => 117,
        "og" => 118,
        _ => return None,
    };
    Element::from_atomic_number(atomic_number).ok()
}

fn optional_code(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn fixed_field(line: &str, start: usize, end: usize) -> &str {
    let bytes = line.as_bytes();
    let Some(bytes) = bytes.get(start..bytes.len().min(end)) else {
        return "";
    };
    std::str::from_utf8(bytes).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use axmol_core::{BondOrder, Element};

    use super::*;
    use crate::ImportDiagnosticCode;

    fn model_line(number: i32) -> String {
        format!("{:<10}{number:>4}", "MODEL")
    }

    #[allow(clippy::too_many_arguments)]
    fn atom_line(
        record: &str,
        serial: i32,
        name: &str,
        alternate_location: char,
        residue_name: &str,
        chain: char,
        residue_number: &str,
        insertion_code: char,
        position: [f64; 3],
        occupancy: f32,
        b_factor: f32,
        element: &str,
    ) -> String {
        format!(
            "{record:<6}{serial:>5} {name:<4}{alternate_location}{residue_name:>3} {chain}{residue_number:>4}{insertion_code}   {x:>8.3}{y:>8.3}{z:>8.3}{occupancy:>6.2}{b_factor:>6.2}          {element:>2}",
            x = position[0],
            y = position[1],
            z = position[2],
        )
    }

    fn cryst1_line() -> String {
        format!(
            "CRYST1{a:>9.3}{b:>9.3}{c:>9.3}{alpha:>7.2}{beta:>7.2}{gamma:>7.2}",
            a = 10.0,
            b = 20.0,
            c = 30.0,
            alpha = 90.0,
            beta = 90.0,
            gamma = 120.0,
        )
    }

    fn reordered_models_input() -> String {
        [
            cryst1_line(),
            model_line(1),
            atom_line(
                "ATOM",
                1,
                "N",
                'B',
                "GLY",
                'A',
                "42",
                'A',
                [1.0, 2.0, 3.0],
                0.5,
                10.0,
                "N",
            ),
            atom_line(
                "ATOM",
                2,
                "CA",
                ' ',
                "GLY",
                'A',
                "42",
                'A',
                [4.0, 5.0, 6.0],
                1.0,
                20.0,
                "C",
            ),
            "CONECT    1    2".to_owned(),
            "ENDMDL".to_owned(),
            model_line(2),
            atom_line(
                "ATOM",
                2,
                "CA",
                ' ',
                "GLY",
                'A',
                "42",
                'A',
                [20.0, 0.0, 0.0],
                0.7,
                21.0,
                "C",
            ),
            atom_line(
                "ATOM",
                1,
                "N",
                'B',
                "GLY",
                'A',
                "42",
                'A',
                [10.0, 0.0, 0.0],
                0.6,
                11.0,
                "N",
            ),
            "ENDMDL".to_owned(),
            "END".to_owned(),
        ]
        .join("\n")
    }

    #[test]
    fn repeated_labels_use_serials_across_reordered_models() {
        let a = "HETATM 3728  C   MOL C 255      44.490  43.190  50.250  1.00  0.00           C";
        let b = "HETATM 3729  C   MOL C 255      43.810  41.800  50.050  1.00  0.00           C";
        let input = format!(
            "MODEL        1\n{a}\n{b}\nENDMDL\nMODEL        2\n{b}\n{a}\nENDMDL\nCONECT 3728 3729\nEND\n"
        );
        let result = import_pdb_text(&input).unwrap();
        assert_eq!(
            result.diagnostics()[0].code(),
            ImportDiagnosticCode::RepeatedAtomLabel
        );
        assert_eq!(result.structures().len(), 1);
        let record = &result.structures()[0];
        let topology = record.topology();
        assert_eq!(topology.atom_count(), 2);
        assert_eq!(topology.bonds().len(), 1);
        for atom in topology.atoms() {
            assert_eq!(atom.name(), "C");
            let index = topology.atom_index(atom.key()).unwrap();
            assert_eq!(
                record.frames()[0].position(index),
                record.frames()[1].position(index)
            );
        }
    }

    #[test]
    fn ambiguous_rows_survive_without_guessing_frame_or_bond_matches() {
        let a = "HETATM    1  C   MOL C 255       1.000   0.000   0.000  1.00  0.00           C";
        let b = a.replace("    1  C", "       C");
        let input = format!(
            "MODEL        1\n{a}\n{a}\nENDMDL\nMODEL        2\n{b}\n{b}\nENDMDL\nCONECT    1    2\nEND\n"
        );
        let result = import_pdb_text(&input).unwrap();
        assert_eq!(result.structures().len(), 2);
        for record in result.structures() {
            assert_eq!(record.topology().atom_count(), 2);
            assert!(record.topology().bonds().is_empty());
        }
        assert_eq!(
            result
                .diagnostics()
                .iter()
                .filter(|d| d.code() == ImportDiagnosticCode::RepeatedAtomLabel)
                .count(),
            2
        );
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|d| d.code() == ImportDiagnosticCode::UnresolvedConnection)
        );
    }

    #[test]
    fn normalizes_reordered_models_with_source_metadata_and_connections() {
        let result = import_pdb_text(&reordered_models_input()).expect("PDB should import");
        assert_eq!(result.diagnostics(), []);
        assert_eq!(result.structures().len(), 1);

        let structure = &result.structures()[0];
        let topology = structure.topology();
        assert_eq!(topology.chains()[0].auth_asym_id(), Some("A"));
        assert_eq!(topology.residues()[0].auth_sequence().unwrap().raw(), "42");
        assert_eq!(topology.residues()[0].insertion_code(), Some("A"));
        assert_eq!(topology.atoms()[0].alternate_location(), Some("B"));
        assert_eq!(topology.atoms()[0].source_ids().serial, Some(1));
        assert_eq!(
            topology.atoms()[0].element(),
            Element::from_atomic_number(7).unwrap()
        );
        assert_eq!(topology.bonds().len(), 1);
        assert_eq!(topology.bonds()[0].order(), BondOrder::Unknown);

        assert_eq!(structure.provenance().model_numbers(), &[Some(1), Some(2)]);
        assert_eq!(structure.frames().len(), 2);
        let lengths = structure.frames()[0]
            .unit_cell()
            .unwrap()
            .lengths_angstrom();
        for (actual, expected) in lengths.into_iter().zip([10.0, 20.0, 30.0]) {
            assert!((actual - expected).abs() < f64::EPSILON);
        }

        let second_frame_positions: HashMap<_, _> = structure.frames()[1]
            .present_positions()
            .map(|(index, position)| {
                (
                    topology.atom_by_index(index).unwrap().name().to_owned(),
                    position,
                )
            })
            .collect();
        assert_eq!(second_frame_positions.get("N"), Some(&[10.0, 0.0, 0.0]));
        assert_eq!(second_frame_positions.get("CA"), Some(&[20.0, 0.0, 0.0]));
    }

    #[test]
    fn splits_models_with_different_atom_identity_sets() {
        let input = [
            model_line(1),
            atom_line(
                "ATOM",
                1,
                "N",
                ' ',
                "GLY",
                'A',
                "1",
                ' ',
                [0.0, 0.0, 0.0],
                1.0,
                1.0,
                "N",
            ),
            "ENDMDL".to_owned(),
            model_line(2),
            atom_line(
                "ATOM",
                1,
                "O",
                ' ',
                "GLY",
                'A',
                "1",
                ' ',
                [0.0, 0.0, 0.0],
                1.0,
                1.0,
                "O",
            ),
            "ENDMDL".to_owned(),
        ]
        .join("\n");

        let result = import_pdb_text(&input).expect("PDB should import");
        assert_eq!(result.structures().len(), 2);
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == ImportDiagnosticCode::ModelTopologySplit)
        );
    }

    #[test]
    fn retains_unknown_fields_as_diagnostics_without_fabricating_element_or_bond() {
        let input = [
            atom_line(
                "HETATM",
                1,
                "XX",
                ' ',
                "LIG",
                ' ',
                "7",
                ' ',
                [0.0, 0.0, 0.0],
                1.0,
                1.0,
                "",
            ),
            "CONECT    1    2".to_owned(),
        ]
        .join("\n");

        let result = import_pdb_text(&input).expect("PDB should import");
        assert_eq!(
            result.structures()[0].topology().atoms()[0].element(),
            Element::UNKNOWN
        );
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == ImportDiagnosticCode::MissingElement)
        );
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == ImportDiagnosticCode::UnresolvedConnection)
        );
        assert_eq!(result.structures()[0].topology().bonds(), []);
    }

    #[test]
    fn rejects_malformed_required_coordinate() {
        let mut atom = atom_line(
            "ATOM",
            1,
            "N",
            ' ',
            "GLY",
            'A',
            "1",
            ' ',
            [0.0, 0.0, 0.0],
            1.0,
            1.0,
            "N",
        );
        atom.replace_range(30..38, "not-a-no");

        assert!(matches!(
            import_pdb_text(&atom),
            Err(PdbImportError::InvalidRequiredNumber {
                field: "x coordinate",
                ..
            })
        ));
    }
}
