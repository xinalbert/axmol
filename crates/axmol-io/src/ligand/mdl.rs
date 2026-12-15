use std::{collections::HashSet, iter::Peekable};

use axmol_core::BondOrder;

use super::{
    Atom, AtomAnnotation, Bond, BondAnnotation, CoordinateDimension, Line, Record, Result,
    check_cancelled, element, fail, parse, position, unsupported,
};
use crate::{ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportResult};

#[derive(Debug, Clone, Copy)]
pub(crate) enum MdlVersion {
    V2000,
    V3000,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MdlMetadata {
    pub version: MdlVersion,
    pub chiral: u8,
    pub first_unsupported_line: Option<usize>,
}

const RECORD_LIMIT: usize = 10_000;
const ATOM_LIMIT: usize = 2_000_000;

pub(crate) fn import(
    format: ImportFormat,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult> {
    if text.len() > crate::TEXT_BYTE_LIMIT {
        return Err(fail(
            format,
            1,
            format!("input exceeds {} decoded bytes", crate::TEXT_BYTE_LIMIT),
        ));
    }
    let mut structures = Vec::new();
    let mut diagnostics = Vec::new();
    let mut record = Vec::new();
    let mut remaining_atoms = ATOM_LIMIT;
    let mut append = |lines: &[Line<'_>]| {
        let line = lines.first().map_or(1, |row| row.0);
        check_cancelled(cancelled, 0, format, line)?;
        if structures.len() == RECORD_LIMIT {
            return Err(fail(
                format,
                line,
                format!("input exceeds {RECORD_LIMIT} records"),
            ));
        }
        let parsed = parse_record(format, lines, &mut diagnostics, remaining_atoms, cancelled)?;
        remaining_atoms -= parsed.atoms.len();
        structures.push(parsed.normalize_cancellable(cancelled)?);
        Ok(())
    };
    for (index, line) in text.lines().enumerate() {
        check_cancelled(cancelled, index, format, index + 1)?;
        if format == ImportFormat::Sdf && line.trim() == "$$$$" {
            append(&record)?;
            record.clear();
        } else {
            record.push((index + 1, line));
        }
    }
    if record.iter().any(|(_, line)| !line.trim().is_empty()) {
        append(&record)?;
    }
    if structures.is_empty() {
        return Err(fail(format, 1, "no molecular records"));
    }
    Ok(ImportResult::new(structures, diagnostics))
}

pub(super) fn parse_record(
    format: ImportFormat,
    lines: &[Line<'_>],
    diagnostics: &mut Vec<ImportDiagnostic>,
    remaining_atoms: usize,
    cancelled: &impl Fn() -> bool,
) -> Result<Record> {
    let [
        (line, name),
        (_, program),
        _,
        (count_line, counts),
        body @ ..,
    ] = lines
    else {
        return Err(fail(
            format,
            lines.first().map_or(1, |row| row.0),
            "missing MDL header or counts line",
        ));
    };
    let mut record = Record::new(format, *line, name);
    record.dimension = match program.get(20..22) {
        Some("2D") => Some(CoordinateDimension::Two),
        Some("3D") => Some(CoordinateDimension::Three),
        _ => None,
    };
    let mut end = None;
    for (index, &(line, text)) in body.iter().enumerate() {
        check_cancelled(cancelled, index, format, line)?;
        if text.trim_end() == "M  END" {
            end = Some(index);
            break;
        }
    }
    let end = end.ok_or_else(|| fail(format, *count_line, "missing M  END"))?;
    let (ctab, ending) = body.split_at(end);
    let first_diagnostic = diagnostics.len();
    if counts.trim_end().ends_with("V3000") {
        parse_v3000(
            &mut record,
            ctab,
            *count_line,
            diagnostics,
            remaining_atoms,
            cancelled,
        )?;
    } else if counts.trim_end().ends_with("V2000") {
        parse_v2000(
            &mut record,
            ctab,
            (*count_line, counts),
            diagnostics,
            remaining_atoms,
        )?;
    } else {
        return Err(fail(format, *count_line, "expected V2000 or V3000"));
    }
    if let Some(metadata) = &mut record.mdl {
        metadata.first_unsupported_line = diagnostics[first_diagnostic..]
            .iter()
            .find(|diagnostic| diagnostic.code() == ImportDiagnosticCode::UnsupportedFeature)
            .map(|diagnostic| diagnostic.location().line());
    }
    let properties = &ending[1..];
    if format == ImportFormat::Sdf {
        read_properties(&mut record, properties, cancelled)?;
    } else if let Some((line, _)) = properties.iter().find(|(_, text)| !text.trim().is_empty()) {
        return Err(fail(
            format,
            *line,
            "unexpected data after MOL record; use SDF for record fields or multiple molecules",
        ));
    }
    Ok(record)
}

fn read_properties(
    record: &mut Record,
    lines: &[Line<'_>],
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let mut rows = lines.iter();
    while let Some(&(line, header)) = rows.next() {
        check_cancelled(cancelled, line, record.format, line)?;
        if header.trim().is_empty() {
            continue;
        }
        let name = header
            .trim_start()
            .strip_prefix('>')
            .and_then(|text| {
                if let Some((_, field)) = text.split_once('<') {
                    return field.split_once('>').map(|(name, _)| name);
                }
                text.split_ascii_whitespace().find(|field| {
                    field.strip_prefix("DT").is_some_and(|number| {
                        !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                    })
                })
            })
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                fail(
                    record.format,
                    line,
                    "expected SDF data field header (> <name>)",
                )
            })?;
        let mut values = Vec::new();
        for &(line, text) in rows.by_ref().take_while(|(_, text)| !text.is_empty()) {
            check_cancelled(cancelled, line, record.format, line)?;
            values.push(text);
        }
        record.properties.push((name.to_owned(), values.join("\n")));
    }
    Ok(())
}

fn parse_v2000(
    record: &mut Record,
    body: &[Line<'_>],
    (line, counts): Line<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
    remaining_atoms: usize,
) -> Result<()> {
    let format = record.format;
    record.mdl = Some(MdlMetadata {
        version: MdlVersion::V2000,
        chiral: chiral_flag(line, field(counts, 12, 15), diagnostics),
        first_unsupported_line: None,
    });
    let atom_count: usize = parse(format, line, field(counts, 0, 3), "atom count")?;
    enforce_atom_budget(format, line, atom_count, remaining_atoms)?;
    let bond_count: usize = parse(format, line, field(counts, 3, 6), "bond count")?;
    let (atoms, remaining) = body
        .split_at_checked(atom_count)
        .ok_or_else(|| fail(format, line, "fewer atom rows than declared"))?;
    let (bonds, properties) = remaining
        .split_at_checked(bond_count)
        .ok_or_else(|| fail(format, line, "fewer bond rows than declared"))?;
    for (index, &(line, text)) in atoms.iter().enumerate() {
        let symbol = field(text, 31, 34).trim();
        if symbol.is_empty() {
            return Err(fail(format, line, "missing atom symbol"));
        }
        let mut atom = mdl_atom(
            format,
            line,
            u32::try_from(index + 1).map_err(|error| fail(format, line, error))?,
            symbol,
            [field(text, 0, 10), field(text, 10, 20), field(text, 20, 30)],
            diagnostics,
        )?;
        if let Some(code) = optional::<i8>(format, line, field(text, 36, 39), "atom charge code")? {
            atom.formal_charge = match code {
                1..=3 | 5..=7 => Some(4 - code),
                4 => {
                    unsupported(diagnostics, line, "V2000 atom-block radical");
                    None
                }
                _ => return Err(fail(format, line, "invalid V2000 atom charge code")),
            };
        }
        atom.annotation.stereo_code = optional(format, line, field(text, 39, 42), "atom parity")?;
        if optional::<i8>(format, line, field(text, 34, 36), "isotope mass difference")?.is_some() {
            unsupported(diagnostics, line, "V2000 relative isotope mass");
        }
        record.atoms.push(atom);
    }
    for &(line, text) in bonds {
        record.bonds.push(mdl_bond(
            format,
            line,
            [field(text, 0, 3), field(text, 3, 6), field(text, 6, 9)],
            optional(format, line, field(text, 9, 12), "bond stereo")?,
            diagnostics,
        )?);
    }
    let mut charge_override = false;
    for &(line, row) in properties {
        let mut fields = row.split_ascii_whitespace();
        match (fields.next(), fields.next()) {
            (Some("M"), Some(kind @ ("CHG" | "ISO"))) => {
                if kind == "CHG" && !charge_override {
                    for atom in &mut record.atoms {
                        atom.formal_charge = None;
                    }
                    charge_override = true;
                }
                let count: usize =
                    parse(format, line, fields.next().unwrap_or(""), "property count")?;
                for _ in 0..count {
                    let id: usize = parse(
                        format,
                        line,
                        fields.next().unwrap_or(""),
                        "property atom ordinal",
                    )?;
                    let atom = id
                        .checked_sub(1)
                        .and_then(|id| record.atoms.get_mut(id))
                        .ok_or_else(|| fail(format, line, "property references unknown atom"))?;
                    let value = fields.next().unwrap_or("");
                    if kind == "CHG" {
                        atom.formal_charge = Some(parse(format, line, value, "formal charge")?);
                    } else {
                        atom.annotation.isotope = Some(parse(format, line, value, "isotope mass")?);
                    }
                }
                if fields.next().is_some() {
                    return Err(fail(format, line, "extra MDL atom property fields"));
                }
            }
            (None, _) => {}
            _ => unsupported(diagnostics, line, row),
        }
    }
    Ok(())
}

fn field(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end.min(text.len())).unwrap_or("")
}

fn optional<T: Default + PartialEq + std::str::FromStr>(
    format: ImportFormat,
    line: usize,
    text: &str,
    name: &str,
) -> Result<Option<T>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let value = parse(format, line, text, name)?;
    Ok((value != T::default()).then_some(value))
}

fn chiral_flag(line: usize, value: &str, diagnostics: &mut Vec<ImportDiagnostic>) -> u8 {
    let value = value.trim();
    if let Ok(flag @ (0 | 1)) = value.parse::<u8>() {
        return flag;
    }
    if !value.is_empty() {
        unsupported(diagnostics, line, "MDL chiral flag must be 0 or 1");
    }
    0
}

fn mdl_atom(
    format: ImportFormat,
    line: usize,
    id: u32,
    symbol: &str,
    coordinates: [&str; 3],
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Atom> {
    let (element_symbol, isotope) = match symbol {
        "D" => ("H", Some(2)),
        "T" => ("H", Some(3)),
        _ => (symbol, None),
    };
    Ok(Atom {
        line,
        id,
        source_id: None,
        name: symbol.to_owned(),
        element: element(element_symbol, line, diagnostics),
        position: position(format, line, coordinates)?,
        formal_charge: None,
        residue: None,
        annotation: AtomAnnotation {
            isotope,
            ..AtomAnnotation::default()
        },
    })
}

fn mdl_bond(
    format: ImportFormat,
    line: usize,
    [first, second, source_type]: [&str; 3],
    stereo: Option<u8>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Bond> {
    let source_type = source_type.trim();
    let order = match parse::<u8>(format, line, source_type, "bond type")? {
        1 => BondOrder::Single,
        2 => BondOrder::Double,
        3 => BondOrder::Triple,
        4 => BondOrder::Aromatic,
        _ => {
            unsupported(diagnostics, line, &format!("MDL bond type {source_type}"));
            BondOrder::Unknown
        }
    };
    Ok(Bond {
        line,
        first: parse(format, line, first, "bond endpoint")?,
        second: parse(format, line, second, "bond endpoint")?,
        order,
        annotation: BondAnnotation {
            source_type: source_type.to_owned(),
            stereo_code: stereo,
        },
    })
}

fn parse_v3000(
    record: &mut Record,
    body: &[Line<'_>],
    header: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
    remaining_atoms: usize,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let format = record.format;
    let mut input = body.iter().copied().peekable();
    expect_v30(format, &mut input, header, "BEGIN CTAB")?;
    let (count_line, count_text) = v30_line(format, &mut input, header)?;
    let counts: Vec<_> = count_text.split_ascii_whitespace().collect();
    let ["COUNTS", atoms, bonds, ..] = counts.as_slice() else {
        return Err(fail(format, count_line, "expected V3000 COUNTS"));
    };
    record.mdl = Some(MdlMetadata {
        version: MdlVersion::V3000,
        chiral: chiral_flag(
            count_line,
            counts.get(5).copied().unwrap_or(""),
            diagnostics,
        ),
        first_unsupported_line: None,
    });
    let atom_count: usize = parse(format, count_line, atoms, "atom count")?;
    enforce_atom_budget(format, count_line, atom_count, remaining_atoms)?;
    let bond_count: usize = parse(format, count_line, bonds, "bond count")?;
    if atom_count > body.len() || bond_count > body.len() {
        return Err(fail(
            format,
            count_line,
            "declared counts exceed V3000 input",
        ));
    }
    expect_v30(format, &mut input, header, "BEGIN ATOM")?;
    for index in 0..atom_count {
        let (line, text) = v30_line(format, &mut input, header)?;
        check_cancelled(cancelled, index, format, line)?;
        record
            .atoms
            .push(v30_atom(format, line, &text, diagnostics)?);
    }
    expect_v30(format, &mut input, header, "END ATOM")?;
    let (mut line, mut text) = v30_line(format, &mut input, header)?;
    if text == "BEGIN BOND" {
        let mut ids = HashSet::new();
        for index in 0..bond_count {
            let (line, text) = v30_line(format, &mut input, header)?;
            check_cancelled(cancelled, index, format, line)?;
            record
                .bonds
                .push(v30_bond(format, line, &text, &mut ids, diagnostics)?);
        }
        expect_v30(format, &mut input, header, "END BOND")?;
        (line, text) = v30_line(format, &mut input, header)?;
    } else if bond_count != 0 {
        return Err(fail(format, line, "missing declared V3000 bond block"));
    }
    while text != "END CTAB" {
        let Some(block) = text.strip_prefix("BEGIN ") else {
            return Err(fail(
                format,
                line,
                "expected optional V3000 block or END CTAB",
            ));
        };
        if !matches!(block, "SGROUP" | "COLLECTION") {
            return Err(fail(
                format,
                line,
                format!("unsupported V3000 block {block}"),
            ));
        }
        unsupported(diagnostics, line, block);
        let end = format!("END {block}");
        loop {
            let (number, row) = v30_line(format, &mut input, header)?;
            check_cancelled(cancelled, number, format, number)?;
            if row == end {
                break;
            }
            if row.starts_with("END ") || row.starts_with("BEGIN ") {
                return Err(fail(format, number, format!("expected {end}")));
            }
        }
        (line, text) = v30_line(format, &mut input, header)?;
    }
    if let Some((line, _)) = input.next() {
        return Err(fail(format, line, "unexpected input after END CTAB"));
    }
    Ok(())
}

fn enforce_atom_budget(
    format: ImportFormat,
    line: usize,
    count: usize,
    remaining: usize,
) -> Result<()> {
    if count > remaining {
        return Err(fail(
            format,
            line,
            format!("input exceeds {ATOM_LIMIT} total atoms"),
        ));
    }
    Ok(())
}

fn v30_atom(
    format: ImportFormat,
    line: usize,
    text: &str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Atom> {
    let fields = v30_fields(format, line, text)?;
    let [id, symbol, x, y, z, _mapping, attributes @ ..] = fields.as_slice() else {
        return Err(fail(
            format,
            line,
            "expected V3000 atom id, symbol, XYZ, and mapping",
        ));
    };
    let mut atom = mdl_atom(
        format,
        line,
        parse(format, line, id, "atom id")?,
        symbol.trim_matches('"'),
        [x, y, z],
        diagnostics,
    )?;
    for (key, value) in v30_attributes(format, line, attributes)? {
        match key {
            "CHG" => atom.formal_charge = Some(parse(format, line, value, "formal charge")?),
            "CFG" => {
                atom.annotation.stereo_code = Some(parse(format, line, value, "atom CFG")?);
            }
            "MASS" => {
                atom.annotation.isotope = Some(parse(format, line, value, "isotope mass")?);
            }
            other => unsupported(diagnostics, line, other),
        }
    }
    Ok(atom)
}

fn v30_bond(
    format: ImportFormat,
    line: usize,
    text: &str,
    ids: &mut HashSet<u32>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Bond> {
    let fields = v30_fields(format, line, text)?;
    let [id, order, first, second, attributes @ ..] = fields.as_slice() else {
        return Err(fail(
            format,
            line,
            "expected V3000 bond id, type, and endpoints",
        ));
    };
    if !ids.insert(parse::<u32>(format, line, id, "bond id")?) {
        return Err(fail(format, line, "duplicate V3000 bond id"));
    }
    let mut stereo = None;
    for (key, value) in v30_attributes(format, line, attributes)? {
        if key == "CFG" {
            stereo = Some(parse(format, line, value, "bond CFG")?);
        } else {
            unsupported(diagnostics, line, key);
        }
    }
    mdl_bond(format, line, [first, second, order], stereo, diagnostics)
}

fn v30_attributes<'a>(
    format: ImportFormat,
    line: usize,
    values: &[&'a str],
) -> Result<Vec<(&'a str, &'a str)>> {
    let mut attributes = Vec::new();
    for value in values {
        let (key, value) = value
            .split_once('=')
            .ok_or_else(|| fail(format, line, format!("invalid V3000 attribute {value}")))?;
        if attributes.iter().any(|&(existing, _)| existing == key) {
            return Err(fail(
                format,
                line,
                format!("duplicate V3000 attribute {key}"),
            ));
        }
        attributes.push((key, value));
    }
    Ok(attributes)
}

fn v30_fields(format: ImportFormat, line: usize, text: &str) -> Result<Vec<&str>> {
    let mut fields = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut depth = 0_u32;
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| fail(format, line, "unmatched V3000 parenthesis"))?;
            }
            ch if ch.is_ascii_whitespace() && !quoted && depth == 0 => {
                if index > start {
                    fields.push(&text[start..index]);
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    if quoted || depth != 0 {
        return Err(fail(format, line, "unterminated V3000 quote or list"));
    }
    if start < text.len() {
        fields.push(&text[start..]);
    }
    Ok(fields)
}

fn expect_v30<'a>(
    format: ImportFormat,
    input: &mut Peekable<impl Iterator<Item = Line<'a>>>,
    header: usize,
    expected: &str,
) -> Result<()> {
    let (line, actual) = v30_line(format, input, header)?;
    if actual != expected {
        return Err(fail(
            format,
            line,
            format!("expected {expected}, found {actual}"),
        ));
    }
    Ok(())
}

fn v30_line<'a>(
    format: ImportFormat,
    input: &mut Peekable<impl Iterator<Item = Line<'a>>>,
    header: usize,
) -> Result<(usize, String)> {
    let (first, _) = input
        .peek()
        .copied()
        .ok_or_else(|| fail(format, header, "truncated V3000 block"))?;
    let mut combined = String::new();
    loop {
        let (line, text) = input
            .next()
            .ok_or_else(|| fail(format, first, "truncated V3000 continuation"))?;
        let text = text
            .strip_prefix("M  V30 ")
            .ok_or_else(|| fail(format, line, "expected M  V30 record"))?
            .trim_end();
        if let Some(prefix) = text.strip_suffix('-') {
            combined.push_str(prefix);
        } else {
            combined.push_str(text);
            return Ok((first, combined.trim().to_owned()));
        }
    }
}
