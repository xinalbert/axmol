//! Plain XYZ records. An atom index is meaningful only within its own record.

use axmol_core::Element;

use super::{Atom, AtomAnnotation, CoordinateDimension, Record, Result, fail, position};
use crate::{ImportFormat, ImportResult};

const FORMAT: ImportFormat = ImportFormat::Xyz;

/// Imports plain XYZ records with element symbols and Cartesian coordinates in angstroms.
///
/// Each block produces an independent structure with one frame. The title is
/// preserved, and the topology has no file-supplied bonds.
///
/// # Errors
///
/// Returns a line-specific error for malformed, truncated or unsupported input.
pub fn import_xyz_text(text: &str) -> Result<ImportResult> {
    let mut lines = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .enumerate()
        .map(|(offset, text)| (offset + 1, text));
    let mut structures = Vec::new();
    while let Some((line, count_text)) = lines.find(|(_, text)| !text.trim().is_empty()) {
        let count = count_text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| fail(FORMAT, line, "expected a positive atom count"))?;
        let (_, title) = lines
            .next()
            .ok_or_else(|| fail(FORMAT, line + 1, "missing title line"))?;
        if title
            .split_whitespace()
            .any(|part| part.starts_with("Properties="))
        {
            return Err(fail(FORMAT, line + 1, "extended XYZ is not supported"));
        }
        let mut record = Record::new(FORMAT, line, "");
        title.clone_into(&mut record.name);
        record.dimension = Some(CoordinateDimension::Three);
        for (atom_line, id) in (line + 2..).zip(1..=count) {
            let (_, row) = lines
                .next()
                .ok_or_else(|| fail(FORMAT, atom_line, format!("missing atom {id} of {count}")))?;
            let (symbol, element, fields) = atom_fields(row).ok_or_else(|| {
                fail(
                    FORMAT,
                    atom_line,
                    "expected an element symbol and three coordinates",
                )
            })?;
            record.atoms.push(Atom {
                line: atom_line,
                id,
                source_id: None,
                name: symbol.to_owned(),
                element,
                position: position(FORMAT, atom_line, fields)?,
                formal_charge: None,
                residue: None,
                annotation: AtomAnnotation::default(),
            });
        }
        structures.push(record.normalize()?);
    }
    if structures.is_empty() {
        return Err(fail(FORMAT, 1, "expected at least one XYZ record"));
    }
    Ok(ImportResult::new(structures, Vec::new()))
}

fn atom_fields(row: &str) -> Option<(&str, Element, [&str; 3])> {
    let mut fields = row.split_whitespace();
    let symbol = fields.next()?;
    let element = Element::from_symbol(symbol)?;
    let xyz = [fields.next()?, fields.next()?, fields.next()?];
    fields.next().is_none().then_some((symbol, element, xyz))
}

pub(crate) fn has_signature(text: &str) -> bool {
    let mut lines = text.lines().skip_while(|line| line.trim().is_empty());
    lines
        .next()
        .is_some_and(|line| line.trim().parse::<u32>().is_ok_and(|n| n > 0))
        && lines.nth(1).is_some_and(|row| {
            atom_fields(row).is_some_and(|(_, _, xyz)| position(FORMAT, 3, xyz).is_ok())
        })
}
