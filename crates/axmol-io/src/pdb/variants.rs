//! PDBQT pose and PQR coordinate adapters.

mod torsion;

use std::{collections::HashSet, error::Error, fmt};

use axmol_core::{Element, UnitCell};

use super::{
    ModelGroup, PdbAtom, PdbAtomIdentity, PdbAtomRecord, PdbConnection, PdbModel,
    PdbResidueIdentity, fixed_field, parse_annotation, parse_connection, parse_fixed_atom,
    parse_unit_cell, required_f64,
};
use crate::{
    AtomAnnotation, ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportResult,
    ImportedStructure, PartialChargeSource, RecordMetadata, SecondaryStructureKind, gromacs::gro,
    secondary_structure::Annotation,
};

use torsion::TorsionReader;
pub use torsion::{PdbqtBranch, PdbqtTorsionTree};

/// A source or normalization error in a PDBQT or PQR record.
#[derive(Debug)]
pub struct PdbVariantImportError {
    format: ImportFormat,
    line: usize,
    message: String,
}

impl PdbVariantImportError {
    fn new(format: ImportFormat, line: usize, message: impl fmt::Display) -> Self {
        Self {
            format,
            line,
            message: message.to_string(),
        }
    }
}

impl fmt::Display for PdbVariantImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} line {}: {}", self.format, self.line, self.message)
    }
}

impl Error for PdbVariantImportError {}

/// Imports fixed-column PDBQT coordinates, charges, atom types, and torsion trees.
/// Each pose has independent topology and annotations.
///
/// # Errors
/// Returns a line-specific error for malformed atoms, pose boundaries, or torsion trees.
pub fn import_pdbqt_text(text: &str) -> Result<ImportResult, PdbVariantImportError> {
    import_variant(text, ImportFormat::Pdbqt)
}

/// Imports whitespace-delimited PQR coordinates, charges, and radii in angstroms.
///
/// # Errors
/// Returns a line-specific error for malformed atom rows or record boundaries.
pub fn import_pqr_text(text: &str) -> Result<ImportResult, PdbVariantImportError> {
    import_variant(text, ImportFormat::Pqr)
}

struct Record {
    model: PdbModel,
    atoms: Vec<AtomAnnotation>,
    serials: HashSet<i32>,
    connections: Vec<PdbConnection>,
    torsions: TorsionReader,
}

impl Record {
    fn new(line: usize) -> Self {
        Self {
            model: PdbModel::implicit(line),
            atoms: Vec::new(),
            serials: HashSet::new(),
            connections: Vec::new(),
            torsions: TorsionReader::default(),
        }
    }

    fn read_atom(
        &mut self,
        format: ImportFormat,
        tag: &str,
        line: &str,
        number: usize,
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) -> Result<(), PdbVariantImportError> {
        let kind = if tag == "ATOM" {
            PdbAtomRecord::Atom
        } else {
            PdbAtomRecord::Hetatm
        };
        let error = |message| PdbVariantImportError::new(format, number, message);
        let (mut atom, data) = if format == ImportFormat::Pdbqt {
            let (atom, serial, data) =
                parse_pdbqt_atom(kind, line, number, diagnostics).map_err(error)?;
            if !self.serials.insert(serial) {
                return Err(error(format!("duplicate atom serial {serial}")));
            }
            self.torsions
                .add_atom(serial)
                .map_err(|message| error(message.to_owned()))?;
            (atom, data)
        } else {
            parse_pqr_atom(kind, line, number).map_err(error)?
        };
        if atom.element == Element::UNKNOWN {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnknownElement,
                number,
                format!("unknown element for atom {}", atom.identity.name),
            ));
        }
        // These models are independent, so source order disambiguates repeated atom names.
        atom.identity.record_row = Some(super::RowIdentity::Line(atom.line));
        self.model.rows.push(atom);
        self.atoms.push(data);
        Ok(())
    }

    fn start_model(&mut self, line: usize, number: Option<&str>) -> Result<(), &'static str> {
        if self.model.explicit || !self.atoms.is_empty() || self.torsions.has_records() {
            return Err("MODEL must begin a new record");
        }
        let number = number
            .and_then(|token| token.parse().ok())
            .ok_or("MODEL requires an integer number")?;
        self.model = PdbModel::implicit(line);
        self.model.number = Some(number);
        self.model.explicit = true;
        Ok(())
    }

    fn take_model(&mut self, next_line: usize) -> Result<Self, &'static str> {
        if !self.model.explicit || self.atoms.is_empty() {
            return Err("ENDMDL requires an atom-bearing MODEL");
        }
        self.torsions.finish()?;
        Ok(std::mem::replace(self, Self::new(next_line)))
    }

    fn normalize(
        mut self,
        format: ImportFormat,
        unit_cell: Option<UnitCell>,
        annotations: &[Annotation],
        global_connections: &[PdbConnection],
        diagnostics: &mut Vec<ImportDiagnostic>,
    ) -> Result<ImportedStructure, PdbVariantImportError> {
        self.connections.extend(self.torsions.connections);
        self.connections.extend_from_slice(global_connections);
        let group = ModelGroup::new(
            &self.model,
            &self.connections,
            unit_cell,
            diagnostics,
            &|| false,
        )
        .map_err(|error| PdbVariantImportError::new(format, self.model.first_line, error))?;
        let mut structure = group.into_structure(format, annotations, diagnostics);
        structure.pdbqt_torsion_trees = self.torsions.trees;
        structure.record = Some(RecordMetadata {
            name: String::new(),
            dimension: None,
            properties: Vec::new(),
            atoms: self.atoms,
            bonds: Vec::new(),
        });
        Ok(structure)
    }
}

fn import_variant(text: &str, format: ImportFormat) -> Result<ImportResult, PdbVariantImportError> {
    let mut diagnostics = Vec::new();
    let mut records = Vec::new();
    let mut record = Record::new(1);
    let mut unit_cell = None;
    let mut annotations = Vec::new();
    let mut connections = Vec::new();
    let mut last_line = 1;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        last_line = number;
        let error = |message: &str| PdbVariantImportError::new(format, number, message);
        let mut tokens = line.split_ascii_whitespace();
        let first = tokens.next().unwrap_or_default();
        let tag = match fixed_field(line, 0, 6).trim() {
            tag @ ("ATOM" | "HETATM" | "CONECT") if format == ImportFormat::Pdbqt => tag,
            _ => first,
        };
        match tag {
            tag @ ("ATOM" | "HETATM") => {
                record.read_atom(format, tag, line, number, &mut diagnostics)?;
            }
            "MODEL" => {
                record.start_model(number, tokens.next()).map_err(error)?;
            }
            "ENDMDL" => {
                records.push(record.take_model(number + 1).map_err(error)?);
            }
            "CRYST1" if unit_cell.is_none() => {
                unit_cell = parse_unit_cell(line, number, &mut diagnostics);
            }
            "CONECT" => {
                if let Some(connection) = parse_connection(line, number, &mut diagnostics) {
                    if record.model.explicit {
                        record.connections.push(connection);
                    } else {
                        connections.push(connection);
                    }
                }
            }
            "TER" => {
                if let Some(row) = record.model.rows.len().checked_sub(1)
                    && record.model.terminations.last() != Some(&row)
                {
                    record.model.terminations.push(row);
                }
            }
            "HELIX" => annotations.push(parse_annotation(
                line,
                number,
                SecondaryStructureKind::Helix,
                [19, 31],
                2,
            )),
            "SHEET" => annotations.push(parse_annotation(
                line,
                number,
                SecondaryStructureKind::Strand,
                [21, 32],
                1,
            )),
            tag @ ("ROOT" | "ENDROOT" | "BRANCH" | "ENDBRANCH" | "TORSDOF" | "BEGIN_RES"
            | "END_RES")
                if format == ImportFormat::Pdbqt =>
            {
                record.torsions.read(tag, tokens, number).map_err(error)?;
            }
            "END" => break,
            _ => {}
        }
    }
    let error = |message: &str| PdbVariantImportError::new(format, last_line, message);
    if record.model.explicit {
        return Err(error("missing ENDMDL"));
    }
    record.torsions.finish().map_err(error)?;
    if !record.atoms.is_empty() {
        if !records.is_empty() {
            return Err(error("atoms outside MODEL records"));
        }
        records.push(record);
    }
    if records.is_empty() {
        return Err(error("input has no ATOM or HETATM records"));
    }
    let structures = records
        .into_iter()
        .map(|record| {
            record.normalize(
                format,
                unit_cell,
                &annotations,
                &connections,
                &mut diagnostics,
            )
        })
        .collect::<Result<_, PdbVariantImportError>>()?;
    Ok(ImportResult::new(structures, diagnostics))
}

fn parse_pdbqt_atom(
    kind: PdbAtomRecord,
    line: &str,
    number: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<(PdbAtom, i32, AtomAnnotation), String> {
    let mut atom = parse_fixed_atom(kind, number, line, diagnostics).map_err(|e| e.to_string())?;
    let serial = atom.serial.ok_or("missing or invalid atom serial")?;
    let charge = required_f64(line, 70, 76, number, "partial charge").map_err(|e| e.to_string())?;
    let atom_type = pdbqt_type(line).ok_or("missing or invalid AutoDock atom type")?;
    let symbol = match atom_type {
        "A" | "CG0" | "CG1" | "CG2" | "CG3" => "C",
        "HD" | "HS" => "H",
        "NA" | "NS" => "N",
        "OA" | "OS" => "O",
        "SA" => "S",
        "W" => "",
        _ => atom_type,
    };
    atom.element = Element::from_symbol(symbol).unwrap_or(Element::UNKNOWN);
    Ok((
        atom,
        serial,
        AtomAnnotation {
            partial_charge: Some(charge),
            partial_charge_source: Some(PartialChargeSource::Pdbqt),
            source_type: Some(atom_type.to_owned()),
            ..AtomAnnotation::default()
        },
    ))
}

fn pdbqt_type(line: &str) -> Option<&str> {
    let suffix = line.get(77..)?.trim();
    (suffix.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && suffix.bytes().all(|ch| ch.is_ascii_alphanumeric()))
    .then_some(suffix)
}

fn parse_pqr_atom(
    kind: PdbAtomRecord,
    line: &str,
    number: usize,
) -> Result<(PdbAtom, AtomAnnotation), String> {
    let mut fields = line.split_ascii_whitespace();
    let mut tokens = [""; 11];
    let count = tokens
        .iter_mut()
        .zip(fields.by_ref())
        .map(|(slot, value)| *slot = value)
        .count();
    if fields.next().is_some() {
        return Err("expected 10 fields or 11 with a chain ID".into());
    }
    let (serial, name, residue, chain, sequence, x, y, z, charge, radius) = match &tokens[..count] {
        [_, serial, name, res, seq, x, y, z, charge, radius] => {
            (*serial, *name, *res, "", *seq, *x, *y, *z, *charge, *radius)
        }
        [_, serial, name, res, chain, seq, x, y, z, charge, radius] => (
            *serial, *name, *res, *chain, *seq, *x, *y, *z, *charge, *radius,
        ),
        _ => return Err("expected 10 fields or 11 with a chain ID".into()),
    };
    let parse = |token: &str, field: &str| {
        token
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| format!("invalid {field}: {token:?}"))
    };
    let serial = serial
        .parse()
        .map_err(|_| format!("invalid atom serial: {serial:?}"))?;
    let (author_sequence, insertion_code) = sequence
        .char_indices()
        .next_back()
        .filter(|&(_, last)| last.is_ascii_alphabetic())
        .map_or((sequence, None), |(offset, _)| {
            (&sequence[..offset], Some(sequence[offset..].to_owned()))
        });
    if author_sequence.parse::<i32>().is_err() {
        return Err(format!("invalid residue sequence: {sequence:?}"));
    }
    let position = [
        parse(x, "x coordinate")?,
        parse(y, "y coordinate")?,
        parse(z, "z coordinate")?,
    ];
    let charge = parse(charge, "partial charge")?;
    let radius = parse(radius, "radius")?;
    if radius < 0.0 {
        return Err("radius must be nonnegative".into());
    }
    Ok((
        PdbAtom {
            line: number,
            identity: PdbAtomIdentity {
                record: kind,
                residue: PdbResidueIdentity {
                    chain: chain.to_owned(),
                    name: residue.to_owned(),
                    author_sequence: author_sequence.to_owned(),
                    insertion_code,
                },
                name: name.to_owned(),
                alternate_location: None,
                record_row: None,
            },
            serial: Some(serial),
            element: pqr_element(residue, name),
            formal_charge: None,
            position,
            occupancy: None,
            b_factor: None,
        },
        AtomAnnotation {
            partial_charge: Some(charge),
            partial_charge_source: Some(PartialChargeSource::Pqr),
            radius_angstrom: Some(radius),
            ..AtomAnnotation::default()
        },
    ))
}

fn pqr_element(residue: &str, name: &str) -> Element {
    let inferred = gro::infer_element(residue, name);
    if inferred != Element::UNKNOWN {
        return inferred;
    }
    let name = name.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let prefix = name.trim_end_matches(|ch: char| ch.is_ascii_digit());
    if prefix.eq_ignore_ascii_case(residue)
        || matches!(prefix.to_ascii_uppercase().as_str(), "CL" | "BR")
        || (prefix.len() == 2 && prefix.as_bytes()[1].is_ascii_lowercase())
    {
        return Element::from_symbol(prefix).unwrap_or(Element::UNKNOWN);
    }
    match name
        .get(..1)
        .unwrap_or_default()
        .to_ascii_uppercase()
        .as_str()
    {
        symbol @ ("H" | "C" | "N" | "O" | "P" | "S" | "F" | "I" | "B") => {
            Element::from_symbol(symbol).unwrap_or(Element::UNKNOWN)
        }
        _ => Element::UNKNOWN,
    }
}

pub(crate) fn detect(first_atom: &str) -> Option<ImportFormat> {
    if pdbqt_type(first_atom).is_some()
        && required_f64(first_atom, 70, 76, 1, "charge").is_ok()
        && first_atom.as_bytes()[76] == b' '
    {
        return Some(ImportFormat::Pdbqt);
    }
    let resembles_pdb = [(30, 38), (38, 46), (46, 54)]
        .into_iter()
        .all(|(start, end)| required_f64(first_atom, start, end, 1, "coordinate").is_ok())
        && [(54, 60), (60, 66)].into_iter().all(|(start, end)| {
            fixed_field(first_atom, start, end)
                .trim()
                .split_once('.')
                .is_some_and(|(_, decimals)| {
                    decimals.len() == 2 && decimals.bytes().all(|byte| byte.is_ascii_digit())
                })
        });
    (!resembles_pdb && parse_pqr_atom(PdbAtomRecord::Atom, first_atom, 1).is_ok())
        .then_some(ImportFormat::Pqr)
}

pub(crate) fn is_atom_line(line: &str) -> bool {
    matches!(fixed_field(line, 0, 6).trim(), "ATOM" | "HETATM")
        || matches!(
            line.split_ascii_whitespace().next(),
            Some("ATOM" | "HETATM")
        )
}
