use std::collections::{HashMap, HashSet};

use axmol_core::{BondOrder, Element};
use roxmltree::{Document, Node, ParsingOptions};

use super::{
    Atom, AtomAnnotation, Bond, BondAnnotation, CoordinateDimension, Record, Result, fail, parse,
    position,
};
use crate::{ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportResult, TEXT_BYTE_LIMIT};

const FORMAT: ImportFormat = ImportFormat::Cml;
const NAMESPACE: &str = "http://www.xml-cml.org/schema";
const XML_NODE_LIMIT: u32 = 1_000_000;
const ATOM_FIELDS: [&str; 10] = [
    "id",
    "elementType",
    "x3",
    "y3",
    "z3",
    "x2",
    "y2",
    "formalCharge",
    "isotopeNumber",
    "isotope",
];
type Row<'a, const N: usize> = (usize, [Option<&'a str>; N]);

pub(crate) fn has_signature(mut text: &str) -> bool {
    loop {
        text = text.trim_start();
        if let Some((rest, delimiter)) = [("<?", "?>"), ("<!--", "-->")]
            .into_iter()
            .find_map(|(start, end)| text.strip_prefix(start).map(|rest| (rest, end)))
        {
            let Some((_, rest)) = rest.split_once(delimiter) else {
                return false;
            };
            text = rest;
        } else {
            break;
        }
    }
    let Some(tag) = text.strip_prefix('<').and_then(|rest| {
        rest.split(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
            .next()
    }) else {
        return false;
    };
    let local = tag.rsplit(':').next().unwrap_or_default();
    matches!(local, "cml" | "molecule" | "moleculeList")
}

fn is_cml(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node.tag_name().namespace().is_none_or(|ns| ns == NAMESPACE)
}

// Element starts appear in source order. Track their lines in one pass over
// the text without allocating an entry for every blank line.
struct Source {
    lines: Vec<usize>,
}

impl Source {
    fn new(parsed: &Document<'_>, text: &str) -> Self {
        let mut bytes = text.bytes().peekable();
        let mut offset = 0;
        let mut line = 1;
        let mut lines = Vec::new();
        for node in parsed.descendants().filter(Node::is_element) {
            for _ in offset..node.range().start {
                let byte = bytes.next();
                if byte == Some(b'\n') || (byte == Some(b'\r') && bytes.peek() != Some(&b'\n')) {
                    line += 1;
                }
            }
            offset = node.range().start;
            lines.resize(node.id().get_usize() + 1, line);
        }
        Self { lines }
    }

    fn line(&self, node: Node<'_, '_>) -> usize {
        self.lines[node.id().get_usize()]
    }

    fn child<'a, 'input>(
        &self,
        node: Node<'a, 'input>,
        name: &str,
    ) -> Result<Option<Node<'a, 'input>>> {
        let mut children = node.children().filter(|child| is_cml(*child, name));
        let first = children.next();
        if let Some(duplicate) = children.next() {
            return Err(fail(
                FORMAT,
                self.line(duplicate),
                format!("repeated {name}"),
            ));
        }
        Ok(first)
    }

    fn rows<'a, const N: usize>(
        &self,
        array: Node<'a, '_>,
        tag: &str,
        fields: [&str; N],
        compact_fields: [&str; N],
    ) -> Result<Vec<Row<'a, N>>> {
        let line = self.line(array);
        let rows: Vec<_> = array
            .children()
            .filter(|node| is_cml(*node, tag))
            .map(|node| (self.line(node), fields.map(|field| node.attribute(field))))
            .collect();
        if let Some(legacy) = array.children().find(|node| {
            ["stringArray", "floatArray", "integerArray"]
                .into_iter()
                .any(|name| is_cml(*node, name) && node.attribute("builtin").is_some())
        }) {
            return Err(fail(
                FORMAT,
                self.line(legacy),
                "legacy CML builtin arrays are unsupported",
            ));
        }
        let mut columns =
            compact_fields.map(|field| array.attribute(field).map(str::split_whitespace));
        let Some(count) = columns
            .iter()
            .flatten()
            .next()
            .map(|column| column.clone().count())
        else {
            return Ok(rows);
        };
        if !rows.is_empty() {
            return Err(fail(
                FORMAT,
                line,
                "array mixes elements and compact attributes",
            ));
        }
        if count > XML_NODE_LIMIT as usize {
            return Err(fail(
                FORMAT,
                line,
                format!("compact array exceeds {XML_NODE_LIMIT} rows"),
            ));
        }
        for (column, field) in columns.iter().zip(compact_fields) {
            if column
                .as_ref()
                .is_some_and(|values| values.clone().count() != count)
            {
                return Err(fail(
                    FORMAT,
                    line,
                    format!("mismatched compact {field} column length"),
                ));
            }
        }
        Ok((0..count)
            .map(|_| {
                (
                    line,
                    columns
                        .each_mut()
                        .map(|column| column.as_mut().and_then(Iterator::next)),
                )
            })
            .collect())
    }
}

/// Imports independent CML records from XML. A complete Cartesian 3D coordinate
/// set is preferred. A 2D record keeps its supplied coordinates in the XY plane.
///
/// # Errors
/// Returns a source diagnostic for malformed XML, unsupported structural forms,
/// missing coordinates and invalid atom or bond references.
pub fn import_cml_text(text: &str) -> Result<ImportResult> {
    if text.len() > TEXT_BYTE_LIMIT {
        return Err(fail(
            FORMAT,
            1,
            format!("file exceeds {TEXT_BYTE_LIMIT} decoded bytes"),
        ));
    }
    let parsed = Document::parse_with_options(
        text,
        ParsingOptions {
            nodes_limit: XML_NODE_LIMIT,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| fail(FORMAT, error.pos().row as usize, error))?;
    let source = Source::new(&parsed, text);
    let root = parsed.root_element();
    let mut molecules = Vec::new();
    if is_cml(root, "molecule") {
        molecules.push(root);
    } else if is_cml(root, "cml") || is_cml(root, "moleculeList") {
        for child in root.children() {
            if is_cml(child, "molecule") {
                molecules.push(child);
            } else if is_cml(child, "moleculeList") || is_cml(child, "list") {
                molecules.extend(child.children().filter(|node| is_cml(*node, "molecule")));
            }
        }
    }
    if molecules.is_empty() {
        return Err(fail(
            FORMAT,
            source.line(root),
            "expected a CML molecule or list of molecules",
        ));
    }
    let mut diagnostics = Vec::new();
    let structures = molecules
        .into_iter()
        .map(|molecule| read_record(&source, molecule, &mut diagnostics)?.normalize())
        .collect::<Result<_>>()?;
    Ok(ImportResult::new(structures, diagnostics))
}

fn read_record(
    source: &Source,
    molecule: Node<'_, '_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Record> {
    let line = source.line(molecule);
    if ["molecule", "crystal", "symmetry"]
        .into_iter()
        .any(|name| molecule.children().any(|node| is_cml(node, name)))
        || molecule.attribute("ref").is_some()
    {
        return Err(fail(
            FORMAT,
            line,
            "nested molecules, crystal structures and molecule references are unsupported",
        ));
    }
    let title = molecule
        .attribute("title")
        .or_else(|| {
            molecule
                .children()
                .find(|node| is_cml(*node, "name"))
                .and_then(|node| node.text())
        })
        .filter(|title| !title.trim().is_empty())
        .or_else(|| molecule.attribute("id"))
        .unwrap_or("CML molecule");
    let mut record = Record::new(FORMAT, line, title);
    for (attr, property) in [
        ("id", "CML molecule id"),
        ("formalCharge", "CML molecular formal charge"),
    ] {
        if let Some(value) = molecule.attribute(attr) {
            record
                .properties
                .push((property.to_owned(), value.to_owned()));
        }
    }
    let atoms = source
        .child(molecule, "atomArray")?
        .ok_or_else(|| fail(FORMAT, line, "expected a molecule atomArray"))?;
    let mut compact_atoms = ATOM_FIELDS;
    compact_atoms[0] = if atoms.attribute("atomID").is_some() {
        "atomID"
    } else {
        "atomId"
    };
    let mut ids = HashMap::new();
    for (offset, (line, row)) in source
        .rows(atoms, "atom", ATOM_FIELDS, compact_atoms)?
        .into_iter()
        .enumerate()
    {
        let id = u32::try_from(offset + 1).map_err(|_| fail(FORMAT, line, "too many atoms"))?;
        let atom = read_atom(line, id, row, &mut ids, &mut record.dimension, diagnostics)?;
        record.atoms.push(atom);
    }
    if let Some(bonds) = source.child(molecule, "bondArray")? {
        read_bonds(source, bonds, &ids, &mut record)?;
    }
    for node in molecule
        .descendants()
        .filter(|node| {
            is_cml(*node, "atomParity")
                || is_cml(*node, "bondStereo")
                || (is_cml(*node, "bond") && node.attribute("bondStereo").is_some())
        })
        .take(1)
    {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnsupportedFeature,
            source.line(node),
            "CML atomParity and bondStereo are not interpreted",
        ));
    }
    Ok(record)
}

fn read_atom<'a>(
    line: usize,
    id: u32,
    [
        source_id,
        symbol,
        x3,
        y3,
        z3,
        x2,
        y2,
        charge,
        isotope,
        legacy_isotope,
    ]: [Option<&'a str>; 10],
    ids: &mut HashMap<&'a str, u32>,
    dimension: &mut Option<CoordinateDimension>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<Atom> {
    let source_id = source_id
        .filter(|id| {
            let mut bytes = id.bytes();
            bytes.next().is_some_and(|c| c.is_ascii_alphabetic())
                && bytes.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        })
        .ok_or_else(|| fail(FORMAT, line, "expected a valid CML atom id"))?;
    if ids.insert(source_id, id).is_some() {
        return Err(fail(
            FORMAT,
            line,
            format!("duplicate atom id {source_id:?}"),
        ));
    }
    let symbol = symbol.ok_or_else(|| fail(FORMAT, line, "expected atom elementType"))?;
    let (symbol, default_isotope) = match symbol {
        "D" => ("H", Some(2)),
        "T" => ("H", Some(3)),
        _ => (symbol, None),
    };
    if isotope.is_some() && legacy_isotope.is_some() {
        return Err(fail(
            FORMAT,
            line,
            "conflicting isotope and isotopeNumber fields",
        ));
    }
    // Open Babel uses zero in its compact isotope column for an unlabeled atom.
    let isotope = isotope
        .or(legacy_isotope.filter(|value| *value != "0"))
        .map(|value| parse::<u16>(FORMAT, line, value, "isotopeNumber"))
        .transpose()?;
    if isotope == Some(0)
        || (default_isotope.is_some() && isotope.is_some() && isotope != default_isotope)
    {
        return Err(fail(FORMAT, line, "invalid isotopeNumber for elementType"));
    }
    let (kind, coordinates) = match ([x3, y3, z3], [x2, y2]) {
        ([Some(x), Some(y), Some(z)], [Some(_), Some(_)] | [None, None]) => {
            (CoordinateDimension::Three, [x, y, z])
        }
        ([None, None, None], [Some(x), Some(y)]) => (CoordinateDimension::Two, [x, y, "0"]),
        ([None, None, None], [None, None]) => {
            return Err(fail(
                FORMAT,
                line,
                "atom requires Cartesian x2/y2 or x3/y3/z3 coordinates",
            ));
        }
        _ => {
            return Err(fail(
                FORMAT,
                line,
                "incomplete CML Cartesian coordinate tuple",
            ));
        }
    };
    if dimension
        .replace(kind)
        .is_some_and(|previous| previous != kind)
    {
        return Err(fail(
            FORMAT,
            line,
            "molecule mixes 2D and 3D atom coordinates",
        ));
    }
    Ok(Atom {
        line,
        id,
        source_id: Some(source_id.to_owned()),
        name: source_id.to_owned(),
        element: match symbol {
            "Du" => Element::UNKNOWN,
            _ => super::element(symbol, line, diagnostics),
        },
        position: position(FORMAT, line, coordinates)?,
        formal_charge: charge
            .map(|value| parse(FORMAT, line, value, "formalCharge"))
            .transpose()?,
        residue: None,
        annotation: AtomAnnotation {
            isotope: isotope.or(default_isotope),
            ..AtomAnnotation::default()
        },
    })
}

fn read_bonds(
    source: &Source,
    array: Node<'_, '_>,
    ids: &HashMap<&str, u32>,
    record: &mut Record,
) -> Result<()> {
    let mut pairs = HashSet::new();
    let rows = source.rows(
        array,
        "bond",
        ["atomRefs2", "atomRef1", "atomRef2", "order"],
        ["atomRefs2", "atomRef1", "atomRef2", "order"],
    )?;
    for (line, [refs, first, second, order]) in rows {
        let invalid_refs = || fail(FORMAT, line, "expected exactly two atom IDs for the bond");
        let (first, second) = match (refs, first, second) {
            (Some(refs), None, None) => {
                let mut refs = refs.split_whitespace();
                let pair = (
                    refs.next().ok_or_else(invalid_refs)?,
                    refs.next().ok_or_else(invalid_refs)?,
                );
                if refs.next().is_some() {
                    return Err(invalid_refs());
                }
                pair
            }
            (None, Some(first), Some(second)) => (first, second),
            _ => return Err(invalid_refs()),
        };
        let endpoint = |source_id| {
            ids.get(source_id).copied().ok_or_else(|| {
                fail(
                    FORMAT,
                    line,
                    format!("bond references unknown atom id {source_id:?}"),
                )
            })
        };
        let (first, second) = (endpoint(first)?, endpoint(second)?);
        if !pairs.insert((first.min(second), first.max(second))) {
            return Err(fail(FORMAT, line, "duplicate bond endpoints"));
        }
        let order = order.unwrap_or("").trim();
        let normalized = match order {
            "" | "unknown" => BondOrder::Unknown,
            "1" | "1.0" | "S" => BondOrder::Single,
            "2" | "2.0" | "D" => BondOrder::Double,
            "3" | "3.0" | "T" => BondOrder::Triple,
            "A" | "1.5" => BondOrder::Aromatic,
            _ => {
                return Err(fail(
                    FORMAT,
                    line,
                    format!("unsupported bond order {order:?}"),
                ));
            }
        };
        record.bonds.push(Bond {
            line,
            first,
            second,
            order: normalized,
            annotation: BondAnnotation {
                source_type: order.to_owned(),
                stereo_code: None,
            },
        });
    }
    Ok(())
}
