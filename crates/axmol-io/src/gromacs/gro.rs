//! GROMACS fixed-column coordinate snapshots.

use std::{error::Error, fmt, str::FromStr};

use axmol_core::{
    AtomMask, AtomSpec, ChainSpec, CoordinateFrame, Element, FrameProperties, ResidueNumber,
    ResidueSpec, SourceAtomIdentifiers, Topology, TopologyBuilder, UnitCell,
};

use crate::gromacs::{ANGSTROM_PER_NM, unit_cell_nm};
use crate::{
    AtomAnnotation, CoordinateDimension, ImportDiagnostic, ImportDiagnosticCode, ImportFormat,
    ImportProvenance, ImportResult, ImportedStructure, RecordMetadata,
};

const ID_COLUMNS: usize = 20;

/// A GRO snapshot error at a one-based input line.
#[derive(Debug)]
pub struct GroImportError {
    line: usize,
    message: String,
    pub(crate) cancelled: bool,
}

impl fmt::Display for GroImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "GRO line {}: {}", self.line, self.message)
    }
}

impl Error for GroImportError {}

fn fail(line: usize, message: impl fmt::Display) -> GroImportError {
    GroImportError {
        line,
        message: message.to_string(),
        cancelled: false,
    }
}

pub(super) struct AtomRow<'a> {
    pub(super) residue_number: &'a str,
    pub(super) residue_name: &'a str,
    pub(super) atom_name: &'a str,
    pub(super) serial: i32,
    position: [f64; 3],
    width: usize,
    has_velocity: bool,
}

pub(super) struct Snapshot<'a> {
    pub(super) title: &'a str,
    pub(super) rows: Vec<AtomRow<'a>>,
    cell: Option<UnitCell>,
}

/// Imports one GRO snapshot, keeping atom rows in file order.
///
/// The adapter converts coordinates and box lengths from nm to angstroms,
/// validates optional velocity fields, and retains the title and optional time.
///
/// # Errors
///
/// Returns a line-specific error for invalid/truncated snapshots, unsupported
/// boxes, and additional frames.
pub fn import_gro_text(text: &str) -> Result<ImportResult, GroImportError> {
    import_cancellable(text, &|| false)
}

pub(crate) fn import_cancellable(
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, GroImportError> {
    normalize(&parse_snapshot(text, cancelled)?, cancelled)
}

pub(super) fn parse_snapshot<'a>(
    text: &'a str,
    cancelled: &impl Fn() -> bool,
) -> Result<Snapshot<'a>, GroImportError> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    let title = lines.next().ok_or_else(|| fail(1, "missing title line"))?;
    let count = atom_count(lines.next().unwrap_or_default())
        .ok_or_else(|| fail(2, "expected a positive atom count"))?;
    let mut rows = Vec::new();
    for index in 0..count {
        let line = index + 3;
        if index % 1024 == 0 && cancelled() {
            return Err(GroImportError {
                cancelled: true,
                ..fail(line, "import cancelled")
            });
        }
        let source = lines.next().ok_or_else(|| fail(line, "missing atom row"))?;
        let row = parse_atom(source).map_err(|message| fail(line, message))?;
        if rows
            .first()
            .is_some_and(|first: &AtomRow<'_>| row.width != first.width)
        {
            return Err(fail(
                line,
                "coordinate precision differs from the first atom row",
            ));
        }
        rows.push(row);
    }
    let box_line = count + 3;
    let cell =
        parse_box(lines.next().unwrap_or_default()).map_err(|message| fail(box_line, message))?;
    if let Some((offset, _)) = lines.enumerate().find(|(_, line)| !line.trim().is_empty()) {
        return Err(fail(
            box_line + 1 + offset,
            "expected end of file after the first snapshot",
        ));
    }
    Ok(Snapshot { title, rows, cell })
}

pub(crate) fn has_signature(text: &str) -> bool {
    let mut lines = text.lines().skip(1);
    lines.next().and_then(atom_count).is_some()
        && lines.next().is_some_and(|line| parse_atom(line).is_ok())
}

fn atom_count(line: &str) -> Option<usize> {
    let count: usize = line.trim().parse().ok()?;
    (count > 0 && count <= usize::MAX - 3).then_some(count)
}

fn parse_atom(source: &str) -> Result<AtomRow<'_>, &'static str> {
    if !source.is_ascii() || source.len() < ID_COLUMNS {
        return Err("expected ASCII fixed-column atom row");
    }
    let residue_number = source[..5].trim();
    residue_number
        .parse::<i32>()
        .map_err(|_| "invalid residue number")?;
    let residue_name = source[5..10].trim();
    let atom_name = source[10..15].trim();
    if residue_name.is_empty() || atom_name.is_empty() {
        return Err("expected residue and atom names");
    }
    let serial = source[15..20]
        .trim()
        .parse()
        .map_err(|_| "invalid atom number")?;
    let fields = source[ID_COLUMNS..].trim_end();
    let mut decimal_points = fields.match_indices('.').map(|(offset, _)| offset);
    let first = decimal_points
        .next()
        .ok_or("missing coordinate decimal point")?;
    let second = decimal_points
        .next()
        .ok_or("missing coordinate decimal point")?;
    let width = second - first;
    let decimals = width
        .checked_sub(5)
        .filter(|&count| count > 0)
        .ok_or("invalid fixed-column coordinate width")?;
    let atom_end = width.checked_mul(3).ok_or("coordinate row is too wide")?;
    let coordinates = fields
        .get(..atom_end)
        .ok_or("truncated coordinate triplet")?;
    let position = triplet(coordinates, width, decimals)?.map(|value| value * ANGSTROM_PER_NM);
    if !position.iter().all(|value| value.is_finite()) {
        return Err("converted coordinates must be finite");
    }
    let velocity = &fields[atom_end..];
    if !velocity.is_empty() {
        triplet(velocity, width, decimals + 1).map_err(|_| "invalid velocity triplet")?;
    }
    Ok(AtomRow {
        residue_number,
        residue_name,
        atom_name,
        serial,
        position,
        width,
        has_velocity: !velocity.is_empty(),
    })
}

fn triplet(fields: &str, width: usize, decimals: usize) -> Result<[f64; 3], &'static str> {
    if fields.len() != 3 * width {
        return Err("expected three fixed-width fields");
    }
    let mut values = [0.0; 3];
    for (axis, value) in values.iter_mut().enumerate() {
        let field = fields[axis * width..(axis + 1) * width].trim_start();
        let (_, fraction) = field.split_once('.').ok_or("missing decimal point")?;
        if fraction.len() != decimals || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("inconsistent coordinate precision");
        }
        *value = finite_number(field).ok_or("expected finite numeric field")?;
    }
    Ok(values)
}

fn finite_number(text: &str) -> Option<f64> {
    let value = f64::from_str(text).ok()?;
    value.is_finite().then_some(value)
}

fn parse_box(line: &str) -> Result<Option<UnitCell>, String> {
    let mut fields = [0.0; 9];
    let mut count = 0;
    for field in line.split_whitespace() {
        let value = fields
            .get_mut(count)
            .ok_or("expected three or nine box values")?;
        *value = finite_number(field).ok_or("expected finite box values")?;
        count += 1;
    }
    if count != 3 && count != 9 {
        return Err("expected three or nine box values".into());
    }
    let [ax, by, cz, ay, az, bx, bz, cx, cy] = fields;
    unit_cell_nm([[ax, ay, az], [bx, by, bz], [cx, cy, cz]])
}

fn normalize(
    snapshot: &Snapshot<'_>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, GroImportError> {
    let mut builder = TopologyBuilder::new();
    let chain = builder
        .add_chain(ChainSpec {
            auth_asym_id: None,
            label_asym_id: None,
        })
        .map_err(|error| fail(1, error))?;
    let mut previous = None;
    let mut first_unknown = None;
    let mut unknown_count = 0;
    for (index, row) in snapshot.rows.iter().enumerate() {
        let line = index + 3;
        if index % 1024 == 0 && cancelled() {
            return Err(GroImportError {
                cancelled: true,
                ..fail(line, "import cancelled")
            });
        }
        let identity = (row.residue_number, row.residue_name);
        let residue = if let Some((prior_identity, key)) = previous
            && identity == prior_identity
        {
            key
        } else {
            let key = builder
                .add_residue(ResidueSpec {
                    chain,
                    name: row.residue_name.to_owned(),
                    auth_sequence: Some(ResidueNumber::new(row.residue_number)),
                    label_sequence: None,
                    insertion_code: None,
                })
                .map_err(|error| fail(line, error))?;
            previous = Some((identity, key));
            key
        };
        let element = infer_element(row.residue_name, row.atom_name);
        if element == Element::UNKNOWN {
            first_unknown.get_or_insert(line);
            unknown_count += 1;
        }
        builder
            .add_atom(AtomSpec {
                residue,
                name: row.atom_name.to_owned(),
                element,
                alternate_location: None,
                formal_charge: None,
                source_ids: SourceAtomIdentifiers {
                    serial: Some(row.serial),
                    file_atom_id: None,
                },
            })
            .map_err(|error| fail(line, error))?;
    }
    let topology = builder.build().map_err(|error| fail(2, error))?;
    let (frame, mut diagnostics) = snapshot.frame(&topology)?;
    if let Some(line) = first_unknown {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement,
            line,
            format!("GRO atom names did not identify elements for {unknown_count} atoms"),
        ));
    }
    let mut structure = ImportedStructure::new(
        topology,
        vec![frame],
        ImportProvenance::new(ImportFormat::Gro, vec![None]),
    );
    structure.record = Some(RecordMetadata {
        name: snapshot.title.to_owned(),
        dimension: Some(CoordinateDimension::Three),
        properties: Vec::new(),
        atoms: vec![AtomAnnotation::default(); snapshot.rows.len()],
        bonds: Vec::new(),
    });
    Ok(ImportResult::new(vec![structure], diagnostics))
}

impl Snapshot<'_> {
    pub(super) fn frame(
        &self,
        topology: &Topology,
    ) -> Result<(CoordinateFrame, Vec<ImportDiagnostic>), GroImportError> {
        let mut frame = CoordinateFrame::new(
            topology,
            self.rows.iter().map(|row| row.position).collect(),
            AtomMask::all(self.rows.len()),
            FrameProperties::empty(),
        )
        .map_err(|error| fail(3, error))?;
        if let Some(cell) = self.cell {
            frame = frame.with_unit_cell(cell);
        }
        let mut diagnostics = Vec::new();
        if let Some(time_ps) = title_time(self.title, &mut diagnostics) {
            frame = frame
                .with_time_ps(time_ps)
                .map_err(|error| fail(1, error))?;
        }
        if let Some(index) = self.rows.iter().position(|row| row.has_velocity) {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnsupportedFeature,
                index + 3,
                "GRO velocities are not retained",
            ));
        }
        Ok((frame, diagnostics))
    }
}

fn title_time(title: &str, diagnostics: &mut Vec<ImportDiagnostic>) -> Option<f64> {
    let (offset, _) = title
        .match_indices("t=")
        .find(|&(offset, _)| offset == 0 || title[..offset].ends_with(char::is_whitespace))?;
    let time_ps = title[offset + 2..]
        .split_whitespace()
        .next()
        .and_then(finite_number);
    if time_ps.is_none() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::InvalidOptionalField,
            1,
            "invalid GRO title time in ps",
        ));
    }
    time_ps
}

pub(crate) fn infer_element(residue: &str, atom: &str) -> Element {
    let residue = residue.to_ascii_uppercase();
    let atom = atom.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let initial = atom.get(..1).unwrap_or_default().to_ascii_uppercase();
    let standard_residue = matches!(
        residue.as_str(),
        "ALA"
            | "ARG"
            | "ASN"
            | "ASP"
            | "CYS"
            | "GLN"
            | "GLU"
            | "GLY"
            | "HIS"
            | "ILE"
            | "LEU"
            | "LYS"
            | "MET"
            | "PHE"
            | "PRO"
            | "SER"
            | "THR"
            | "TRP"
            | "TYR"
            | "VAL"
            | "A"
            | "C"
            | "G"
            | "U"
            | "T"
            | "DA"
            | "DC"
            | "DG"
            | "DT"
            | "DU"
    );
    let is_water = matches!(residue.as_str(), "SOL" | "HOH" | "WAT" | "WATER");
    let symbol = if (standard_residue
        && matches!(initial.as_str(), "C" | "H" | "N" | "O" | "P" | "S"))
        || (is_water && matches!(initial.as_str(), "H" | "O"))
    {
        initial.as_str()
    } else if matches!(residue.as_str(), "NA" | "CL" | "CA" | "MG" | "K" | "ZN")
        && atom.eq_ignore_ascii_case(&residue)
    {
        atom
    } else {
        numbered_element_symbol(atom)
    };
    Element::from_symbol(symbol).unwrap_or(Element::UNKNOWN)
}

fn numbered_element_symbol(atom: &str) -> &str {
    // Ligand atom labels commonly use C12, O3x, or Cl1. Keep ambiguous
    // all-uppercase prefixes such as CA and HG on the unknown-element path.
    let prefix_end = atom
        .find(|ch: char| ch.is_ascii_digit())
        .unwrap_or(atom.len());
    let (prefix, number) = atom.split_at(prefix_end);
    let suffix = number.trim_start_matches(|ch: char| ch.is_ascii_digit());
    if suffix.len() > 1 || !suffix.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return "";
    }
    match prefix.as_bytes() {
        [symbol] if symbol.is_ascii_alphabetic() => prefix,
        [first, second]
            if !number.is_empty()
                && first.is_ascii_uppercase()
                && (second.is_ascii_lowercase() || matches!(prefix, "CL" | "BR")) =>
        {
            prefix
        }
        _ => "",
    }
}
