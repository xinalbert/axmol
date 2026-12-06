//! Tagged AMBER topology and fixed-width ASCII restart fields.

use std::{collections::HashMap, str::FromStr};

use axmol_core::{
    AtomMask, CoordinateFrame, Element, FrameProperties, ResidueNumber, Topology, UnitCell,
};

use super::{
    Atom, ParseResult, Residue, Source, checkpoint, count_mismatch, finite, infer_element,
};

const AMBER_CHARGE_SCALE: f64 = 18.2223;
// Tagged AMBER topologies currently use up to 32 entries, including NCOPY.
const MAX_POINTER_FIELDS: usize = 128;

pub(super) fn parse<'a>(text: &'a str, cancelled: &impl Fn() -> bool) -> ParseResult<Source<'a>> {
    let sections = sections(text, cancelled)?;
    if sections.contains_key("CTITLE") || sections.contains_key("CHARMM_FORCE_FIELD") {
        return Err("CHAMBER parameter topologies require a separate adapter".into());
    }
    let ptr = numbers::<usize>(
        fields(&sections, "POINTERS", "I", MAX_POINTER_FIELDS, cancelled)?,
        "POINTERS",
    )?;
    let pointer = |index| ptr.get(index).copied().ok_or("incomplete AMBER POINTERS");
    let natom = pointer(0)?;
    let nres = pointer(11)?;
    let ifbox = pointer(27)?;
    if natom == 0 || nres == 0 || nres > natom || ifbox > 3 {
        return Err("invalid AMBER atom count, residue count, or IFBOX".into());
    }

    let names = required(&sections, "ATOM_NAME", "A", natom, cancelled)?;
    let kinds = required(&sections, "AMBER_ATOM_TYPE", "A", natom, cancelled)?;
    let charges = required(&sections, "CHARGE", "EDF", natom, cancelled)?;
    let masses = required(&sections, "MASS", "EDF", natom, cancelled)?;
    let atomic_numbers = sections
        .contains_key("ATOMIC_NUMBER")
        .then(|| {
            required(&sections, "ATOMIC_NUMBER", "I", natom, cancelled)
                .and_then(|values| numbers::<i32>(values, "ATOMIC_NUMBER"))
        })
        .transpose()?;
    let labels = required(&sections, "RESIDUE_LABEL", "A", nres, cancelled)?;
    let starts = numbers::<usize>(
        required(&sections, "RESIDUE_POINTER", "I", nres, cancelled)?,
        "RESIDUE_POINTER",
    )?;
    if starts[0] != 1
        || starts[nres - 1] > natom
        || starts.windows(2).any(|range| range[0] >= range[1])
    {
        return Err("RESIDUE_POINTER must start at 1 and increase within the atom table".into());
    }
    let residues = labels
        .into_iter()
        .enumerate()
        .map(|(index, name)| Residue {
            name,
            segment: None,
            number: ResidueNumber::new((index + 1).to_string()),
        })
        .collect::<Vec<_>>();
    let mut atoms = Vec::with_capacity(natom);
    let mut residue = 0;
    for index in 0..natom {
        checkpoint(index, cancelled)?;
        if starts.get(residue + 1) == Some(&(index + 1)) {
            residue += 1;
        }
        let mass =
            finite(masses[index]).map_err(|error| format!("MASS row {}: {error}", index + 1))?;
        if mass < 0.0 {
            return Err(format!("MASS row {}: negative mass", index + 1));
        }
        let element = match atomic_numbers.as_ref().map(|values| values[index]) {
            Some(0 | -1) => Element::UNKNOWN,
            Some(n) => u8::try_from(n)
                .ok()
                .and_then(|number| Element::from_atomic_number(number).ok())
                .ok_or_else(|| format!("ATOMIC_NUMBER row {}: invalid number {n}", index + 1))?,
            None => infer_element(residues[residue].name, names[index], mass),
        };
        atoms.push(Atom {
            name: names[index],
            kind: kinds[index],
            residue,
            serial: i32::try_from(index + 1).map_err(|_| "AMBER atom ID overflow")?,
            charge: finite(charges[index])
                .map_err(|error| format!("CHARGE row {}: {error}", index + 1))?
                / AMBER_CHARGE_SCALE,
            element,
        });
    }

    let bonds = parse_bonds(&sections, natom, pointer(2)?, pointer(3)?, cancelled)?;
    let name = sections
        .get("TITLE")
        .and_then(|rows| rows.iter().find(|row| !row.starts_with('%')))
        .map_or("", |row| row.trim());
    Ok(Source {
        atoms,
        residues,
        bonds,
        name,
        periodic: ifbox != 0,
    })
}

fn parse_bonds(
    sections: &HashMap<&str, Vec<&str>>,
    natom: usize,
    with_hydrogen: usize,
    without_hydrogen: usize,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<[usize; 2]>> {
    let mut bonds = Vec::new();
    for (name, count) in [
        ("BONDS_INC_HYDROGEN", with_hydrogen),
        ("BONDS_WITHOUT_HYDROGEN", without_hydrogen),
    ] {
        let values = numbers::<usize>(
            required(
                sections,
                name,
                "I",
                count.checked_mul(3).ok_or("AMBER bond count overflow")?,
                cancelled,
            )?,
            name,
        )?;
        for (index, triple) in values.chunks_exact(3).enumerate() {
            checkpoint(index, cancelled)?;
            let [a, b, parameter] = [triple[0], triple[1], triple[2]];
            if !a.is_multiple_of(3)
                || !b.is_multiple_of(3)
                || a / 3 >= natom
                || b / 3 >= natom
                || parameter == 0
            {
                return Err(format!(
                    "{name} bond {}: invalid atom offset or parameter index",
                    index + 1
                ));
            }
            bonds.push([a / 3, b / 3]);
        }
    }
    Ok(bonds)
}

fn sections<'a>(
    text: &'a str,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<HashMap<&'a str, Vec<&'a str>>> {
    let mut lines = text.lines().enumerate();
    if !lines
        .next()
        .is_some_and(|(_, line)| line.starts_with("%VERSION"))
    {
        return Err("expected a tagged AMBER topology starting with %VERSION".into());
    }
    let mut sections = HashMap::new();
    let mut active = None;
    for (index, line) in lines {
        checkpoint(index, cancelled)?;
        if let Some(flag) = line.strip_prefix("%FLAG ") {
            let flag = flag.trim();
            match sections.entry(flag) {
                std::collections::hash_map::Entry::Vacant(entry) if !flag.is_empty() => {
                    active = Some(flag);
                    entry.insert(Vec::new());
                }
                _ => {
                    return Err(format!(
                        "line {}: empty or duplicate %FLAG {flag}",
                        index + 1
                    ));
                }
            }
        } else if !line.starts_with("%COMMENT") {
            if let Some(rows) = active.and_then(|flag| sections.get_mut(flag)) {
                rows.push(line);
            } else if !line.trim().is_empty() {
                return Err(format!("line {}: expected a %FLAG section", index + 1));
            }
        }
    }
    Ok(sections)
}

fn required<'a>(
    sections: &HashMap<&'a str, Vec<&'a str>>,
    name: &str,
    kinds: &str,
    count: usize,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<&'a str>> {
    let values = fields(sections, name, kinds, count, cancelled)?;
    if values.len() != count {
        return Err(format!(
            "{name} has {} fields, expected {count}",
            values.len()
        ));
    }
    Ok(values)
}

fn fields<'a>(
    sections: &HashMap<&'a str, Vec<&'a str>>,
    name: &str,
    kinds: &str,
    max_fields: usize,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<Vec<&'a str>> {
    let rows = sections
        .get(name)
        .ok_or_else(|| format!("missing %FLAG {name}"))?;
    let mut rows = rows.iter().filter(|row| !row.trim().is_empty());
    let invalid_format = || format!("{name}: unsupported %FORMAT descriptor");
    let descriptor = rows
        .next()
        .and_then(|row| row.strip_prefix("%FORMAT("))
        .and_then(|row| row.trim_end().strip_suffix(')'))
        .ok_or_else(invalid_format)?
        .trim()
        .to_ascii_uppercase();
    let kind_index = descriptor
        .find(|ch: char| ch.is_ascii_alphabetic())
        .ok_or_else(invalid_format)?;
    let (repeat, field) = descriptor.split_at(kind_index);
    let repeat = if repeat.is_empty() {
        1
    } else {
        repeat.parse::<usize>().map_err(|_| invalid_format())?
    };
    let kind = field.as_bytes()[0] as char;
    let (width, precision) = field[1..]
        .split_once('.')
        .map_or((&field[1..], None), |(w, p)| (w, Some(p)));
    let width = width.parse::<usize>().map_err(|_| invalid_format())?;
    if repeat == 0
        || width == 0
        || !kinds.contains(kind)
        || precision.is_some_and(|part| part.parse::<usize>().is_err())
    {
        return Err(invalid_format());
    }
    let mut values = Vec::new();
    for (index, row) in rows.enumerate() {
        checkpoint(index, cancelled)?;
        // Space padding at the end of the line is allowed, including in A fields.
        let row = row.trim_end();
        let field_count = row.len().div_ceil(width);
        if !row.is_ascii() || field_count > repeat {
            return Err(format!(
                "{name} data row {} does not match %FORMAT",
                index + 1
            ));
        }
        if field_count > max_fields - values.len() {
            return Err(format!("{name} has more than {max_fields} fields"));
        }
        for start in (0..row.len()).step_by(width) {
            let value = row[start..start.saturating_add(width).min(row.len())].trim();
            if value.is_empty() {
                return Err(format!("{name} data row {} has an empty field", index + 1));
            }
            values.push(value);
        }
    }
    Ok(values)
}

fn numbers<T: FromStr>(values: Vec<&str>, name: &str) -> ParseResult<Vec<T>> {
    values
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            value
                .parse()
                .map_err(|_| format!("{name} field {}: invalid integer {value:?}", i + 1))
        })
        .collect()
}

pub(super) fn snapshot(
    text: &str,
    topology: &Topology,
    periodic: bool,
    cancelled: &impl Fn() -> bool,
) -> ParseResult<(CoordinateFrame, bool)> {
    let mut lines = text.trim_end().lines();
    lines.next().ok_or("missing AMBER restart title")?;
    let mut header = lines
        .next()
        .ok_or("missing AMBER restart atom count")?
        .split_whitespace();
    let count = header
        .next()
        .and_then(|field| field.parse::<usize>().ok())
        .ok_or("line 2: invalid AMBER restart atom count")?;
    if count != topology.atom_count() {
        return Err(count_mismatch(topology.atom_count(), count));
    }
    let time = header
        .next()
        .map(finite)
        .transpose()
        .map_err(|err| format!("line 2: {err}"))?;
    if header.next().is_some() {
        return Err("line 2: expected atom count and optional time".into());
    }
    let mut positions = Vec::with_capacity(count);
    for row in 0..count.div_ceil(2) {
        checkpoint(row, cancelled)?;
        let atoms_on_row = (count - row * 2).min(2);
        let values = restart_row(lines.next(), atoms_on_row * 3, row + 3)?;
        positions.extend(values.chunks_exact(3).map(|xyz| [xyz[0], xyz[1], xyz[2]]));
    }
    let tail: Vec<_> = lines.take(count.div_ceil(2) + 2).collect();
    let box_rows = usize::from(periodic);
    let velocity_rows = count.div_ceil(2);
    let has_velocities = match tail.len() {
        len if len == box_rows => false,
        len if len == velocity_rows + box_rows => true,
        _ => {
            return Err(
                "unexpected AMBER restart layout for coordinates, velocities, and IFBOX".into(),
            );
        }
    };
    if has_velocities {
        for (row, line) in tail[..velocity_rows].iter().enumerate() {
            checkpoint(row, cancelled)?;
            restart_row(
                Some(line),
                (count - row * 2).min(2) * 3,
                velocity_rows + row + 3,
            )?;
        }
    }
    let mut frame = CoordinateFrame::new(
        topology,
        positions,
        AtomMask::all(count),
        FrameProperties::default(),
    )
    .map_err(|error| error.to_string())?;
    if periodic {
        let field = restart_row(
            tail.last().copied(),
            6,
            velocity_rows * (1 + usize::from(has_velocities)) + 3,
        )?;
        let cell = UnitCell::new(
            [field[0], field[1], field[2]],
            [field[3], field[4], field[5]],
        )
        .map_err(|error| format!("AMBER restart box: {error}"))?;
        frame = frame.with_unit_cell(cell);
    }
    if let Some(time) = time {
        frame = frame
            .with_time_ps(time)
            .map_err(|error| error.to_string())?;
    }
    Ok((frame, has_velocities))
}

fn restart_row(line: Option<&str>, count: usize, number: usize) -> ParseResult<Vec<f64>> {
    let row = line
        .ok_or_else(|| format!("line {number}: truncated AMBER restart"))?
        .trim_end();
    if !row.is_ascii() || row.len() != count * 12 {
        return Err(format!(
            "line {number}: expected {count} AMBER restart fields of width 12"
        ));
    }
    (0..count)
        .map(|index| {
            finite(&row[index * 12..(index + 1) * 12])
                .map_err(|error| format!("line {number}: {error}"))
        })
        .collect()
}
