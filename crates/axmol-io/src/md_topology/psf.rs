//! PSF atom, segment, residue, charge, and covalent bond tables.

use std::collections::HashMap;

use axmol_core::ResidueNumber;

use super::{Atom, ParseResult, Residue, Source, checkpoint, finite, infer_element};

pub(super) fn parse<'a>(text: &'a str, cancelled: &impl Fn() -> bool) -> ParseResult<Source<'a>> {
    let mut lines = text.lines().enumerate();
    let (_, header) = lines.next().ok_or("empty PSF file")?;
    if header.split_whitespace().next() != Some("PSF") {
        return Err("expected a PSF header".into());
    }
    let (atom_row, count) = section(&mut lines, "NATOM", cancelled)?;
    if count == 0 || count > text.len() {
        return Err(format!(
            "line {}: invalid PSF atom count {count}",
            atom_row + 1
        ));
    }
    // Grow from actual rows so a corrupt count cannot reserve an arbitrary table.
    let mut atoms = Vec::new();
    let mut residues = Vec::new();
    let mut residue_indices = HashMap::new();
    let mut indices = HashMap::new();
    for index in 0..count {
        checkpoint(index, cancelled)?;
        let (line, row) = lines.next().ok_or("truncated NATOM table")?;
        let error = |message: &str| format!("line {} (NATOM): {message}", line + 1);
        let mut fields = row.split_whitespace();
        let [serial, segment, number, label, name, kind, charge, mass] =
            std::array::from_fn(|_| fields.next().unwrap_or_default());
        if [segment, number, label, name, kind, charge, mass].contains(&"") {
            return Err(error(
                "expected atom ID, segment, residue ID/name, atom name/type, charge and mass",
            ));
        }
        let serial = serial
            .parse::<i32>()
            .ok()
            .filter(|&value| value > 0)
            .ok_or_else(|| error("invalid atom ID"))?;
        if indices.insert(serial, index).is_some() {
            return Err(error("duplicate atom ID"));
        }
        let mass = finite(mass).map_err(|err| error(&err))?;
        if mass < 0.0 {
            return Err(error("negative mass"));
        }
        let (residue, existing) = *residue_indices.entry((segment, number)).or_insert_with(|| {
            let index = residues.len();
            residues.push(Residue {
                segment: Some(segment),
                number: ResidueNumber::new(number),
                name: label,
            });
            (index, label)
        });
        if label != existing {
            return Err(error(
                "conflicting names for the same segment and residue ID",
            ));
        }
        atoms.push(Atom {
            name,
            kind,
            residue,
            serial,
            charge: finite(charge).map_err(|err| error(&err))?,
            element: infer_element(label, name, mass),
        });
    }

    let bonds = parse_bonds(lines, &indices, cancelled)?;
    Ok(Source {
        atoms,
        residues,
        bonds,
        name: "",
        periodic: false,
    })
}

fn parse_bonds<'a>(
    mut lines: impl Iterator<Item = (usize, &'a str)>,
    indices: &HashMap<i32, usize>,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<[usize; 2]>> {
    let (_, count) = section(&mut lines, "NBOND", cancelled)?;
    let expected = count.checked_mul(2).ok_or("PSF bond count overflow")?;
    let mut bonds = Vec::new();
    let mut first = None;
    let mut read = 0;
    for (line, row) in lines {
        checkpoint(line, cancelled)?;
        if row.contains('!') {
            break;
        }
        for field in row.split_whitespace() {
            if read == expected {
                return Err(format!("line {}: extra NBOND atom IDs", line + 1));
            }
            let index = field
                .parse::<i32>()
                .ok()
                .and_then(|serial| indices.get(&serial).copied())
                .ok_or_else(|| {
                    format!(
                        "line {}: NBOND references unknown atom ID {field:?}",
                        line + 1
                    )
                })?;
            if let Some(a) = first.take() {
                bonds.push([a, index]);
            } else {
                first = Some(index);
            }
            read += 1;
        }
    }
    if read != expected {
        return Err(format!("NBOND lists {read} atom IDs, expected {expected}"));
    }
    Ok(bonds)
}

fn section<'a>(
    lines: &mut impl Iterator<Item = (usize, &'a str)>,
    name: &str,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<(usize, usize)> {
    for (line, row) in lines {
        checkpoint(line, cancelled)?;
        let Some((count, section)) = row.split_once('!') else {
            continue;
        };
        if section.trim_start().split([':', ' ', '\t']).next() == Some(name) {
            return Ok((
                line,
                count
                    .trim()
                    .parse()
                    .map_err(|_| format!("line {}: invalid {name} count", line + 1))?,
            ));
        }
    }
    Err(format!("missing PSF {name} section"))
}
