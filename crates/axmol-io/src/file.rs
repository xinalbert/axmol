use std::{
    error::Error,
    fmt,
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

use flate2::bufread::MultiGzDecoder;

use crate::{ImportError, ImportFormat, ImportResult, gro, import_text};

/// Initial budget for a text structure file after decompression.
pub const TEXT_BYTE_LIMIT: usize = 128 * 1024 * 1024;

/// Failure in file dispatch, decompression, or parsing.
#[derive(Debug)]
pub enum FileImportError {
    UnsupportedExtension,
    FormatMismatch {
        expected: ImportFormat,
        detected: ImportFormat,
    },
    CompressionMismatch,
    Read(io::Error),
    TooLarge {
        limit: usize,
    },
    InvalidText(std::str::Utf8Error),
    Parse(ImportError),
}

impl fmt::Display for FileImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedExtension => f.write_str("unsupported structure filename extension"),
            Self::FormatMismatch { expected, detected } => {
                write!(
                    f,
                    "filename indicates {expected}, but the content looks like {detected}"
                )
            }
            Self::CompressionMismatch => f.write_str("gzip filename and file signature disagree"),
            Self::Read(error) => write!(f, "could not read or decompress structure: {error}"),
            Self::TooLarge { limit } => {
                write!(f, "structure exceeds the decoded limit of {limit} bytes")
            }
            Self::InvalidText(error) => write!(f, "structure is not UTF-8 text: {error}"),
            Self::Parse(error) => error.fmt(f),
        }
    }
}

impl Error for FileImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::InvalidText(error) => Some(error),
            Self::Parse(error) => Some(error),
            _ => None,
        }
    }
}

/// Opens a supported structure path. A final `.gz` suffix wraps the inner format.
///
/// # Errors
///
/// Returns a diagnostic error for unsupported paths, damaged compression, oversized
/// decoded text, recognized format mismatches, and parser failures.
pub fn import_file(path: impl AsRef<Path>) -> Result<ImportResult, FileImportError> {
    let path = path.as_ref();
    let extension = path.extension().and_then(|ext| ext.to_str());
    let gzip = extension.is_some_and(|ext| ext.eq_ignore_ascii_case("gz"));
    let extension = if gzip {
        path.file_stem()
            .and_then(|stem| Path::new(stem).extension())
            .and_then(|ext| ext.to_str())
    } else {
        extension
    };
    let format = match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("ent" | "pdb") => ImportFormat::Pdb,
        Some("cif" | "mmcif") => ImportFormat::Mmcif,
        Some("mol") => ImportFormat::Mol,
        Some("sdf") => ImportFormat::Sdf,
        Some("mol2") => ImportFormat::Mol2,
        Some("gro") => ImportFormat::Gro,
        Some("xyz") => ImportFormat::Xyz,
        _ => return Err(FileImportError::UnsupportedExtension),
    };
    let mut reader = BufReader::new(File::open(path).map_err(FileImportError::Read)?);
    let gzip_signature = reader
        .fill_buf()
        .map_err(FileImportError::Read)?
        .starts_with(&[0x1f, 0x8b]);
    if gzip_signature != gzip {
        return Err(FileImportError::CompressionMismatch);
    }
    let bytes = if gzip {
        read_bounded(MultiGzDecoder::new(reader), TEXT_BYTE_LIMIT)?
    } else {
        read_bounded(reader, TEXT_BYTE_LIMIT)?
    };
    let text = std::str::from_utf8(&bytes).map_err(FileImportError::InvalidText)?;
    let text = text.trim_start_matches('\u{feff}');
    if let Some(detected) = detect_text_format(text)
        && detected != format
        && !matches!((detected, format), (ImportFormat::Mol, ImportFormat::Sdf))
    {
        return Err(FileImportError::FormatMismatch {
            expected: format,
            detected,
        });
    }
    import_text(format, text).map_err(FileImportError::Parse)
}

fn read_bounded(reader: impl Read, limit: usize) -> Result<Vec<u8>, FileImportError> {
    let mut decoded = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut decoded)
        .map_err(FileImportError::Read)?;
    if decoded.len() > limit {
        return Err(FileImportError::TooLarge { limit });
    }
    Ok(decoded)
}

/// Recognizes signatures for supported text formats. Malformed input still goes
/// through the selected parser to obtain the exact error.
#[must_use]
pub fn detect_text_format(text: &str) -> Option<ImportFormat> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if gro::has_signature(text) {
        return Some(ImportFormat::Gro);
    }
    if crate::ligand::xyz::has_signature(text) {
        return Some(ImportFormat::Xyz);
    }
    if text.lines().nth(3).is_some_and(|line| {
        let version = line.trim_end();
        (version.ends_with("V2000") || version.ends_with("V3000"))
            && line
                .get(..6)
                .is_some_and(|counts| counts.bytes().all(|b| b == b' ' || b.is_ascii_digit()))
    }) {
        return Some(if text.lines().any(|line| line.trim() == "$$$$") {
            ImportFormat::Sdf
        } else {
            ImportFormat::Mol
        });
    }
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or_default();
    if first.starts_with("data_") {
        return Some(ImportFormat::Mmcif);
    }
    if first.starts_with("@<TRIPOS>") {
        return Some(ImportFormat::Mol2);
    }
    text.lines()
        .take(128)
        .any(|line| {
            ["HEADER", "ATOM  ", "HETATM", "MODEL ", "CRYST1"]
                .iter()
                .any(|prefix| line.starts_with(prefix))
        })
        .then_some(ImportFormat::Pdb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_decoded_payload() {
        assert_eq!(read_bounded(&b"123"[..], 3).unwrap(), b"123");
        assert!(matches!(
            read_bounded(&b"1234"[..], 3),
            Err(FileImportError::TooLarge { limit: 3 })
        ));
    }
}
