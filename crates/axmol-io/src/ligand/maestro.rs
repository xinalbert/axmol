//! Maestro full connection tables. Coordinates are Cartesian angstroms.

use std::{borrow::Cow, collections::HashMap, hash::Hash};

use axmol_core::{
    AtomMask, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainSpec, CoordinateFrame,
    Element, FrameProperties, ResidueNumber, ResidueSpec, TopologyBuilder,
};

use super::{Result, fail, parse, position};
use crate::{
    AtomAnnotation, BondAnnotation, CoordinateDimension, CoordinateRecord, ImportDiagnostic,
    ImportFormat, ImportProvenance, ImportResult, ImportedStructure, PartialChargeSource,
    RecordMetadata, TEXT_BYTE_LIMIT,
};

const FORMAT: ImportFormat = ImportFormat::Maestro;
const ATOM_LIMIT: usize = 2_000_000;
const BOND_ROW_LIMIT: usize = 8_000_000;
const RECORD_LIMIT: usize = 10_000;
const VERSION_FIELD: &str = "s_m_m2io_version";

struct Token<'a> {
    line: usize,
    text: Cow<'a, str>,
    quoted: bool,
}

impl Token<'_> {
    fn is(&self, text: &str) -> bool {
        !self.quoted && self.text == text
    }

    fn is_property(&self) -> bool {
        !self.quoted && matches!(self.text.as_bytes(), [b'b' | b'i' | b'r' | b's', b'_', ..])
    }
}

struct Scanner<'a, 'c> {
    rest: &'a str,
    line: usize,
    cancelled: &'c dyn Fn() -> bool,
}

impl<'a> Scanner<'a, '_> {
    fn take(&mut self, len: usize) -> &'a str {
        let (token, rest) = self.rest.split_at(len);
        self.rest = rest;
        self.line += token.bytes().filter(|&byte| byte == b'\n').count();
        token
    }

    fn next(&mut self, value: bool) -> Result<Option<Token<'a>>> {
        loop {
            if (self.cancelled)() {
                return Err(fail(FORMAT, self.line, "import cancelled"));
            }
            let trimmed = self
                .rest
                .trim_start_matches(|c: char| c.is_ascii_whitespace());
            self.take(self.rest.len() - trimmed.len());
            let Some(comment) = self.rest.strip_prefix('#') else {
                break;
            };
            let end = comment
                .find('#')
                .ok_or_else(|| fail(FORMAT, self.line, "unterminated # comment"))?;
            self.take(end + 2);
        }
        if self.rest.is_empty() {
            return Ok(None);
        }
        let line = self.line;
        let quoted = self.rest.starts_with('"');
        let text = if quoted {
            self.quoted()?
        } else {
            let is_delimiter = |c: char| "{}[]".contains(c);
            let end = if !value && self.rest.starts_with(is_delimiter) {
                1
            } else {
                self.rest
                    .find(|c: char| c.is_ascii_whitespace() || (!value && is_delimiter(c)))
                    .unwrap_or(self.rest.len())
            };
            Cow::Borrowed(self.take(end))
        };
        Ok(Some(Token { line, text, quoted }))
    }

    fn quoted(&mut self) -> Result<Cow<'a, str>> {
        self.take(1);
        let mut escaped = false;
        let mut has_escape = false;
        for (end, character) in self.rest.char_indices() {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
                has_escape = true;
            } else if character == '"' {
                let raw = self.take(end);
                self.take(1);
                if !has_escape {
                    return Ok(Cow::Borrowed(raw));
                }
                let mut text = String::with_capacity(raw.len());
                let mut chars = raw.chars();
                while let Some(character) = chars.next() {
                    if character == '\\' {
                        text.extend(chars.next());
                    } else {
                        text.push(character);
                    }
                }
                return Ok(Cow::Owned(text));
            }
        }
        Err(fail(FORMAT, self.line, "unterminated quoted string"))
    }

    fn token(&mut self, value: bool) -> Result<Token<'a>> {
        self.next(value)?
            .ok_or_else(|| fail(FORMAT, self.line, "unexpected end of file"))
    }

    fn expect(&mut self, expected: &str) -> Result<()> {
        let token = self.token(false)?;
        if token.is(expected) {
            Ok(())
        } else {
            Err(fail(FORMAT, token.line, format!("expected {expected}")))
        }
    }

    fn fields(&mut self) -> Result<Vec<Cow<'a, str>>> {
        let mut fields = Vec::new();
        loop {
            let token = self.token(false)?;
            if token.is(":::") {
                return Ok(fields);
            }
            if !token.is_property() {
                return Err(fail(FORMAT, token.line, "expected a property name or :::"));
            }
            fields.push(token.text);
        }
    }

    fn value(&mut self) -> Result<Token<'a>> {
        let token = self.token(true)?;
        if token.is(":::") || token.is("}") || token.is("{") {
            return Err(fail(FORMAT, token.line, "missing property value"));
        }
        Ok(token)
    }

    fn properties(&mut self) -> Result<Vec<(String, String)>> {
        self.fields()?
            .into_iter()
            .filter_map(|key| match self.value() {
                Ok(value) if value.is("<>") => None,
                Ok(value) => Some(Ok((key.into_owned(), value.text.into_owned()))),
                Err(error) => Some(Err(error)),
            })
            .collect()
    }

    fn block_size(&mut self) -> Result<Option<usize>> {
        let token = self.token(false)?;
        if token.is("{") {
            return Ok(None);
        }
        if !token.is("[") {
            return Err(fail(FORMAT, token.line, "expected a block opener"));
        }
        let count = self.token(false)?;
        let count = parse(FORMAT, count.line, &count.text, "indexed block row count")?;
        self.expect("]")?;
        self.expect("{")?;
        Ok(Some(count))
    }

    fn skip_block(&mut self, rows: Option<usize>, depth: usize) -> Result<()> {
        if depth == 32 {
            return Err(fail(FORMAT, self.line, "nested block depth exceeds 32"));
        }
        if let Some(rows) = rows {
            let fields = self.fields()?;
            for _ in 0..rows {
                for _ in 0..=fields.len() {
                    self.value()?;
                }
            }
            self.expect(":::")?;
            return self.expect("}");
        }
        for _ in self.fields()? {
            self.value()?;
        }
        loop {
            let token = self.token(false)?;
            if token.is("}") {
                return Ok(());
            }
            let rows = self.block_size()?;
            self.skip_block(rows, depth + 1)?;
        }
    }
}

pub(crate) fn has_signature(text: &str) -> bool {
    let mut scanner = Scanner {
        rest: text,
        line: 1,
        cancelled: &|| false,
    };
    let Some(block) = scanner.next(false).ok().flatten() else {
        return false;
    };
    if !block.is("{") {
        return block.is("f_m_ct") || block.is("p_m_ct");
    }
    while let Ok(Some(field)) = scanner.next(false) {
        if field.is(VERSION_FIELD) {
            return true;
        }
        if !field.is_property() {
            break;
        }
    }
    false
}

/// Reads full Maestro connection tables as independent structure records.
///
/// # Errors
/// Returns a source-line diagnostic for invalid coordinates, malformed blocks,
/// unsupported partial connection tables, or contradictory topology.
pub fn import_maestro_text(text: &str) -> Result<ImportResult> {
    import_cancellable(text, &|| false)
}

pub(crate) fn import_cancellable(text: &str, cancelled: &dyn Fn() -> bool) -> Result<ImportResult> {
    if text.len() > TEXT_BYTE_LIMIT {
        return Err(fail(
            FORMAT,
            1,
            format!("file exceeds {TEXT_BYTE_LIMIT} decoded bytes"),
        ));
    }
    let mut scanner = Scanner {
        rest: text.strip_prefix('\u{feff}').unwrap_or(text),
        line: 1,
        cancelled,
    };
    let mut block = scanner.token(false)?;
    if block.is("{") {
        let header = scanner.properties()?;
        if !header
            .iter()
            .any(|(key, value)| key == VERSION_FIELD && !value.is_empty())
        {
            return Err(fail(
                FORMAT,
                block.line,
                "missing Maestro version in the header",
            ));
        }
        scanner.expect("}")?;
        block = scanner.token(false)?;
    }
    let mut structures = Vec::new();
    let mut diagnostics = Vec::new();
    let mut total_atoms = 0;
    loop {
        if block.is("p_m_ct") {
            return Err(fail(
                FORMAT,
                block.line,
                "partial CT blocks (p_m_ct) require conversion to full CT blocks",
            ));
        }
        if !block.is("f_m_ct") {
            return Err(fail(
                FORMAT,
                block.line,
                "expected a full CT block (f_m_ct)",
            ));
        }
        if structures.len() == RECORD_LIMIT {
            return Err(fail(
                FORMAT,
                block.line,
                format!("file exceeds {RECORD_LIMIT} Maestro records"),
            ));
        }
        scanner.expect("{")?;
        structures.push(read_ct(
            &mut scanner,
            block.line,
            &mut total_atoms,
            &mut diagnostics,
        )?);
        let Some(next) = scanner.next(false)? else {
            break;
        };
        block = next;
    }
    Ok(ImportResult::new(structures, diagnostics))
}

#[derive(Clone, Copy)]
struct Row<'row, 'source> {
    id: u32,
    line: usize,
    values: &'row [Token<'source>],
    columns: &'row HashMap<Cow<'source, str>, usize>,
}

impl Row<'_, '_> {
    fn get(&self, key: &str) -> Option<&str> {
        let token = &self.values[*self.columns.get(key)?];
        (!token.is("<>")).then_some(token.text.as_ref())
    }

    fn require(&self, key: &str) -> Result<&str> {
        self.get(key)
            .ok_or_else(|| fail(FORMAT, self.line, format!("missing {key}")))
    }

    fn optional<T: std::str::FromStr>(&self, key: &str) -> Result<Option<T>> {
        self.get(key)
            .map(|value| parse(FORMAT, self.line, value, key))
            .transpose()
    }

    fn label(&self, key: &str) -> Option<&str> {
        self.get(key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

fn read_rows<T>(
    scanner: &mut Scanner<'_, '_>,
    count: usize,
    mut read: impl FnMut(Row<'_, '_>) -> Result<T>,
) -> Result<Vec<T>> {
    let fields = scanner.fields()?;
    let width = fields.len();
    let mut columns = HashMap::new();
    for (index, field) in fields.into_iter().enumerate() {
        if columns.insert(field, index).is_some() {
            return Err(fail(
                FORMAT,
                scanner.line,
                "duplicate indexed property name",
            ));
        }
    }
    let mut values = Vec::with_capacity(width);
    let mut rows = Vec::new();
    for row in 1..=count {
        let token = scanner.value()?;
        let id = parse(FORMAT, token.line, &token.text, "row index")?;
        if usize::try_from(id).ok() != Some(row) {
            return Err(fail(
                FORMAT,
                token.line,
                format!("expected one-based row index {row}, found {id}"),
            ));
        }
        values.clear();
        for _ in 0..width {
            values.push(scanner.value()?);
        }
        rows.push(read(Row {
            id,
            line: token.line,
            values: &values,
            columns: &columns,
        })?);
    }
    scanner.expect(":::")?;
    scanner.expect("}")?;
    Ok(rows)
}

fn read_ct(
    scanner: &mut Scanner<'_, '_>,
    line: usize,
    total_atoms: &mut usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<ImportedStructure> {
    let mut properties = scanner.properties()?;
    let name = properties
        .iter()
        .position(|(key, _)| key == "s_m_title")
        .map_or_else(String::new, |index| properties.remove(index).1);
    let mut atoms = None;
    let mut bonds = None;
    loop {
        let block = scanner.token(false)?;
        if block.is("}") {
            break;
        }
        let count = scanner.block_size()?;
        match (block.text.as_ref(), count) {
            ("m_atom", Some(count)) if atoms.is_none() => {
                if count == 0 || count > ATOM_LIMIT - *total_atoms {
                    return Err(fail(
                        FORMAT,
                        block.line,
                        format!("empty atom table or file exceeds {ATOM_LIMIT} Maestro atoms"),
                    ));
                }
                *total_atoms += count;
                atoms = Some(read_rows(scanner, count, read_atom)?);
            }
            ("m_bond", Some(count)) if bonds.is_none() => {
                if count > BOND_ROW_LIMIT {
                    return Err(fail(
                        FORMAT,
                        block.line,
                        format!("bond table exceeds {BOND_ROW_LIMIT} rows"),
                    ));
                }
                bonds = Some(read_rows(scanner, count, read_bond)?);
            }
            ("m_atom" | "m_bond", _) => {
                return Err(fail(
                    FORMAT,
                    block.line,
                    format!("expected a single indexed {} table", block.text),
                ));
            }
            (_, count) => scanner.skip_block(count, 0)?,
        }
    }
    let atoms = atoms.ok_or_else(|| fail(FORMAT, line, "missing m_atom table"))?;
    normalize(
        line,
        name,
        properties,
        atoms,
        bonds.unwrap_or_default(),
        scanner.cancelled,
        diagnostics,
    )
}

struct Atom {
    line: usize,
    id: u32,
    element: Element,
    position: [f64; 3],
    formal_charge: Option<i8>,
    name: String,
    chain: Option<String>,
    residue: Residue,
    record: CoordinateRecord,
    annotation: AtomAnnotation,
}

#[derive(PartialEq, Eq, Hash)]
struct Residue {
    name: String,
    number: Option<i32>,
    insertion: Option<String>,
}

fn read_atom(row: Row<'_, '_>) -> Result<Atom> {
    let number = parse(
        FORMAT,
        row.line,
        row.require("i_m_atomic_number")?,
        "atomic number",
    )?;
    let element = if number == 0 {
        Element::UNKNOWN
    } else {
        Element::from_atomic_number(number).map_err(|e| fail(FORMAT, row.line, e))?
    };
    let xyz = position(
        FORMAT,
        row.line,
        [
            row.require("r_m_x_coord")?,
            row.require("r_m_y_coord")?,
            row.require("r_m_z_coord")?,
        ],
    )?;
    let formal_charge = row.optional("i_m_formal_charge")?;
    let legacy_charge = row.optional("i_m_formal_charg")?;
    if let (Some(modern), Some(legacy)) = (formal_charge, legacy_charge)
        && modern != legacy
    {
        return Err(fail(FORMAT, row.line, "conflicting formal charge fields"));
    }
    let partial_charge = row.optional::<f64>("r_m_charge1")?;
    if partial_charge.is_some_and(|charge| !charge.is_finite()) {
        return Err(fail(FORMAT, row.line, "r_m_charge1 must be finite"));
    }
    Ok(Atom {
        line: row.line,
        id: row.id,
        element,
        position: xyz,
        formal_charge: formal_charge.or(legacy_charge),
        name: row
            .label("s_m_pdb_atom_name")
            .or_else(|| row.label("s_m_atom_name"))
            .unwrap_or_else(|| element.symbol().unwrap_or("X"))
            .to_owned(),
        chain: row.label("s_m_chain_name").map(str::to_owned),
        residue: Residue {
            name: row
                .label("s_m_pdb_residue_name")
                .unwrap_or("LIG")
                .to_owned(),
            number: row.optional("i_m_residue_number")?,
            insertion: row.label("s_m_insertion_code").map(str::to_owned),
        },
        record: match row.get("b_m_pdb_hetatm") {
            Some("1") => CoordinateRecord::Hetatm,
            Some("0") => CoordinateRecord::Atom,
            None => CoordinateRecord::Other,
            Some(_) => return Err(fail(FORMAT, row.line, "invalid b_m_pdb_hetatm value")),
        },
        annotation: AtomAnnotation {
            partial_charge,
            partial_charge_source: partial_charge.map(|_| PartialChargeSource::Maestro),
            source_type: row
                .optional::<i32>("i_m_mmod_type")?
                .map(|kind| kind.to_string()),
            ..AtomAnnotation::default()
        },
    })
}

struct Bond {
    line: usize,
    from: u32,
    to: u32,
    order: BondOrder,
    source_order: u8,
    kind: BondKind,
}

fn read_bond(row: Row<'_, '_>) -> Result<Bond> {
    let order = parse(FORMAT, row.line, row.require("i_m_order")?, "bond order")?;
    let order_normalized = match order {
        0 => BondOrder::Unknown,
        1 => BondOrder::Single,
        2 => BondOrder::Double,
        3 => BondOrder::Triple,
        _ => {
            return Err(fail(
                FORMAT,
                row.line,
                format!("unsupported bond order {order}"),
            ));
        }
    };
    let kind = match row.get("b_sPrivate_dative_bond") {
        Some("1") => BondKind::Coordination,
        None | Some("0") => BondKind::Covalent,
        _ => return Err(fail(FORMAT, row.line, "invalid dative bond flag")),
    };
    Ok(Bond {
        line: row.line,
        from: parse(FORMAT, row.line, row.require("i_m_from")?, "from atom")?,
        to: parse(FORMAT, row.line, row.require("i_m_to")?, "to atom")?,
        order: order_normalized,
        source_order: order,
        kind,
    })
}

fn find_or_add<K: Eq + Hash, V: Copy>(
    map: &mut HashMap<K, V>,
    key: K,
    create: impl FnOnce(&K) -> Result<V>,
) -> Result<V> {
    match map.entry(key) {
        std::collections::hash_map::Entry::Occupied(entry) => Ok(*entry.get()),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let value = create(entry.key())?;
            entry.insert(value);
            Ok(value)
        }
    }
}

fn normalize(
    line: usize,
    name: String,
    properties: Vec<(String, String)>,
    atoms: Vec<Atom>,
    bonds: Vec<Bond>,
    cancelled: &dyn Fn() -> bool,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<ImportedStructure> {
    let mut builder = TopologyBuilder::new();
    let mut chains = HashMap::new();
    let mut residues = HashMap::new();
    let mut keys = Vec::with_capacity(atoms.len());
    let mut positions = Vec::with_capacity(atoms.len());
    let mut annotations = Vec::with_capacity(atoms.len());
    let mut coordinate_records = Vec::with_capacity(atoms.len());
    for atom in atoms {
        if cancelled() {
            return Err(fail(FORMAT, atom.line, "import cancelled"));
        }
        let chain = find_or_add(&mut chains, atom.chain, |label| {
            builder
                .add_chain(ChainSpec {
                    auth_asym_id: label.clone(),
                    label_asym_id: None,
                })
                .map_err(|e| fail(FORMAT, atom.line, e))
        })?;
        let residue = find_or_add(&mut residues, (chain, atom.residue), |(_, residue)| {
            builder
                .add_residue(ResidueSpec {
                    chain,
                    name: residue.name.clone(),
                    auth_sequence: residue
                        .number
                        .map(|number| ResidueNumber::new(number.to_string())),
                    label_sequence: None,
                    insertion_code: residue.insertion.clone(),
                })
                .map_err(|e| fail(FORMAT, atom.line, e))
        })?;
        let mut spec = AtomSpec::new(atom.name, atom.element, residue);
        spec.formal_charge = atom.formal_charge;
        spec.source_ids.file_atom_id = Some(atom.id.to_string());
        keys.push(
            builder
                .add_atom(spec)
                .map_err(|e| fail(FORMAT, atom.line, e))?,
        );
        positions.push(atom.position);
        annotations.push(atom.annotation);
        coordinate_records.push(atom.record);
    }
    let bond_annotations = normalize_bonds(&mut builder, &keys, bonds, cancelled)?;
    if properties.iter().any(|(key, _)| key.starts_with("s_st_")) {
        super::unsupported(
            diagnostics,
            line,
            "Maestro stereochemistry assignment (source properties retained)",
        );
    }
    let topology = builder.build().map_err(|e| fail(FORMAT, line, e))?;
    let present = AtomMask::all(positions.len());
    let frame = CoordinateFrame::new(&topology, positions, present, FrameProperties::default())
        .map_err(|e| fail(FORMAT, line, e))?;
    let mut structure = ImportedStructure::new(
        topology,
        vec![frame],
        ImportProvenance::new(FORMAT, vec![None]),
    );
    structure.coordinate_records = coordinate_records;
    structure.record = Some(RecordMetadata {
        name,
        dimension: Some(CoordinateDimension::Three),
        properties,
        atoms: annotations,
        bonds: bond_annotations,
    });
    Ok(structure)
}

fn normalize_bonds(
    builder: &mut TopologyBuilder,
    keys: &[axmol_core::AtomKey],
    bonds: Vec<Bond>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<BondAnnotation>> {
    let mut pairs = HashMap::new();
    let mut bond_annotations = Vec::new();
    for bond in bonds {
        if cancelled() {
            return Err(fail(FORMAT, bond.line, "import cancelled"));
        }
        let endpoint = |id: u32| {
            id.checked_sub(1)
                .and_then(|index| keys.get(index as usize))
                .copied()
                .ok_or_else(|| {
                    fail(
                        FORMAT,
                        bond.line,
                        format!("bond references unknown atom index {id}"),
                    )
                })
        };
        let (atom_a, atom_b) = (endpoint(bond.from)?, endpoint(bond.to)?);
        let source_pair = (bond.from.min(bond.to), bond.from.max(bond.to));
        let kind_and_order = (bond.kind, bond.order);
        if let Some(previous) = pairs.insert(source_pair, kind_and_order) {
            if previous != kind_and_order {
                return Err(fail(
                    FORMAT,
                    bond.line,
                    "conflicting entries for the same bond",
                ));
            }
            continue;
        }
        builder
            .add_bond(BondSpec {
                atom_a,
                atom_b,
                order: bond.order,
                kind: bond.kind,
                source: BondSource::ExplicitFile,
            })
            .map_err(|e| fail(FORMAT, bond.line, e))?;
        bond_annotations.push(BondAnnotation {
            source_type: bond.source_order.to_string(),
            stereo_code: None,
        });
    }
    Ok(bond_annotations)
}
