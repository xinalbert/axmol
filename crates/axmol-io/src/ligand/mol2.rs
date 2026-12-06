use std::collections::{HashMap, HashSet};

use super::{
    Atom, AtomAnnotation, Bond, BondAnnotation, Line, Record, Result, element, fail, parse,
    position, unsupported,
};
use crate::{ImportDiagnostic, ImportFormat, ImportResult};
use axmol_core::BondOrder;

const FORMAT: ImportFormat = ImportFormat::Mol2;
const MOLECULE: &str = "@<TRIPOS>MOLECULE";

pub(crate) fn import(text: &str) -> Result<ImportResult> {
    let mut records = Vec::new();
    let mut diagnostics = Vec::new();
    let mut record_lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('#') || (line.is_empty() && record_lines.is_empty()) {
            continue;
        }
        if line == MOLECULE && !record_lines.is_empty() {
            records.push(parse_record(&record_lines, &mut diagnostics)?.normalize()?);
            record_lines.clear();
        }
        record_lines.push((index + 1, line));
    }
    if !record_lines.is_empty() {
        records.push(parse_record(&record_lines, &mut diagnostics)?.normalize()?);
    }
    if records.is_empty() {
        return Err(fail(FORMAT, 1, "no MOLECULE records"));
    }
    Ok(ImportResult::new(records, diagnostics))
}

fn parse_record(lines: &[Line<'_>], diagnostics: &mut Vec<ImportDiagnostic>) -> Result<Record> {
    let Some((&(line, MOLECULE), data)) = lines.split_first() else {
        return Err(fail(
            FORMAT,
            lines.first().map_or(1, |row| row.0),
            "expected @<TRIPOS>MOLECULE",
        ));
    };
    let header_size = data
        .iter()
        .take_while(|(_, text)| !text.starts_with("@<TRIPOS>"))
        .count();
    let (header, sections) = data.split_at(header_size);
    let [(_, name), (count_line, counts), ..] = header else {
        return Err(fail(FORMAT, line, "missing molecule name or counts"));
    };
    let no_charges = header.get(3).is_some_and(|(_, text)| *text == "NO_CHARGES");
    let mut counts = counts.split_ascii_whitespace();
    let atom_count: usize = parse(
        FORMAT,
        *count_line,
        counts.next().unwrap_or(""),
        "atom count",
    )?;
    let bond_count: usize = parse(
        FORMAT,
        *count_line,
        counts.next().unwrap_or(""),
        "bond count",
    )?;
    let mut record = Record::new(FORMAT, line, name);
    record.mol2_molecule_type = header
        .get(2)
        .filter(|(_, value)| !value.is_empty())
        .map(|(_, value)| (*value).to_owned());
    let mut bond_ids = HashSet::new();
    let mut substructures = HashMap::new();
    let mut names = HashSet::new();
    let mut bond_rows = 0;
    let mut remaining = sections;
    while let Some(((section_line, section), rest)) = remaining.split_first() {
        if !names.insert(*section) {
            return Err(fail(
                FORMAT,
                *section_line,
                format!("duplicate section {section}"),
            ));
        }
        let length = rest
            .iter()
            .take_while(|(_, text)| !text.starts_with("@<TRIPOS>"))
            .count();
        let (rows, next) = rest.split_at(length);
        let rows = rows.iter().copied().filter(|(_, text)| !text.is_empty());
        remaining = next;
        match *section {
            "@<TRIPOS>ATOM" => {
                for (number, row) in rows {
                    record
                        .atoms
                        .push(parse_atom(number, row, no_charges, diagnostics)?);
                }
            }
            "@<TRIPOS>BOND" => {
                for (number, row) in rows {
                    bond_rows += 1;
                    if let Some(bond) = parse_bond(number, row, &mut bond_ids, diagnostics)? {
                        record.bonds.push(bond);
                    }
                }
            }
            "@<TRIPOS>SUBSTRUCTURE" => {
                substructures = parse_substructures(rows)?;
            }
            other => unsupported(diagnostics, *section_line, other),
        }
    }
    if record.atoms.len() != atom_count || bond_rows != bond_count {
        return Err(fail(
            FORMAT,
            *count_line,
            format!(
                "declared {atom_count} atoms and {bond_count} bonds, read {} atoms and {bond_rows} bond records",
                record.atoms.len(),
            ),
        ));
    }
    for atom in &mut record.atoms {
        if let Some((id, name)) = &mut atom.residue
            && let Some(source_name) = substructures.get(id)
        {
            (*source_name).clone_into(name);
        }
    }
    Ok(record)
}

fn parse_substructures<'a>(rows: impl Iterator<Item = Line<'a>>) -> Result<HashMap<u32, &'a str>> {
    let mut substructures = HashMap::new();
    for (number, row) in rows {
        let mut fields = row.split_ascii_whitespace();
        let id = parse(
            FORMAT,
            number,
            fields.next().unwrap_or(""),
            "substructure id",
        )?;
        let name = fields
            .next()
            .ok_or_else(|| fail(FORMAT, number, "missing substructure name"))?;
        if substructures.insert(id, name).is_some() {
            return Err(fail(
                FORMAT,
                number,
                format!("duplicate substructure id {id}"),
            ));
        }
    }
    Ok(substructures)
}

fn parse_atom(
    line: usize,
    text: &str,
    no_charges: bool,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Atom> {
    let values: Vec<_> = text.split_ascii_whitespace().collect();
    let [id, name, x, y, z, source_type, rest @ ..] = values.as_slice() else {
        return Err(fail(
            FORMAT,
            line,
            "expected atom id, name, XYZ, and Tripos type",
        ));
    };
    let id = parse(FORMAT, line, id, "atom id")?;
    let mut residue = None;
    if let Some(id) = rest.first() {
        let id: u32 = parse(FORMAT, line, id, "substructure id")?;
        if id != 0 {
            residue = Some((id, rest.get(1).copied().unwrap_or("LIG").to_owned()));
        }
    }
    let mut partial_charge = None;
    if let Some(charge) = rest.get(2) {
        let charge: f64 = parse(FORMAT, line, charge, "partial charge")?;
        if !charge.is_finite() {
            return Err(fail(FORMAT, line, "partial charge must be finite"));
        }
        if !no_charges || charge != 0.0 {
            partial_charge = Some(charge);
        }
    }
    let symbol = source_type.split('.').next().unwrap_or(source_type);
    Ok(Atom {
        line,
        id,
        source_id: None,
        name: (*name).to_owned(),
        element: element(symbol, line, diagnostics),
        position: position(FORMAT, line, [x, y, z])?,
        formal_charge: None,
        residue,
        annotation: AtomAnnotation {
            partial_charge,
            source_type: Some((*source_type).to_owned()),
            ..AtomAnnotation::default()
        },
    })
}

fn parse_bond(
    line: usize,
    text: &str,
    ids: &mut HashSet<u32>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Option<Bond>> {
    let values: Vec<_> = text.split_ascii_whitespace().collect();
    let [id, first, second, source_type, ..] = values.as_slice() else {
        return Err(fail(
            FORMAT,
            line,
            "expected bond id, endpoints, and Tripos type",
        ));
    };
    let id = parse(FORMAT, line, id, "bond id")?;
    if !ids.insert(id) {
        return Err(fail(FORMAT, line, format!("duplicate bond id {id}")));
    }
    let first = parse(FORMAT, line, first, "bond endpoint")?;
    let second = parse(FORMAT, line, second, "bond endpoint")?;
    let order = match *source_type {
        "1" | "am" => BondOrder::Single,
        "2" => BondOrder::Double,
        "3" => BondOrder::Triple,
        "ar" => BondOrder::Aromatic,
        "nc" => {
            unsupported(
                diagnostics,
                line,
                "MOL2 nc (non-connection); omitted from topology",
            );
            return Ok(None);
        }
        _ => {
            unsupported(diagnostics, line, source_type);
            BondOrder::Unknown
        }
    };
    Ok(Some(Bond {
        line,
        first,
        second,
        order,
        annotation: BondAnnotation {
            source_type: (*source_type).to_owned(),
            stereo_code: None,
        },
    }))
}
