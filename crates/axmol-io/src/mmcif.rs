//! mmCIF tokenizer and normalization adapter.

mod assembly;
pub(super) mod binary;
mod ccd;
mod crystal;
mod polymer;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    io::Read,
    path::Path,
};

use axmol_core::{
    AtomKey, AtomSpec, BondKind, BondOrder, BondSource, BondSpec, ChainKey, ChainSpec,
    CoordinateFrame, CoordinateFrameError, Element, ResidueKey, ResidueNumber, ResidueSpec,
    SourceAtomIdentifiers, Topology, TopologyBuildError, TopologyBuilder, UnitCell,
};

use crate::SecondaryStructureKind;
use crate::secondary_structure::{self, Annotation, Endpoint};
use crate::{
    ImportDiagnostic, ImportDiagnosticCode, ImportFormat, ImportProvenance, ImportResult,
    ImportedStructure,
};

/// Imports mmCIF text from a byte reader.
/// At most [`crate::TEXT_BYTE_LIMIT`] bytes of text are accepted.
///
/// # Errors
///
/// Returns [`MmcifImportError`] when input cannot be read, CIF syntax is
/// malformed, required `atom_site` values are absent, or normalization would
/// violate an `axmol-core` invariant.
pub fn import_mmcif_reader(reader: impl Read) -> Result<ImportResult, MmcifImportError> {
    let text = crate::file::read_text(reader, crate::TEXT_BYTE_LIMIT)
        .map_err(|source| MmcifImportError::Read { source })?;
    import_mmcif_text(&text)
}

/// Imports mmCIF text into normalized `AXMol` structures.
///
/// Supports scalar `_cell` values, looped `_atom_site`, `_struct_conn` and
/// `_chem_comp_bond` categories, and protein ranges in `_struct_conf` and
/// `_struct_sheet_range`. Polymer sequence declarations are retained by chain.
/// Text blocks with coreCIF atom-site labels and fractional coordinates use
/// the small-molecule crystal adapter. Each structure block has separate records.
///
/// # Errors
///
/// Returns [`MmcifImportError`] for malformed CIF syntax, missing mandatory
/// `atom_site` columns, malformed required coordinates, ambiguous identities,
/// or core normalization failures.
pub fn import_mmcif_text(text: &str) -> Result<ImportResult, MmcifImportError> {
    import_mmcif_text_with_ccd(text, None, &|| false)
}

pub(crate) fn import_mmcif_text_with_ccd(
    text: &str,
    directory: Option<&Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, MmcifImportError> {
    let ccd = ccd::LocalCcd {
        directory,
        cancelled,
    };
    let tokens = tokenize(text.trim_start_matches('\u{feff}'), cancelled)?;
    let mut diagnostics = Vec::new();
    let mut structures = Vec::new();
    let boundaries = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.is_data());
    let mut first = 0;
    let mut name = "";
    let mut line = 1;

    for (end, header) in boundaries {
        import_text_block(
            &tokens[first..end],
            name,
            line,
            &ccd,
            &mut structures,
            &mut diagnostics,
        )?;
        first = end + 1;
        name = &header.value[5..];
        line = header.line;
    }
    import_text_block(
        &tokens[first..],
        name,
        line,
        &ccd,
        &mut structures,
        &mut diagnostics,
    )?;
    if structures.is_empty() {
        return Err(MmcifImportError::MissingAtomSite);
    }
    Ok(ImportResult::new(structures, diagnostics))
}

fn import_text_block(
    tokens: &[CifToken<'_>],
    name: &str,
    line: usize,
    ccd: &ccd::LocalCcd<'_>,
    structures: &mut Vec<ImportedStructure>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<(), MmcifImportError> {
    let document = CifDocument::parse(tokens, ccd.cancelled)?;
    if let Some(sites) = crystal::site_loop(&document) {
        structures.push(crystal::normalize(
            &document,
            sites,
            name,
            line,
            diagnostics,
        )?);
    } else if document.atom_site_loop().is_some() {
        let normalized = normalize_cif(&document, ccd)?;
        structures.extend(normalized.structures);
        diagnostics.extend(normalized.diagnostics);
    }
    Ok(())
}

fn normalize_cif(
    document: &CifDocument<'_>,
    ccd: &ccd::LocalCcd<'_>,
) -> Result<ImportResult, MmcifImportError> {
    check_cancelled(ccd.cancelled)?;
    let mut diagnostics = Vec::new();
    let unit_cell = parse_unit_cell(document, &mut diagnostics);
    let models = parse_models(document, &mut diagnostics, ccd.cancelled)?;
    let connections = parse_connections(document, &mut diagnostics);
    let mut component_bonds = parse_component_bonds(document, &mut diagnostics);
    ccd.supplement(&models, &mut component_bonds, &mut diagnostics);
    let mut groups = Vec::<ModelGroup<'_>>::new();

    for model in models {
        check_cancelled(ccd.cancelled)?;
        ensure_unique_atom_identities(&model)?;
        if let Some(group) = groups.iter_mut().find(|group| group.accepts(&model)) {
            group.push_frame(&model, unit_cell)?;
            continue;
        }
        if !groups.is_empty() {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::ModelTopologySplit,
                model.first_line,
                "mmCIF model atom identities differ from prior structures; imported as a separate topology",
            ));
        }
        groups.push(ModelGroup::new(
            &model,
            &connections,
            &component_bonds,
            unit_cell,
            &mut diagnostics,
            ccd.cancelled,
        )?);
    }

    if groups.is_empty() {
        return Err(MmcifImportError::EmptyStructure);
    }

    let annotations = parse_secondary_structure(document);
    let sequences = polymer::read(document, &mut diagnostics);
    let assemblies = assembly::read(document, &mut diagnostics);
    let structures = groups
        .into_iter()
        .map(|group| {
            let mut structure = group.into_structure();
            structure.secondary_structure =
                secondary_structure::resolve(structure.topology(), &annotations, &mut diagnostics);
            structure.declared_sequences = sequences.clone();
            structure.assemblies = assemblies.clone();
            structure
        })
        .collect();
    Ok(ImportResult::new(structures, diagnostics))
}

/// Failure while reading or normalizing mmCIF text.
#[derive(Debug)]
pub enum MmcifImportError {
    /// The caller cancelled the import.
    Cancelled,
    /// Unexpected whitespace outside a quoted or multiline field.
    InvalidWhitespace {
        /// One-based source line.
        line: usize,
    },
    /// A coreCIF field cannot define a supported crystal structure.
    Crystal {
        /// One-based source line.
        line: usize,
        /// Invalid item or reason.
        message: String,
    },
    /// The source reader did not provide all input text.
    Read {
        /// Underlying reader failure.
        source: std::io::Error,
    },
    /// A quoted CIF value was not terminated.
    UnterminatedQuotedValue {
        /// One-based line where the quote begins.
        line: usize,
    },
    /// A semicolon-delimited CIF text value was not terminated.
    UnterminatedTextField {
        /// One-based line where the text field begins.
        line: usize,
    },
    /// A scalar CIF item is not followed by a value.
    MissingItemValue {
        /// One-based line containing the item tag.
        line: usize,
        /// Item tag.
        tag: String,
    },
    /// A loop contains no category items.
    EmptyLoop {
        /// One-based line containing `loop_`.
        line: usize,
    },
    /// Loop values do not form complete rows for its item count.
    IncompleteLoopRow {
        /// One-based line where the incomplete value sequence begins.
        line: usize,
        /// Number of columns declared by the loop.
        columns: usize,
        /// Number of values found after the final complete row.
        values: usize,
    },
    /// A CIF loop repeats a data name.
    DuplicateLoopTag {
        /// One-based line of the loop header.
        line: usize,
    },
    /// The document has no usable `_atom_site` loop.
    MissingAtomSite,
    /// A required atom-site column is absent.
    MissingAtomSiteColumn {
        /// Required category item.
        tag: &'static str,
    },
    /// A mandatory atom-site value is missing.
    MissingAtomSiteValue {
        /// One-based source line.
        line: usize,
        /// Required category item.
        tag: &'static str,
    },
    /// A mandatory atom-site numeric value is malformed or non-finite.
    InvalidAtomSiteNumber {
        /// One-based source line.
        line: usize,
        /// Required category item.
        tag: &'static str,
        /// Original source value.
        value: String,
    },
    /// One model repeats a chemical atom identity, making correspondence ambiguous.
    DuplicateAtomIdentity {
        /// One-based source line of the repeated atom.
        line: usize,
        /// `_atom_site.pdbx_PDB_model_num`, when supplied.
        model_number: Option<i32>,
    },
    /// A frame row did not map to its group's topology atom identity.
    ModelIdentityMismatch {
        /// One-based source line of the unmatched atom.
        line: usize,
        /// `_atom_site.pdbx_PDB_model_num`, when supplied.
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
        /// `_atom_site.pdbx_PDB_model_num`, when supplied.
        model_number: Option<i32>,
        /// Underlying core construction failure.
        source: CoordinateFrameError,
    },
}

impl fmt::Display for MmcifImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("mmCIF import cancelled"),
            Self::InvalidWhitespace { line } => {
                write!(
                    formatter,
                    "mmCIF line {line} contains unsupported whitespace"
                )
            }
            Self::Read { source } => write!(formatter, "could not read mmCIF source: {source}"),
            Self::UnterminatedQuotedValue { line } => {
                write!(
                    formatter,
                    "mmCIF quoted value starting at line {line} is not terminated"
                )
            }
            Self::UnterminatedTextField { line } => {
                write!(
                    formatter,
                    "mmCIF text field starting at line {line} is not terminated"
                )
            }
            Self::MissingItemValue { line, tag } => {
                write!(formatter, "mmCIF item {tag} at line {line} has no value")
            }
            Self::EmptyLoop { line } => {
                write!(formatter, "mmCIF loop at line {line} has no item tags")
            }
            Self::IncompleteLoopRow {
                line,
                columns,
                values,
            } => write!(
                formatter,
                "mmCIF loop at line {line} has {values} trailing values for {columns} columns"
            ),
            Self::MissingAtomSite => formatter.write_str("mmCIF document has no _atom_site loop"),
            Self::MissingAtomSiteColumn { tag } => {
                write!(
                    formatter,
                    "mmCIF _atom_site loop is missing required column {tag}"
                )
            }
            Self::MissingAtomSiteValue { line, tag } => {
                write!(
                    formatter,
                    "mmCIF line {line} is missing required {tag} value"
                )
            }
            Self::InvalidAtomSiteNumber { line, tag, value } => {
                write!(
                    formatter,
                    "mmCIF line {line} has invalid {tag} value: {value:?}"
                )
            }
            Self::DuplicateAtomIdentity { line, model_number } => {
                write!(formatter, "mmCIF line {line} duplicates an atom identity")?;
                if let Some(model_number) = model_number {
                    write!(formatter, " in model {model_number}")?;
                }
                Ok(())
            }
            Self::ModelIdentityMismatch { line, model_number } => {
                write!(
                    formatter,
                    "mmCIF line {line} does not match its topology atom identity"
                )?;
                if let Some(model_number) = model_number {
                    write!(formatter, " in model {model_number}")?;
                }
                Ok(())
            }
            Self::EmptyStructure => formatter.write_str("CIF input contains no atom-site rows"),
            Self::Crystal { line, message } => {
                write!(formatter, "crystal CIF line {line}: {message}")
            }
            Self::DuplicateLoopTag { line } => {
                write!(formatter, "CIF line {line}: duplicate loop data name")
            }
            Self::Topology { source } => {
                write!(formatter, "could not normalize mmCIF topology: {source}")
            }
            Self::CoordinateFrame {
                model_number,
                source,
            } => {
                write!(formatter, "could not normalize mmCIF coordinate frame")?;
                if let Some(model_number) = model_number {
                    write!(formatter, " for model {model_number}")?;
                }
                write!(formatter, ": {source}")
            }
        }
    }
}

impl Error for MmcifImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source } => Some(source),
            Self::Topology { source } => Some(source),
            Self::CoordinateFrame { source, .. } => Some(source),
            Self::Cancelled
            | Self::InvalidWhitespace { .. }
            | Self::UnterminatedQuotedValue { .. }
            | Self::UnterminatedTextField { .. }
            | Self::MissingItemValue { .. }
            | Self::EmptyLoop { .. }
            | Self::IncompleteLoopRow { .. }
            | Self::MissingAtomSite
            | Self::MissingAtomSiteColumn { .. }
            | Self::MissingAtomSiteValue { .. }
            | Self::InvalidAtomSiteNumber { .. }
            | Self::DuplicateAtomIdentity { .. }
            | Self::ModelIdentityMismatch { .. }
            | Self::EmptyStructure
            | Self::DuplicateLoopTag { .. }
            | Self::Crystal { .. } => None,
        }
    }
}

#[derive(Debug, Clone)]
struct CifToken<'text> {
    value: Cow<'text, str>,
    line: usize,
    quoted: bool,
}

impl CifToken<'_> {
    fn is_data(&self) -> bool {
        !self.quoted
            && self
                .value
                .get(..5)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data_"))
    }

    fn is_missing(&self) -> bool {
        !self.quoted && matches!(self.value.as_ref(), "." | "?")
    }

    fn present_value(&self) -> Option<&str> {
        (!self.is_missing()).then_some(self.value.as_ref())
    }

    fn is_control(&self) -> bool {
        !self.quoted
            && (self.value.eq_ignore_ascii_case("loop_")
                || self.value.starts_with('_')
                || self.is_data()
                || self.value.starts_with("save_"))
    }

    fn is_tag(&self) -> bool {
        !self.quoted && self.value.starts_with('_')
    }

    fn normalized_tag(&self) -> String {
        self.value.to_ascii_lowercase()
    }
}

#[derive(Debug)]
struct CifLoop<'text> {
    columns: HashMap<String, usize>,
    values: Cow<'text, [CifToken<'text>]>,
}

impl<'text> CifLoop<'text> {
    fn rows(&self) -> std::slice::ChunksExact<'_, CifToken<'text>> {
        self.values.chunks_exact(self.columns.len())
    }

    fn has_column(&self, tag: &str) -> bool {
        self.columns.contains_key(tag)
    }

    // Callers use lowercase keys, matching the tags normalized on input.
    fn token<'a, 'row>(&self, row: &'a [CifToken<'row>], tag: &str) -> Option<&'a CifToken<'row>> {
        self.columns.get(tag).and_then(|index| row.get(*index))
    }
}

#[derive(Debug)]
struct CifDocument<'text> {
    items: HashMap<String, CifToken<'text>>,
    loops: Vec<CifLoop<'text>>,
}

impl<'text> CifDocument<'text> {
    fn category_rows<const N: usize>(&self, tags: [&str; N]) -> Vec<[Option<&CifToken<'text>>; N]> {
        let mut rows = Vec::new();
        for data in self.loops.iter().filter(|data| data.has_column(tags[0])) {
            let indices = tags.map(|tag| data.columns.get(tag).copied());
            rows.extend(
                data.rows()
                    .map(|row| indices.map(|index| index.and_then(|i| row.get(i)))),
            );
        }
        let scalar = tags.map(|tag| self.items.get(tag));
        if scalar[0].is_some() {
            rows.push(scalar);
        }
        rows
    }

    fn parse(
        tokens: &'text [CifToken<'text>],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, MmcifImportError> {
        check_cancelled(cancelled)?;
        let mut items = HashMap::new();
        let mut loops = Vec::new();
        let mut index = 0;

        while index < tokens.len() {
            if index.is_multiple_of(4096) {
                check_cancelled(cancelled)?;
            }
            let token = &tokens[index];
            if !token.quoted && token.value.eq_ignore_ascii_case("loop_") {
                let loop_line = token.line;
                index += 1;
                let mut tags = Vec::new();
                while index < tokens.len() && tokens[index].is_tag() {
                    tags.push(tokens[index].normalized_tag());
                    index += 1;
                }
                if tags.is_empty() {
                    return Err(MmcifImportError::EmptyLoop { line: loop_line });
                }

                let first_value_line = tokens.get(index).map_or(loop_line, |value| value.line);
                let start = index;
                while index < tokens.len() && !tokens[index].is_control() {
                    if index.is_multiple_of(4096) {
                        check_cancelled(cancelled)?;
                    }
                    index += 1;
                }
                let values = &tokens[start..index];
                let remainder = values.len() % tags.len();
                if remainder != 0 {
                    return Err(MmcifImportError::IncompleteLoopRow {
                        line: first_value_line,
                        columns: tags.len(),
                        values: remainder,
                    });
                }
                let column_count = tags.len();
                let columns: HashMap<_, _> = tags
                    .into_iter()
                    .enumerate()
                    .map(|(column, tag)| (tag, column))
                    .collect();
                if column_count != columns.len() {
                    return Err(MmcifImportError::DuplicateLoopTag { line: loop_line });
                }
                loops.push(CifLoop {
                    columns,
                    values: Cow::Borrowed(values),
                });
                continue;
            }
            if token.is_tag() {
                let tag = token.normalized_tag();
                let line = token.line;
                index += 1;
                let Some(value) = tokens.get(index) else {
                    return Err(MmcifImportError::MissingItemValue { line, tag });
                };
                if value.is_control() {
                    return Err(MmcifImportError::MissingItemValue { line, tag });
                }
                items.insert(tag, value.clone());
                index += 1;
                continue;
            }
            index += 1;
        }

        Ok(Self { items, loops })
    }

    fn item(&self, tag: &str) -> Option<&CifToken<'text>> {
        self.items.get(&tag.to_ascii_lowercase())
    }

    fn atom_site_loop(&self) -> Option<&CifLoop<'text>> {
        self.loops.iter().find(|loop_data| {
            loop_data.has_column("_atom_site.label_atom_id")
                || loop_data.has_column("_atom_site.auth_atom_id")
        })
    }

    fn struct_conn_loop(&self) -> Option<&CifLoop<'text>> {
        self.loops
            .iter()
            .find(|loop_data| loop_data.has_column("_struct_conn.conn_type_id"))
    }

    fn chem_comp_bond_loops(&self) -> impl Iterator<Item = &CifLoop<'text>> {
        self.loops.iter().filter(|loop_data| {
            loop_data.has_column("_chem_comp_bond.comp_id")
                || loop_data.has_column("_chem_comp_bond.atom_id_1")
        })
    }
}

fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), MmcifImportError> {
    if cancelled() {
        Err(MmcifImportError::Cancelled)
    } else {
        Ok(())
    }
}

fn parse_secondary_structure<'doc, 'text>(document: &'doc CifDocument<'text>) -> Vec<Annotation> {
    let mut annotations = Vec::new();
    for (category, discriminator) in [
        ("_struct_conf", "conf_type_id"),
        ("_struct_sheet_range", "id"),
    ] {
        let tag = format!("{category}.{discriminator}");
        let mut add = |line, get: &dyn Fn(&str) -> Option<&'doc CifToken<'text>>| {
            let value = |field: &str| {
                get(field)
                    .filter(|token| !token.is_missing())
                    .map(|token| token.value.as_ref())
            };
            let kind = if category == "_struct_conf" {
                let Some(kind) = value("conf_type_id") else {
                    return;
                };
                let kind = kind.to_ascii_uppercase();
                if !(kind.starts_with("HELX_") && kind.ends_with("_P")) {
                    return;
                }
                SecondaryStructureKind::Helix
            } else {
                SecondaryStructureKind::Strand
            };
            let endpoint = |end: &str, namespace: &str| {
                Some(Endpoint {
                    chain: value(&format!("{end}_{namespace}_asym_id"))?.to_owned(),
                    sequence: value(&format!("{end}_{namespace}_seq_id"))?.to_owned(),
                    insertion: value(&format!("pdbx_{end}_pdb_ins_code")).map(str::to_owned),
                })
            };
            let range =
                |namespace| Some([endpoint("beg", namespace)?, endpoint("end", namespace)?]);
            annotations.push(Annotation {
                line,
                kind,
                label: range("label"),
                author: range("auth"),
            });
        };
        for table in document.loops.iter().filter(|table| table.has_column(&tag)) {
            for row in table.rows() {
                add(row[0].line, &|field| {
                    table.token(row, &format!("{category}.{field}"))
                });
            }
        }
        if let Some(token) = document.item(&tag) {
            add(token.line, &|field| {
                document.item(&format!("{category}.{field}"))
            });
        }
    }
    annotations.sort_by_key(|annotation| annotation.line);
    annotations
}

fn tokenize<'text>(
    text: &'text str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<CifToken<'text>>, MmcifImportError> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut line = 1;
    let mut at_line_start = true;
    let mut tokens = Vec::new();
    let mut next_check = 0;

    while index < bytes.len() {
        if index >= next_check {
            check_cancelled(cancelled)?;
            next_check = index.saturating_add(64 * 1024);
        }
        match bytes[index] {
            b' ' | b'\t' | b'\r' => {
                index += 1;
                at_line_start = false;
            }
            b'\n' => {
                index += 1;
                line += 1;
                at_line_start = true;
            }
            b'#' => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b';' if at_line_start => {
                let token_line = line;
                index += 1;
                let content_start = index;
                let mut content_end = None;
                while index < bytes.len() {
                    if bytes[index] == b'\n' {
                        line += 1;
                        index += 1;
                        if index < bytes.len() && bytes[index] == b';' {
                            content_end = Some(index - 1);
                            index += 1;
                            break;
                        }
                    } else {
                        index += 1;
                    }
                }
                let Some(content_end) = content_end else {
                    return Err(MmcifImportError::UnterminatedTextField { line: token_line });
                };
                tokens.push(CifToken {
                    value: Cow::Borrowed(&text[content_start..content_end]),
                    line: token_line,
                    quoted: true,
                });
                at_line_start = false;
            }
            b'\'' | b'"' => {
                let quote = bytes[index];
                let token_line = line;
                index += 1;
                let content_start = index;
                while index < bytes.len() && bytes[index] != quote {
                    if bytes[index] == b'\n' {
                        line += 1;
                    }
                    index += 1;
                }
                if index == bytes.len() {
                    return Err(MmcifImportError::UnterminatedQuotedValue { line: token_line });
                }
                tokens.push(CifToken {
                    value: Cow::Borrowed(&text[content_start..index]),
                    line: token_line,
                    quoted: true,
                });
                index += 1;
                at_line_start = false;
            }
            byte if byte.is_ascii_whitespace() => {
                return Err(MmcifImportError::InvalidWhitespace { line });
            }
            _ => {
                let token_line = line;
                let content_start = index;
                while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                    index += 1;
                }
                tokens.push(CifToken {
                    value: Cow::Borrowed(&text[content_start..index]),
                    line: token_line,
                    quoted: false,
                });
                at_line_start = false;
            }
        }
    }
    Ok(tokens)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CifChainIdentity<'a> {
    auth_asym_id: Option<&'a str>,
    label_asym_id: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CifResidueIdentity<'a> {
    chain: CifChainIdentity<'a>,
    auth_name: &'a str,
    label_name: &'a str,
    auth_sequence: Option<&'a str>,
    label_sequence: Option<&'a str>,
    insertion_code: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CifAtomIdentity<'a> {
    group: &'a str,
    residue: CifResidueIdentity<'a>,
    auth_name: &'a str,
    label_name: &'a str,
    alternate_location: Option<&'a str>,
}

impl<'a> CifAtomIdentity<'a> {
    fn locator(&self) -> CifAtomLocator<'a> {
        CifAtomLocator {
            label_asym_id: self.residue.chain.label_asym_id,
            label_comp_id: self.residue.label_name,
            label_sequence: self.residue.label_sequence,
            label_atom_id: self.label_name,
            alternate_location: self.alternate_location,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CifAtomLocator<'a> {
    label_asym_id: &'a str,
    label_comp_id: &'a str,
    label_sequence: Option<&'a str>,
    label_atom_id: &'a str,
    alternate_location: Option<&'a str>,
}

#[derive(Debug)]
struct CifAtom<'a> {
    line: usize,
    model_number: Option<i32>,
    identity: CifAtomIdentity<'a>,
    source_id: Option<&'a str>,
    serial: Option<i32>,
    element: Element,
    formal_charge: Option<i8>,
    position: [f64; 3],
    occupancy: Option<f32>,
    b_factor: Option<f32>,
}

#[derive(Debug)]
struct CifModel<'a> {
    number: Option<i32>,
    first_line: usize,
    rows: Vec<CifAtom<'a>>,
}

#[derive(Debug)]
struct CifConnection<'a> {
    line: usize,
    first: CifAtomLocator<'a>,
    second: CifAtomLocator<'a>,
    kind: BondKind,
    order: BondOrder,
}

#[derive(Debug)]
struct CifComponentBond {
    component_id: String,
    first_atom: String,
    second_atom: String,
    order: BondOrder,
}

#[derive(Debug)]
struct ModelGroup<'a> {
    topology: Topology,
    identity_slots: HashMap<CifAtomIdentity<'a>, usize>,
    frames: Vec<CoordinateFrame>,
    model_numbers: Vec<Option<i32>>,
}

impl<'a> ModelGroup<'a> {
    fn new(
        model: &CifModel<'a>,
        connections: &[CifConnection<'_>],
        component_bonds: &[CifComponentBond],
        unit_cell: Option<UnitCell>,
        diagnostics: &mut Vec<ImportDiagnostic>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, MmcifImportError> {
        let (topology, identity_slots) =
            build_topology(model, connections, component_bonds, diagnostics, cancelled)?;
        let frame = build_frame(&topology, &identity_slots, model, unit_cell)?;
        Ok(Self {
            topology,
            identity_slots,
            frames: vec![frame],
            model_numbers: vec![model.number],
        })
    }

    fn accepts(&self, model: &CifModel<'_>) -> bool {
        crate::model_frame::matches_slots(
            &self.identity_slots,
            model.rows.iter().map(|row| &row.identity),
        )
    }

    fn push_frame(
        &mut self,
        model: &CifModel<'_>,
        unit_cell: Option<UnitCell>,
    ) -> Result<(), MmcifImportError> {
        let frame = build_frame(&self.topology, &self.identity_slots, model, unit_cell)?;
        self.frames.push(frame);
        self.model_numbers.push(model.number);
        Ok(())
    }

    fn into_structure(self) -> ImportedStructure {
        let mut structure = ImportedStructure::new(
            self.topology,
            self.frames,
            ImportProvenance::new(ImportFormat::Mmcif, self.model_numbers),
        );
        structure.coordinate_records =
            vec![crate::CoordinateRecord::Other; self.identity_slots.len()];
        structure.cif_labels = vec![crate::CifLabels::default(); self.identity_slots.len()];
        for (identity, slot) in self.identity_slots {
            structure.coordinate_records[slot] = match identity.group {
                "ATOM" => crate::CoordinateRecord::Atom,
                "HETATM" => crate::CoordinateRecord::Hetatm,
                _ => crate::CoordinateRecord::Other,
            };
            structure.cif_labels[slot] = crate::CifLabels {
                atom: identity.label_name.to_owned(),
                residue: identity.residue.label_name.to_owned(),
            };
        }
        structure
    }
}

fn parse_models<'a>(
    document: &'a CifDocument<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<CifModel<'a>>, MmcifImportError> {
    let atom_site = document
        .atom_site_loop()
        .ok_or(MmcifImportError::MissingAtomSite)?;
    require_atom_site_columns(
        atom_site,
        [
            "_atom_site.group_pdb",
            "_atom_site.label_atom_id",
            "_atom_site.label_comp_id",
            "_atom_site.label_asym_id",
            "_atom_site.cartn_x",
            "_atom_site.cartn_y",
            "_atom_site.cartn_z",
        ],
    )?;

    let mut models = Vec::<CifModel<'_>>::new();
    let mut model_indices = HashMap::new();
    for (index, row) in atom_site.rows().enumerate() {
        if index.is_multiple_of(4096) {
            check_cancelled(cancelled)?;
        }
        let atom = parse_atom_site_row(atom_site, row, diagnostics)?;
        let number = atom.model_number;
        let model_index = *model_indices.entry(number).or_insert_with(|| {
            let index = models.len();
            models.push(CifModel {
                number,
                first_line: atom.line,
                rows: Vec::new(),
            });
            index
        });
        models[model_index].rows.push(atom);
    }
    Ok(models)
}

fn require_atom_site_columns(
    atom_site: &CifLoop<'_>,
    tags: impl IntoIterator<Item = &'static str>,
) -> Result<(), MmcifImportError> {
    for tag in tags {
        if !atom_site.has_column(tag) {
            return Err(MmcifImportError::MissingAtomSiteColumn { tag });
        }
    }
    Ok(())
}

fn parse_atom_site_row<'a>(
    atom_site: &CifLoop<'_>,
    row: &'a [CifToken<'_>],
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<CifAtom<'a>, MmcifImportError> {
    let line = row.first().map_or(0, |token| token.line);
    let group = required_atom_text(atom_site, row, "_atom_site.group_pdb")?;
    let label_atom_id = required_atom_text(atom_site, row, "_atom_site.label_atom_id")?;
    let label_comp_id = required_atom_text(atom_site, row, "_atom_site.label_comp_id")?;
    let label_asym_id = required_atom_text(atom_site, row, "_atom_site.label_asym_id")?;
    let label_sequence = optional_atom_text(atom_site, row, "_atom_site.label_seq_id");
    let alternate_location = optional_atom_text(atom_site, row, "_atom_site.label_alt_id");
    let auth_atom_id =
        optional_atom_text(atom_site, row, "_atom_site.auth_atom_id").unwrap_or(label_atom_id);
    let auth_comp_id =
        optional_atom_text(atom_site, row, "_atom_site.auth_comp_id").unwrap_or(label_comp_id);
    let auth_asym_id = optional_atom_text(atom_site, row, "_atom_site.auth_asym_id");
    let auth_sequence = optional_atom_text(atom_site, row, "_atom_site.auth_seq_id");
    let insertion_code = optional_atom_text(atom_site, row, "_atom_site.pdbx_pdb_ins_code");
    let source_id = optional_atom_text(atom_site, row, "_atom_site.id");
    let serial = source_id
        .and_then(|source_id| parse_optional_i32(source_id, line, "_atom_site.id", diagnostics));
    if source_id.is_none() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingSourceIdentifier,
            line,
            "_atom_site.id is missing; the source atom identifier is unavailable",
        ));
    }
    let model_number = optional_atom_text(atom_site, row, "_atom_site.pdbx_pdb_model_num")
        .and_then(|value| {
            parse_optional_i32(value, line, "_atom_site.pdbx_PDB_model_num", diagnostics)
        });
    let element = parse_element(atom_site, row, line, diagnostics);
    let formal_charge = optional_atom_text(atom_site, row, "_atom_site.pdbx_formal_charge")
        .and_then(|value| {
            parse_optional_i8(value, line, "_atom_site.pdbx_formal_charge", diagnostics)
        });

    Ok(CifAtom {
        line,
        model_number,
        identity: CifAtomIdentity {
            group,
            residue: CifResidueIdentity {
                chain: CifChainIdentity {
                    auth_asym_id,
                    label_asym_id,
                },
                auth_name: auth_comp_id,
                label_name: label_comp_id,
                auth_sequence,
                label_sequence,
                insertion_code,
            },
            auth_name: auth_atom_id,
            label_name: label_atom_id,
            alternate_location,
        },
        source_id,
        serial,
        element,
        formal_charge,
        position: [
            required_atom_f64(atom_site, row, "_atom_site.cartn_x")?,
            required_atom_f64(atom_site, row, "_atom_site.cartn_y")?,
            required_atom_f64(atom_site, row, "_atom_site.cartn_z")?,
        ],
        occupancy: optional_atom_f32(atom_site, row, "_atom_site.occupancy", diagnostics),
        b_factor: optional_atom_f32(atom_site, row, "_atom_site.b_iso_or_equiv", diagnostics),
    })
}

fn required_atom_text<'a>(
    atom_site: &CifLoop<'_>,
    row: &'a [CifToken<'_>],
    tag: &'static str,
) -> Result<&'a str, MmcifImportError> {
    let token = atom_site
        .token(row, tag)
        .ok_or(MmcifImportError::MissingAtomSiteColumn { tag })?;
    if token.is_missing() {
        return Err(MmcifImportError::MissingAtomSiteValue {
            line: token.line,
            tag,
        });
    }
    Ok(token.value.as_ref())
}

fn optional_atom_text<'a>(
    table: &CifLoop<'_>,
    row: &'a [CifToken<'_>],
    tag: &str,
) -> Option<&'a str> {
    table.token(row, tag).and_then(CifToken::present_value)
}

fn required_atom_f64(
    atom_site: &CifLoop<'_>,
    row: &[CifToken<'_>],
    tag: &'static str,
) -> Result<f64, MmcifImportError> {
    let token = atom_site
        .token(row, tag)
        .ok_or(MmcifImportError::MissingAtomSiteColumn { tag })?;
    match token.value.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ if token.is_missing() => Err(MmcifImportError::MissingAtomSiteValue {
            line: token.line,
            tag,
        }),
        _ => Err(MmcifImportError::InvalidAtomSiteNumber {
            line: token.line,
            tag,
            value: token.value.as_ref().to_owned(),
        }),
    }
}

fn optional_atom_f32(
    atom_site: &CifLoop<'_>,
    row: &[CifToken<'_>],
    tag: &'static str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<f32> {
    let token = atom_site.token(row, tag)?;
    if token.is_missing() {
        return None;
    }
    match token.value.parse::<f32>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidOptionalField,
                token.line,
                format!("{tag} is invalid and was omitted: {:?}", token.value),
            ));
            None
        }
    }
}

fn parse_element(
    atom_site: &CifLoop<'_>,
    row: &[CifToken<'_>],
    line: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Element {
    let Some(token) = atom_site.token(row, "_atom_site.type_symbol") else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement,
            line,
            "_atom_site.type_symbol is absent; retained as unknown instead of inferring from atom name",
        ));
        return Element::UNKNOWN;
    };
    if token.is_missing() {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::MissingElement,
            token.line,
            "_atom_site.type_symbol is missing; retained as unknown instead of inferring from atom name",
        ));
        return Element::UNKNOWN;
    }
    if let Some(element) = crate::pdb::element_from_symbol(&token.value) {
        element
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnknownElement,
            token.line,
            format!(
                "_atom_site.type_symbol {:?} is not recognized; retained as unknown",
                token.value
            ),
        ));
        Element::UNKNOWN
    }
}

fn parse_optional_i32(
    value: &str,
    line: usize,
    tag: &'static str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<i32> {
    if let Ok(number) = value.parse::<i32>() {
        Some(number)
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::InvalidOptionalField,
            line,
            format!("{tag} is invalid and was omitted: {value:?}"),
        ));
        None
    }
}

fn parse_optional_i8(
    value: &str,
    line: usize,
    tag: &'static str,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<i8> {
    if let Ok(number) = value.parse::<i8>() {
        Some(number)
    } else {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::InvalidOptionalField,
            line,
            format!("{tag} is invalid and was omitted: {value:?}"),
        ));
        None
    }
}

fn parse_unit_cell(
    document: &CifDocument<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Option<UnitCell> {
    let tags = [
        "_cell.length_a",
        "_cell.length_b",
        "_cell.length_c",
        "_cell.angle_alpha",
        "_cell.angle_beta",
        "_cell.angle_gamma",
    ];
    let mut values = [0.0; 6];
    let mut present = [false; 6];
    let mut first_present_line = None;
    for (index, tag) in tags.into_iter().enumerate() {
        let Some(token) = document.item(tag) else {
            continue;
        };
        present[index] = true;
        first_present_line.get_or_insert(token.line);
        if token.is_missing() {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidUnitCell,
                token.line,
                format!("{tag} is missing; unit cell was omitted"),
            ));
            return None;
        }
        let Ok(value) = token.value.parse::<f64>() else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidUnitCell,
                token.line,
                format!("{tag} is invalid; unit cell was omitted: {:?}", token.value),
            ));
            return None;
        };
        values[index] = value;
    }
    if !present.into_iter().any(|value| value) {
        return None;
    }
    if !present.into_iter().all(|value| value) {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::InvalidUnitCell,
            first_present_line.unwrap_or(0),
            "_cell is incomplete; unit cell was omitted",
        ));
        return None;
    }
    match UnitCell::new(
        [values[0], values[1], values[2]],
        [values[3], values[4], values[5]],
    ) {
        Ok(cell) => Some(cell),
        Err(error) => {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::InvalidUnitCell,
                first_present_line.unwrap_or(0),
                format!("_cell does not describe a valid unit cell: {error}"),
            ));
            None
        }
    }
}

fn parse_connections<'a>(
    document: &'a CifDocument<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Vec<CifConnection<'a>> {
    let Some(struct_conn) = document.struct_conn_loop() else {
        return Vec::new();
    };
    let required_tags = [
        "_struct_conn.ptnr1_label_asym_id",
        "_struct_conn.ptnr1_label_comp_id",
        "_struct_conn.ptnr1_label_atom_id",
        "_struct_conn.ptnr2_label_asym_id",
        "_struct_conn.ptnr2_label_comp_id",
        "_struct_conn.ptnr2_label_atom_id",
    ];
    if required_tags.iter().any(|tag| !struct_conn.has_column(tag)) {
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnresolvedConnection,
            0,
            "_struct_conn is missing label endpoint columns and was ignored",
        ));
        return Vec::new();
    }

    let mut connections = Vec::new();
    let mut omitted_types = HashSet::new();
    for row in struct_conn.rows() {
        let line = row.first().map_or(0, |token| token.line);
        let connection_type = struct_conn
            .token(row, "_struct_conn.conn_type_id")
            .and_then(CifToken::present_value)
            .unwrap_or("?");
        let Some(kind) = bond_kind(connection_type) else {
            if omitted_types.insert(connection_type) {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnsupportedFeature,
                    line,
                    format!(
                        "_struct_conn type {connection_type} was omitted from the bond topology"
                    ),
                ));
            }
            continue;
        };
        let Some(first) = connection_locator(struct_conn, row, "ptnr1") else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                line,
                "_struct_conn first endpoint has missing label identity fields",
            ));
            continue;
        };
        let Some(second) = connection_locator(struct_conn, row, "ptnr2") else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                line,
                "_struct_conn second endpoint has missing label identity fields",
            ));
            continue;
        };
        let order = struct_conn
            .token(row, "_struct_conn.pdbx_value_order")
            .map_or(BondOrder::Unknown, |token| bond_order(&token.value));
        connections.push(CifConnection {
            line,
            first,
            second,
            kind,
            order,
        });
    }
    connections
}

fn parse_component_bonds(
    document: &CifDocument<'_>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Vec<CifComponentBond> {
    let mut bonds = Vec::new();
    for table in document.chem_comp_bond_loops() {
        let required_tags = [
            "_chem_comp_bond.comp_id",
            "_chem_comp_bond.atom_id_1",
            "_chem_comp_bond.atom_id_2",
        ];
        if required_tags.iter().any(|tag| !table.has_column(tag)) {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                0,
                "_chem_comp_bond is missing component or endpoint columns and was ignored",
            ));
            continue;
        }

        for row in table.rows() {
            let line = row.first().map_or(0, |token| token.line);
            let value = |tag: &str| {
                table
                    .token(row, tag)
                    .filter(|token| !token.is_missing())
                    .map(|token| token.value.as_ref().to_owned())
            };
            let (Some(component_id), Some(first_atom), Some(second_atom)) = (
                value("_chem_comp_bond.comp_id"),
                value("_chem_comp_bond.atom_id_1"),
                value("_chem_comp_bond.atom_id_2"),
            ) else {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::UnresolvedConnection,
                    line,
                    "_chem_comp_bond row has a missing component or endpoint and was ignored",
                ));
                continue;
            };
            let aromatic = value("_chem_comp_bond.pdbx_aromatic_flag")
                .is_some_and(|flag| flag.eq_ignore_ascii_case("Y"));
            let order = if aromatic {
                BondOrder::Aromatic
            } else {
                value("_chem_comp_bond.value_order")
                    .map_or(BondOrder::Unknown, |order| bond_order(&order))
            };
            bonds.push(CifComponentBond {
                component_id,
                first_atom,
                second_atom,
                order,
            });
        }
    }
    bonds
}

fn connection_locator<'a>(
    struct_conn: &CifLoop<'_>,
    row: &'a [CifToken<'_>],
    partner: &str,
) -> Option<CifAtomLocator<'a>> {
    let field = |name: &str| struct_conn.token(row, &format!("_struct_conn.{name}"));
    let text = |suffix: &str| field(&format!("{partner}_{suffix}"))?.present_value();
    Some(CifAtomLocator {
        label_asym_id: text("label_asym_id")?,
        label_comp_id: text("label_comp_id")?,
        label_sequence: text("label_seq_id"),
        label_atom_id: text("label_atom_id")?,
        alternate_location: field(&format!("pdbx_{partner}_label_alt_id"))
            .or_else(|| field(&format!("{partner}_label_alt_id")))
            .and_then(CifToken::present_value),
    })
}

fn bond_kind(value: &str) -> Option<BondKind> {
    match value.to_ascii_lowercase().as_str() {
        "metalc" => Some(BondKind::Coordination),
        "covale" | "disulf" | "modres" | "covale_base" | "covale_phosphate" | "covale_sugar" => {
            Some(BondKind::Covalent)
        }
        _ => None,
    }
}

fn bond_order(value: &str) -> BondOrder {
    match value.to_ascii_lowercase().as_str() {
        "sing" | "single" => BondOrder::Single,
        "doub" | "double" => BondOrder::Double,
        "trip" | "triple" => BondOrder::Triple,
        "arom" | "aromatic" => BondOrder::Aromatic,
        _ => BondOrder::Unknown,
    }
}

fn build_topology<'a>(
    model: &CifModel<'a>,
    connections: &[CifConnection<'_>],
    component_bonds: &[CifComponentBond],
    diagnostics: &mut Vec<ImportDiagnostic>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Topology, HashMap<CifAtomIdentity<'a>, usize>), MmcifImportError> {
    let mut builder = TopologyBuilder::new();
    let mut chain_keys = HashMap::new();
    let mut residue_keys = HashMap::new();
    let mut identity_slots = HashMap::new();
    let mut locator_to_atom = HashMap::new();
    let mut duplicate_locators = HashSet::new();
    let mut model_atoms = Vec::with_capacity(model.rows.len());

    for (index, row) in model.rows.iter().enumerate() {
        if index.is_multiple_of(4096) {
            check_cancelled(cancelled)?;
        }
        let chain = add_chain(&mut builder, &mut chain_keys, row)?;
        let residue = add_residue(&mut builder, &mut residue_keys, row, chain)?;
        let atom = builder
            .add_atom(AtomSpec {
                residue,
                name: row.identity.auth_name.to_owned(),
                element: row.element,
                alternate_location: row.identity.alternate_location.map(str::to_owned),
                formal_charge: row.formal_charge,
                source_ids: SourceAtomIdentifiers {
                    serial: row.serial,
                    file_atom_id: row.source_id.map(str::to_owned),
                },
            })
            .map_err(|source| MmcifImportError::Topology { source })?;
        identity_slots.insert(row.identity, identity_slots.len());
        model_atoms.push((row, atom));
        register_locator(
            &mut locator_to_atom,
            &mut duplicate_locators,
            row.identity.locator(),
            atom,
            row.line,
            diagnostics,
        );
    }

    add_explicit_connections(&mut builder, connections, &locator_to_atom, diagnostics)?;
    add_component_bonds(
        &mut builder,
        &model_atoms,
        connections,
        component_bonds,
        &locator_to_atom,
    )?;
    let topology = builder
        .build()
        .map_err(|source| MmcifImportError::Topology { source })?;
    Ok((topology, identity_slots))
}

fn add_chain<'a>(
    builder: &mut TopologyBuilder,
    chain_keys: &mut HashMap<CifChainIdentity<'a>, ChainKey>,
    row: &CifAtom<'a>,
) -> Result<ChainKey, MmcifImportError> {
    if let Some(key) = chain_keys.get(&row.identity.residue.chain) {
        return Ok(*key);
    }
    let key = builder
        .add_chain(ChainSpec {
            auth_asym_id: row.identity.residue.chain.auth_asym_id.map(str::to_owned),
            label_asym_id: Some(row.identity.residue.chain.label_asym_id.to_owned()),
        })
        .map_err(|source| MmcifImportError::Topology { source })?;
    chain_keys.insert(row.identity.residue.chain, key);
    Ok(key)
}

fn add_residue<'a>(
    builder: &mut TopologyBuilder,
    residue_keys: &mut HashMap<CifResidueIdentity<'a>, ResidueKey>,
    row: &CifAtom<'a>,
    chain: ChainKey,
) -> Result<ResidueKey, MmcifImportError> {
    if let Some(key) = residue_keys.get(&row.identity.residue) {
        return Ok(*key);
    }
    let key = builder
        .add_residue(ResidueSpec {
            chain,
            name: row.identity.residue.auth_name.to_owned(),
            auth_sequence: row.identity.residue.auth_sequence.map(ResidueNumber::new),
            label_sequence: row.identity.residue.label_sequence.map(ResidueNumber::new),
            insertion_code: row.identity.residue.insertion_code.map(str::to_owned),
        })
        .map_err(|source| MmcifImportError::Topology { source })?;
    residue_keys.insert(row.identity.residue, key);
    Ok(key)
}

fn register_locator<'a>(
    locator_to_atom: &mut HashMap<CifAtomLocator<'a>, AtomKey>,
    duplicate_locators: &mut HashSet<CifAtomLocator<'a>>,
    locator: CifAtomLocator<'a>,
    atom: AtomKey,
    line: usize,
    diagnostics: &mut Vec<ImportDiagnostic>,
) {
    if duplicate_locators.contains(&locator) {
        return;
    }
    if locator_to_atom.insert(locator, atom).is_some() {
        locator_to_atom.remove(&locator);
        duplicate_locators.insert(locator);
        diagnostics.push(ImportDiagnostic::warning(
            ImportDiagnosticCode::UnresolvedConnection,
            line,
            "duplicate mmCIF label atom identity cannot be used for _struct_conn resolution",
        ));
    }
}

fn add_explicit_connections(
    builder: &mut TopologyBuilder,
    connections: &[CifConnection<'_>],
    locator_to_atom: &HashMap<CifAtomLocator<'_>, AtomKey>,
    diagnostics: &mut Vec<ImportDiagnostic>,
) -> Result<(), MmcifImportError> {
    for connection in connections {
        let Some(&first) = locator_to_atom.get(&connection.first) else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                connection.line,
                "_struct_conn first endpoint does not uniquely match an atom_site row",
            ));
            continue;
        };
        let Some(&second) = locator_to_atom.get(&connection.second) else {
            diagnostics.push(ImportDiagnostic::warning(
                ImportDiagnosticCode::UnresolvedConnection,
                connection.line,
                "_struct_conn second endpoint does not uniquely match an atom_site row",
            ));
            continue;
        };
        match builder.add_bond(BondSpec {
            atom_a: first,
            atom_b: second,
            order: connection.order,
            kind: connection.kind,
            source: BondSource::ExplicitFile,
        }) {
            Ok(()) => {}
            Err(TopologyBuildError::DuplicateBond { .. }) => {
                diagnostics.push(ImportDiagnostic::warning(
                    ImportDiagnosticCode::DuplicateConnection,
                    connection.line,
                    "duplicate _struct_conn pair was ignored",
                ));
            }
            Err(source) => return Err(MmcifImportError::Topology { source }),
        }
    }
    Ok(())
}

fn add_component_bonds(
    builder: &mut TopologyBuilder,
    model_atoms: &[(&CifAtom<'_>, AtomKey)],
    connections: &[CifConnection<'_>],
    component_bonds: &[CifComponentBond],
    locator_to_atom: &HashMap<CifAtomLocator<'_>, AtomKey>,
) -> Result<(), MmcifImportError> {
    type AtomsByName<'a> = HashMap<&'a str, Vec<(&'a CifAtom<'a>, AtomKey)>>;

    if component_bonds.is_empty() {
        return Ok(());
    }
    let mut explicit_pairs = HashSet::new();
    for connection in connections {
        if let (Some(&first), Some(&second)) = (
            locator_to_atom.get(&connection.first),
            locator_to_atom.get(&connection.second),
        ) {
            explicit_pairs.insert(normalized_atom_pair(first, second));
        }
    }

    let mut atoms_by_residue = HashMap::<&CifResidueIdentity<'_>, AtomsByName<'_>>::new();
    let mut residue_order = Vec::new();
    let mut seen_residues = HashSet::new();
    for &(row, atom) in model_atoms {
        let residue = &row.identity.residue;
        if seen_residues.insert(residue) {
            residue_order.push(residue);
        }
        atoms_by_residue
            .entry(residue)
            .or_default()
            .entry(row.identity.label_name)
            .or_default()
            .push((row, atom));
    }
    let mut bonds_by_component = HashMap::<&str, Vec<&CifComponentBond>>::new();
    for bond in component_bonds {
        bonds_by_component
            .entry(&bond.component_id)
            .or_default()
            .push(bond);
    }

    let mut added_pairs = HashSet::new();
    for residue in residue_order {
        let Some(bonds) = bonds_by_component.get(residue.label_name) else {
            continue;
        };
        let atoms_by_name = &atoms_by_residue[residue];
        for component_bond in bonds {
            let (Some(first_atoms), Some(second_atoms)) = (
                atoms_by_name.get(component_bond.first_atom.as_str()),
                atoms_by_name.get(component_bond.second_atom.as_str()),
            ) else {
                continue;
            };
            for &(first_row, first) in first_atoms {
                for &(second_row, second) in second_atoms {
                    let compatible_altloc = first_row
                        .identity
                        .alternate_location
                        .zip(second_row.identity.alternate_location)
                        .is_none_or(|(first, second)| first == second);
                    if !compatible_altloc {
                        continue;
                    }
                    let pair = normalized_atom_pair(first, second);
                    if explicit_pairs.contains(&pair) {
                        continue;
                    }
                    if !added_pairs.insert(pair) {
                        continue;
                    }
                    builder
                        .add_bond(BondSpec {
                            atom_a: first,
                            atom_b: second,
                            order: component_bond.order,
                            kind: BondKind::Covalent,
                            source: BondSource::ComponentDictionary,
                        })
                        .map_err(|source| MmcifImportError::Topology { source })?;
                }
            }
        }
    }
    Ok(())
}

fn normalized_atom_pair(first: AtomKey, second: AtomKey) -> (AtomKey, AtomKey) {
    if first <= second {
        (first, second)
    } else {
        (second, first)
    }
}

fn build_frame(
    topology: &Topology,
    identity_slots: &HashMap<CifAtomIdentity<'_>, usize>,
    model: &CifModel<'_>,
    unit_cell: Option<UnitCell>,
) -> Result<CoordinateFrame, MmcifImportError> {
    use crate::model_frame::{AtomRow, FrameError, assemble};

    let rows = model.rows.iter().map(|row| AtomRow {
        identity: &row.identity,
        line: row.line,
        position: row.position,
        occupancy: row.occupancy,
        b_factor: row.b_factor,
    });
    assemble(topology, identity_slots, rows, unit_cell).map_err(|error| match error {
        FrameError::MissingIdentity(line) => MmcifImportError::ModelIdentityMismatch {
            line,
            model_number: model.number,
        },
        FrameError::InvalidFrame(source) => MmcifImportError::CoordinateFrame {
            model_number: model.number,
            source,
        },
    })
}

fn ensure_unique_atom_identities(model: &CifModel<'_>) -> Result<(), MmcifImportError> {
    let rows = model.rows.iter().map(|row| (&row.identity, row.line));
    if let Some(line) = crate::model_frame::duplicate_line(rows) {
        return Err(MmcifImportError::DuplicateAtomIdentity {
            line,
            model_number: model.number,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use axmol_core::{BondOrder, Element};

    use super::*;
    use crate::{ImportDiagnosticCode, ImportFormat, import_text};

    const ATOM_SITE_COLUMNS: &str = r"
_atom_site.group_PDB
_atom_site.id
_atom_site.type_symbol
_atom_site.label_atom_id
_atom_site.label_alt_id
_atom_site.label_comp_id
_atom_site.label_asym_id
_atom_site.label_seq_id
_atom_site.auth_atom_id
_atom_site.auth_comp_id
_atom_site.auth_asym_id
_atom_site.auth_seq_id
_atom_site.pdbx_PDB_ins_code
_atom_site.Cartn_x
_atom_site.Cartn_y
_atom_site.Cartn_z
_atom_site.occupancy
_atom_site.B_iso_or_equiv
_atom_site.pdbx_PDB_model_num
_atom_site.pdbx_formal_charge
";

    #[allow(clippy::too_many_arguments)]
    fn atom_site_row(
        id: i32,
        element: &str,
        label_atom: &str,
        altloc: &str,
        position: [f64; 3],
        occupancy: f32,
        b_factor: f32,
        model: i32,
        charge: i8,
    ) -> String {
        format!(
            "ATOM {id} {element} '{label_atom}' {altloc} GLY AA 42 {label_atom} GLY A 42 A {x} {y} {z} {occupancy} {b_factor} {model} {charge:+}",
            x = position[0],
            y = position[1],
            z = position[2],
        )
    }

    fn standard_input() -> String {
        format!(
            r"data_demo
_entry.id
;
quoted free-text value
;
_cell.length_a 10.0
_cell.length_b 20.0
_cell.length_c 30.0
_cell.angle_alpha 90.0
_cell.angle_beta 90.0
_cell.angle_gamma 120.0
loop_
{ATOM_SITE_COLUMNS}
{first_n}
{first_ca}
{second_ca}
{second_n}
loop_
_struct_conn.conn_type_id
_struct_conn.pdbx_value_order
_struct_conn.ptnr1_label_asym_id
_struct_conn.ptnr1_label_comp_id
_struct_conn.ptnr1_label_seq_id
_struct_conn.ptnr1_label_atom_id
_struct_conn.pdbx_ptnr1_label_alt_id
_struct_conn.ptnr2_label_asym_id
_struct_conn.ptnr2_label_comp_id
_struct_conn.ptnr2_label_seq_id
_struct_conn.ptnr2_label_atom_id
_struct_conn.pdbx_ptnr2_label_alt_id
covale sing AA GLY 42 N B AA GLY 42 CA .
#
",
            first_n = atom_site_row(1, "N", "N", "B", [1.0, 2.0, 3.0], 0.5, 10.0, 1, 1),
            first_ca = atom_site_row(2, "C", "CA", ".", [4.0, 5.0, 6.0], 1.0, 20.0, 1, 0),
            second_ca = atom_site_row(2, "C", "CA", ".", [20.0, 0.0, 0.0], 0.7, 21.0, 2, 0),
            second_n = atom_site_row(1, "N", "N", "B", [10.0, 0.0, 0.0], 0.6, 11.0, 2, 1),
        )
    }

    #[test]
    fn normalizes_auth_and_label_metadata_reordered_models_and_struct_conn() {
        let result = import_text(ImportFormat::Mmcif, &standard_input())
            .expect("mmCIF should import through the format dispatcher");
        assert_eq!(result.diagnostics(), []);
        assert_eq!(result.structures().len(), 1);

        let structure = &result.structures()[0];
        let topology = structure.topology();
        assert_eq!(topology.chains()[0].auth_asym_id(), Some("A"));
        assert_eq!(topology.chains()[0].label_asym_id(), Some("AA"));
        assert_eq!(topology.residues()[0].auth_sequence().unwrap().raw(), "42");
        assert_eq!(topology.residues()[0].label_sequence().unwrap().raw(), "42");
        assert_eq!(topology.atoms()[0].alternate_location(), Some("B"));
        assert_eq!(topology.atoms()[0].formal_charge(), Some(1));
        assert_eq!(
            topology.atoms()[0].source_ids().file_atom_id.as_deref(),
            Some("1")
        );
        assert_eq!(
            topology.atoms()[0].element(),
            Element::from_atomic_number(7).unwrap()
        );
        assert_eq!(topology.bonds().len(), 1);
        assert_eq!(topology.bonds()[0].order(), BondOrder::Single);
        assert_eq!(structure.provenance().format(), ImportFormat::Mmcif);
        assert_eq!(structure.provenance().model_numbers(), &[Some(1), Some(2)]);

        let lengths = structure.frames()[0]
            .unit_cell()
            .unwrap()
            .lengths_angstrom();
        for (actual, expected) in lengths.into_iter().zip([10.0, 20.0, 30.0]) {
            assert!((actual - expected).abs() < f64::EPSILON);
        }
        let positions: HashMap<_, _> = structure.frames()[1]
            .present_positions()
            .map(|(index, position)| {
                (
                    topology.atom_by_index(index).unwrap().name().to_owned(),
                    position,
                )
            })
            .collect();
        assert_eq!(positions.get("N"), Some(&[10.0, 0.0, 0.0]));
        assert_eq!(positions.get("CA"), Some(&[20.0, 0.0, 0.0]));
    }

    #[test]
    fn local_ccd_supplies_component_bonds_and_preserves_file_precedence() {
        use axmol_core::{BondKind, BondSource};

        let dir = tempfile::tempdir().unwrap();
        let bonds = "\nloop_\n_chem_comp_bond.comp_id\n_chem_comp_bond.atom_id_1\n\
                     _chem_comp_bond.atom_id_2\n_chem_comp_bond.value_order\n\
                     _chem_comp_bond.pdbx_aromatic_flag\n";
        std::fs::write(
            dir.path().join("GLY.cif"),
            format!("data_GLY\n_chem_comp.id GLY\n{bonds}GLY N CA doub Y\n"),
        )
        .unwrap();
        let standard = standard_input();
        let (input, _) = standard.split_once("loop_\n_struct_conn").unwrap();
        let parse = |text: &str| {
            let result = import_mmcif_text_with_ccd(text, Some(dir.path()), &|| false).unwrap();
            assert_eq!(result.diagnostics(), []);
            let structure = &result.structures()[0];
            assert_eq!(structure.frames().len(), 2);
            let [bond] = structure.topology().bonds() else {
                panic!("expected one bond");
            };
            (bond.order(), bond.kind(), bond.source())
        };
        assert_eq!(
            parse(input),
            (
                BondOrder::Aromatic,
                BondKind::Covalent,
                BondSource::ComponentDictionary
            )
        );
        let embedded = format!("{input}{bonds}GLY N CA sing N\n");
        assert_eq!(
            parse(&embedded),
            (
                BondOrder::Single,
                BondKind::Covalent,
                BondSource::ComponentDictionary
            )
        );
        assert_eq!(
            parse(&standard.replace("covale sing", "metalc doub")),
            (
                BondOrder::Double,
                BondKind::Coordination,
                BondSource::ExplicitFile
            )
        );
    }

    #[test]
    fn mmcif_export_roundtrips_distinct_author_and_label_ids_across_models() {
        use crate::{ExportFrames, export_structure_frames, import_file};

        let input = standard_input()
            .replace(
                "GLY AA 42 N GLY A 42",
                "GLY AA 42 'N author' AUTH LongChain_1 -12",
            )
            .replace(
                "GLY AA 42 CA GLY A 42",
                "GLY AA 42 '?' AUTH LongChain_1 -12",
            )
            .replace("covale sing", "metalc doub");
        let source = import_text(ImportFormat::Mmcif, &input).unwrap();
        assert_eq!(source.diagnostics(), []);
        let source = &source.structures()[0];
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("models.cif.gz");
        assert_eq!(
            export_structure_frames(source, ExportFrames::All, None, &path).unwrap(),
            2
        );
        let result = import_file(path).unwrap();
        assert_eq!(result.diagnostics(), []);
        assert_eq!(result.structures().len(), 1);
        let roundtrip = &result.structures()[0];
        assert_eq!(roundtrip.frames().len(), source.frames().len());
        for (written, original) in roundtrip.frames().iter().zip(source.frames()) {
            assert!(written.present_positions().eq(original.present_positions()));
            assert_eq!(written.unit_cell(), original.unit_cell());
            for (index, _) in original.present_positions() {
                assert_eq!(written.occupancy(index), original.occupancy(index));
                assert_eq!(written.b_factor(index), original.b_factor(index));
            }
        }
        assert_eq!(roundtrip.provenance().model_numbers(), &[Some(1), Some(2)]);
        let topology = roundtrip.topology();
        assert_eq!(topology.chains()[0].auth_asym_id(), Some("LongChain_1"));
        assert_eq!(topology.chains()[0].label_asym_id(), Some("AA"));
        assert_eq!(topology.residues()[0].name(), "AUTH");
        assert_eq!(topology.residues()[0].auth_sequence().unwrap().raw(), "-12");
        assert_eq!(topology.residues()[0].label_sequence().unwrap().raw(), "42");
        assert_eq!(topology.residues()[0].insertion_code(), Some("A"));
        assert_eq!(topology.atoms()[0].name(), "N author");
        assert_eq!(topology.atoms()[0].alternate_location(), Some("B"));
        assert_eq!(topology.atoms()[0].formal_charge(), Some(1));
        assert_eq!(topology.atoms()[1].name(), "?");
        assert_eq!(roundtrip.cif_labels[0].atom, "N");
        assert_eq!(roundtrip.cif_labels[0].residue, "GLY");
        assert_eq!(topology.bonds().len(), 1);
        let bond_fields = |topology: &axmol_core::Topology| {
            let bond = &topology.bonds()[0];
            (
                topology.atom_index(bond.atom_a()).unwrap(),
                topology.atom_index(bond.atom_b()).unwrap(),
                bond.order(),
                bond.kind(),
                bond.source(),
            )
        };
        assert_eq!(bond_fields(topology), bond_fields(source.topology()));
    }

    #[test]
    fn splits_models_with_different_atom_identity_sets() {
        let input = format!(
            "data_models\nloop_\n{ATOM_SITE_COLUMNS}\n{}\n{}\n",
            atom_site_row(1, "N", "N", ".", [0.0, 0.0, 0.0], 1.0, 1.0, 1, 0),
            atom_site_row(1, "O", "O", ".", [0.0, 0.0, 0.0], 1.0, 1.0, 2, 0),
        );
        let result = import_mmcif_text(&input).expect("mmCIF should import");
        assert_eq!(result.structures().len(), 2);
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == ImportDiagnosticCode::ModelTopologySplit)
        );
    }

    #[test]
    fn keeps_only_topology_bonds_from_struct_conn() {
        let input = standard_input().replace(
            "covale sing AA GLY 42 N B AA GLY 42 CA .",
            "hydrog ? AA GLY 42 N B AA GLY 42 CA .\n\
             hydrog ? AA GLY 42 N B AA GLY 42 CA .\n\
             saltbr ? AA GLY 42 N B AA GLY 42 CA .\n\
             covale sing AA GLY 42 N B AA GLY 42 CA .",
        );
        let result = import_mmcif_text(&input).unwrap();
        let [bond] = result.structures()[0].topology().bonds() else {
            panic!("only the covalent annotation should create a bond");
        };
        assert_eq!(bond.kind(), BondKind::Covalent);
        assert_eq!(bond.order(), BondOrder::Single);
        assert_eq!(result.diagnostics().len(), 2);
        for (diagnostic, kind) in result.diagnostics().iter().zip(["hydrog", "saltbr"]) {
            assert_eq!(diagnostic.code(), ImportDiagnosticCode::UnsupportedFeature);
            assert!(diagnostic.message().contains(kind));
        }
    }

    #[test]
    fn reports_unresolved_struct_conn_without_fabricating_a_bond() {
        let input = format!(
            "data_connection\nloop_\n{ATOM_SITE_COLUMNS}\n{}\nloop_\n_struct_conn.conn_type_id\n_struct_conn.ptnr1_label_asym_id\n_struct_conn.ptnr1_label_comp_id\n_struct_conn.ptnr1_label_atom_id\n_struct_conn.ptnr2_label_asym_id\n_struct_conn.ptnr2_label_comp_id\n_struct_conn.ptnr2_label_atom_id\ncovale AA GLY N AA GLY O\n",
            atom_site_row(1, "N", "N", ".", [0.0, 0.0, 0.0], 1.0, 1.0, 1, 0),
        );
        let result = import_mmcif_text(&input).expect("mmCIF should import");
        assert_eq!(result.structures()[0].topology().bonds(), []);
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == ImportDiagnosticCode::UnresolvedConnection)
        );
    }

    #[test]
    fn omits_an_incomplete_unit_cell_with_its_source_location() {
        let input = format!(
            "data_cell\n_cell.length_a 10.0\nloop_\n{ATOM_SITE_COLUMNS}\n{}\n",
            atom_site_row(1, "N", "N", ".", [0.0, 0.0, 0.0], 1.0, 1.0, 1, 0),
        );
        let result = import_mmcif_text(&input).expect("mmCIF should import");

        assert!(result.structures()[0].frames()[0].unit_cell().is_none());
        let diagnostic = result
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.code() == ImportDiagnosticCode::InvalidUnitCell)
            .expect("incomplete _cell should produce a diagnostic");
        assert_eq!(diagnostic.location().line(), 2);
    }

    #[test]
    fn rejects_missing_required_coordinate() {
        let row = atom_site_row(1, "N", "N", ".", [0.0, 0.0, 0.0], 1.0, 1.0, 1, 0)
            .replacen("0 0 0", ". 0 0", 1);
        let input = format!("data_invalid\nloop_\n{ATOM_SITE_COLUMNS}\n{row}\n");
        assert!(matches!(
            import_mmcif_text(&input),
            Err(MmcifImportError::MissingAtomSiteValue {
                tag: "_atom_site.cartn_x",
                ..
            })
        ));
    }

    #[test]
    fn rejects_incomplete_loop_rows() {
        let input = "data_invalid\nloop_\n_atom_site.group_PDB\n_atom_site.label_atom_id\nATOM\n";
        assert!(matches!(
            import_mmcif_text(input),
            Err(MmcifImportError::IncompleteLoopRow { .. })
        ));
    }

    #[test]
    fn rejects_unsupported_whitespace_at_the_source_line() {
        let error = import_mmcif_text("data_fixture\n\x0c").unwrap_err();
        assert!(matches!(
            error,
            MmcifImportError::InvalidWhitespace { line: 2 }
        ));
    }
}
