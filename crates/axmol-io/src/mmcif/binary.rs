//! `BinaryCIF` transport for the shared PDBx/mmCIF adapter.

mod encoding;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    mem::size_of,
    path::Path,
};

use serde::Deserialize;

use super::{CifDocument, CifLoop, CifToken, MmcifImportError, ccd::LocalCcd, normalize_cif};
use crate::{ImportResult, TEXT_BYTE_LIMIT};
use encoding::{EncodedData, Values};

const DOCUMENT_BYTE_LIMIT: usize = 256 * 1024 * 1024;

/// Failure while decoding `BinaryCIF` or normalizing its PDBx/mmCIF data.
#[derive(Debug)]
pub enum BinaryCifImportError {
    MessagePack(rmp_serde::decode::Error),
    UnsupportedVersion(String),
    TooLarge {
        limit: usize,
    },
    MissingAtomSite,
    InvalidCategory {
        category: String,
        reason: String,
    },
    InvalidColumn {
        tag: String,
        reason: &'static str,
    },
    Normalize {
        block: String,
        source: MmcifImportError,
    },
    Cancelled,
}

impl fmt::Display for BinaryCifImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MessagePack(error) => write!(f, "invalid BinaryCIF MessagePack: {error}"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "unsupported BinaryCIF version {version:?}; expected 0.3.x"
            ),
            Self::TooLarge { limit } => {
                write!(f, "BinaryCIF exceeds the decoding budget of {limit} bytes")
            }
            Self::MissingAtomSite => {
                f.write_str("BinaryCIF contains no PDBx/mmCIF _atom_site category")
            }
            Self::InvalidCategory { category, reason } => {
                write!(f, "BinaryCIF {category}: {reason}")
            }
            Self::InvalidColumn { tag, reason } => write!(f, "BinaryCIF {tag}: {reason}"),
            Self::Normalize { block, source } => write!(
                f,
                "BinaryCIF block {block:?} (decoded row numbers): {source}"
            ),
            Self::Cancelled => f.write_str("BinaryCIF import cancelled"),
        }
    }
}

impl Error for BinaryCifImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::MessagePack(error) => Some(error),
            Self::Normalize { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File<'a> {
    version: &'a str,
    #[serde(borrow)]
    data_blocks: Vec<Block<'a>>,
}

#[derive(Deserialize)]
struct Block<'a> {
    header: &'a str,
    #[serde(borrow)]
    categories: Vec<Category<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Category<'a> {
    name: &'a str,
    row_count: usize,
    #[serde(borrow)]
    columns: Vec<Column<'a>>,
}

#[derive(Deserialize)]
struct Column<'a> {
    name: &'a str,
    #[serde(borrow)]
    data: EncodedData<'a>,
    #[serde(borrow, default)]
    mask: Option<EncodedData<'a>>,
}

/// Imports an uncompressed `BinaryCIF` 0.3 file from bytes. Each structure-bearing
/// data block is normalized independently. Numeric values retain the precision
/// available in the input encoding, with coordinates in Å.
///
/// # Errors
/// Returns a diagnostic for malformed or unsupported encodings, resource limits,
/// or a block that cannot be normalized as a PDBx/mmCIF structure.
pub fn import_binary_cif(bytes: &[u8]) -> Result<ImportResult, BinaryCifImportError> {
    import_cancellable(bytes, None, &|| false)
}

pub(crate) fn import_cancellable(
    bytes: &[u8],
    ccd_directory: Option<&Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, BinaryCifImportError> {
    if bytes.len() > TEXT_BYTE_LIMIT {
        return Err(BinaryCifImportError::TooLarge {
            limit: TEXT_BYTE_LIMIT,
        });
    }
    check_cancelled(cancelled)?;
    let mut decoder = rmp_serde::Deserializer::from_read_ref(bytes);
    decoder.set_max_depth(32);
    let file = File::deserialize(&mut decoder).map_err(BinaryCifImportError::MessagePack)?;
    if file
        .version
        .strip_prefix("0.3.")
        .and_then(|patch| patch.parse::<u32>().ok())
        .is_none()
    {
        return Err(BinaryCifImportError::UnsupportedVersion(
            file.version.into(),
        ));
    }

    let ccd = LocalCcd {
        directory: ccd_directory,
        cancelled,
    };
    let mut remaining = DOCUMENT_BYTE_LIMIT;
    let mut result = ImportResult::new(Vec::new(), Vec::new());
    for block in file.data_blocks {
        check_cancelled(cancelled)?;
        if !block
            .categories
            .iter()
            .any(|category| category.name.eq_ignore_ascii_case("_atom_site"))
        {
            continue;
        }
        let mut document = CifDocument {
            items: HashMap::new(),
            loops: Vec::new(),
        };
        let mut seen = HashSet::new();
        let mut first_row = 1;
        for category in block.categories {
            let name = category.name.to_ascii_lowercase();
            if !matches!(
                name.as_str(),
                "_atom_site"
                    | "_cell"
                    | "_struct_conn"
                    | "_chem_comp_bond"
                    | "_struct_conf"
                    | "_struct_sheet_range"
                    | "_entity_poly_seq"
                    | "_struct_asym"
                    | "_pdbx_poly_seq_scheme"
                    | "_pdbx_struct_assembly_gen"
                    | "_pdbx_struct_oper_list"
            ) {
                continue;
            }
            if !seen.insert(name.clone()) {
                return Err(BinaryCifImportError::InvalidCategory {
                    category: name,
                    reason: format!("repeated category in block {:?}", block.header),
                });
            }
            if name == "_cell" && category.row_count > 1 {
                return Err(BinaryCifImportError::InvalidCategory {
                    category: name,
                    reason: "expected a single cell per block".into(),
                });
            }
            let data = decode_category(&name, category, first_row, &mut remaining, cancelled)?;
            first_row += data.rows().len();
            if name == "_cell" {
                let row = data.values.into_owned();
                if !row.is_empty() {
                    let mut tags = vec![String::new(); row.len()];
                    for (tag, index) in data.columns {
                        tags[index] = tag;
                    }
                    document.items.extend(tags.into_iter().zip(row));
                }
            } else {
                document.loops.push(data);
            }
        }
        let imported = normalize_cif(&document, &ccd).map_err(|source| match source {
            MmcifImportError::Cancelled => BinaryCifImportError::Cancelled,
            source => BinaryCifImportError::Normalize {
                block: block.header.into(),
                source,
            },
        })?;
        result.structures.extend(imported.structures);
        result.diagnostics.extend(imported.diagnostics);
    }
    check_cancelled(cancelled)?;
    if result.structures.is_empty() {
        return Err(BinaryCifImportError::MissingAtomSite);
    }
    Ok(result)
}

fn decode_category(
    name: &str,
    category: Category<'_>,
    first_row: usize,
    remaining: &mut usize,
    cancelled: &impl Fn() -> bool,
) -> Result<CifLoop<'static>, BinaryCifImportError> {
    let nrows = category.row_count;
    let ncolumns = category.columns.len();
    if ncolumns == 0 {
        return Err(BinaryCifImportError::InvalidCategory {
            category: name.into(),
            reason: "expected at least one column".into(),
        });
    }
    let token_count = nrows.checked_mul(ncolumns);
    reserve(
        remaining,
        token_count.and_then(|count| count.checked_mul(size_of::<CifToken<'_>>())),
    )?;
    let mut tokens = Vec::new();
    let mut columns = HashMap::new();
    for (index, column) in category.columns.into_iter().enumerate() {
        check_cancelled(cancelled)?;
        let tag = format!("{name}.{}", column.name.to_ascii_lowercase());
        let invalid = |reason| BinaryCifImportError::InvalidColumn {
            tag: tag.clone(),
            reason,
        };
        let values = column.data.decode().map_err(invalid)?;
        if values.len() != nrows {
            return Err(invalid("value count does not match category row count"));
        }
        if index == 0 {
            tokens.resize_with(nrows * ncolumns, || CifToken {
                value: Cow::Borrowed(""),
                line: 0,
                quoted: false,
            });
        }
        let mask = column
            .mask
            .map(|mask| match mask.decode()? {
                Values::Integers(values) if values.len() == nrows => Ok(values),
                _ => Err("mask must contain one integer per category row"),
            })
            .transpose()
            .map_err(invalid)?;
        for (line, row) in tokens.chunks_exact_mut(ncolumns).enumerate() {
            if line % 4096 == 0 {
                check_cancelled(cancelled)?;
            }
            let (value, quoted) = match mask.as_ref().map_or(0, |mask| mask[line]) {
                0 => values.token(line, remaining)?,
                missing @ (1 | 2) => {
                    reserve(remaining, Some(1))?;
                    (if missing == 1 { "." } else { "?" }.into(), false)
                }
                _ => return Err(invalid("mask values must be in 0..=2")),
            };
            row[index] = CifToken {
                value: Cow::Owned(value),
                line: line + first_row,
                quoted,
            };
        }
        if columns.insert(tag.clone(), index).is_some() {
            return Err(invalid("repeated column"));
        }
    }
    Ok(CifLoop {
        columns,
        values: Cow::Owned(tokens),
    })
}

fn reserve(remaining: &mut usize, size: Option<usize>) -> Result<(), BinaryCifImportError> {
    *remaining = size.and_then(|size| remaining.checked_sub(size)).ok_or(
        BinaryCifImportError::TooLarge {
            limit: DOCUMENT_BYTE_LIMIT,
        },
    )?;
    Ok(())
}

fn check_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), BinaryCifImportError> {
    if cancelled() {
        Err(BinaryCifImportError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, io::Read};

    use super::*;

    #[test]
    fn mask_preserves_missing_and_unknown_as_distinct_tokens() {
        // MessagePack encoding metadata for an unsigned byte array with three values.
        let prefix = b"\x82\xa8encoding\x91\x82\xa4kind\xa9ByteArray\xa4type\x04\xa4data\xc4\x03";
        let data = [prefix.as_slice(), &[0, 9, 9]].concat();
        let mask = [prefix.as_slice(), &[0, 1, 2]].concat();
        let table = decode_category(
            "_test",
            Category {
                name: "_test",
                row_count: 3,
                columns: vec![Column {
                    name: "field",
                    data: rmp_serde::from_slice(&data).unwrap(),
                    mask: Some(rmp_serde::from_slice(&mask).unwrap()),
                }],
            },
            10,
            &mut 1024,
            &|| false,
        )
        .unwrap();
        let rows: Vec<_> = table.rows().collect();
        assert_eq!(rows[0][0].value, "0");
        assert!(!rows[0][0].is_missing());
        assert_eq!(rows[1][0].value, ".");
        assert!(rows[1][0].is_missing());
        assert_eq!(rows[2][0].value, "?");
        assert!(rows[2][0].is_missing());
        assert_eq!(rows[2][0].line, 12);
    }

    #[test]
    fn import_can_be_cancelled_during_category_decoding() {
        let gzip = include_bytes!("../../tests/fixtures/rcsb/1crn.bcif.gz");
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(gzip.as_slice())
            .read_to_end(&mut bytes)
            .unwrap();
        let calls = Cell::new(0);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() == 8
        };
        assert!(matches!(
            import_cancellable(&bytes, None, &cancelled),
            Err(BinaryCifImportError::Cancelled)
        ));
        assert_eq!(calls.get(), 8);
    }
}
