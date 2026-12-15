use std::{
    env,
    error::Error,
    fmt,
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

use flate2::bufread::MultiGzDecoder;

use crate::{
    ImportError, ImportFormat, ImportResult,
    gromacs::gro,
    import_text_cancellable,
    mmcif::{self, binary},
};

/// Budget for a structure file after decompression, including `BinaryCIF`.
pub const TEXT_BYTE_LIMIT: usize = 128 * 1024 * 1024;

pub(crate) fn read_text(reader: impl Read, limit: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut reader = reader.take(limit as u64 + 1);
    reader.read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("structure input exceeds {limit} bytes"),
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Failure in file dispatch, decompression, or parsing.
#[derive(Debug)]
pub enum FileImportError {
    Cancelled,
    UnsupportedExtension,
    GromacsCoordinatesRequired,
    MdCoordinatesRequired,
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
    Fasta {
        line: usize,
        reason: &'static str,
    },
    Smiles {
        line: usize,
        reason: String,
    },
    Inchi {
        line: usize,
        reason: String,
    },
    Parse(ImportError),
}

impl fmt::Display for FileImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("file import cancelled"),
            Self::UnsupportedExtension => f.write_str("unsupported structure filename extension"),
            Self::GromacsCoordinatesRequired => {
                f.write_str("a GROMACS topology requires a matching .gro coordinate file")
            }
            Self::MdCoordinatesRequired => {
                f.write_str("the topology requires a separate coordinate file; use open_topology")
            }
            Self::FormatMismatch { expected, detected } => {
                write!(
                    f,
                    "filename indicates {expected}, but the content looks like {detected}"
                )
            }
            Self::CompressionMismatch => f.write_str("gzip filename and file signature disagree"),
            Self::Read(error) => write!(f, "could not read or decompress file: {error}"),
            Self::TooLarge { limit } => {
                write!(f, "file exceeds the decoded limit of {limit} bytes")
            }
            Self::InvalidText(error) => write!(f, "file is not UTF-8 text: {error}"),
            Self::Fasta { line, reason } => write!(f, "FASTA line {line}: {reason}"),
            Self::Smiles { line, reason } => write!(f, "SMILES line {line}: {reason}"),
            Self::Inchi { line, reason } => write!(f, "InChI line {line}: {reason}"),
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
/// decoded files, recognized format mismatches, and parser failures.
pub fn import_file(path: impl AsRef<Path>) -> Result<ImportResult, FileImportError> {
    import_file_cancellable(path, &|| false)
}

/// Opens a structure and checks for cancellation during decoding and between parser phases.
///
/// # Errors
/// Returns the same errors as [`import_file`], or [`FileImportError::Cancelled`].
pub fn import_file_cancellable(
    path: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<ImportResult, FileImportError> {
    check_cancelled(cancelled)?;
    let path = path.as_ref();
    let extension = inner_extension(path).map(str::to_ascii_lowercase);
    let ccd_directory = env::var_os("AXMOL_CCD_DIR").filter(|path| !path.is_empty());
    let ccd_directory = ccd_directory.as_deref().map(Path::new);
    if extension.as_deref() == Some("tpr") {
        return crate::gromacs::tpr::import(&read_structure_bytes(path, cancelled)?, cancelled);
    }
    if extension.as_deref() == Some("bcif") {
        let bytes = read_structure_bytes(path, cancelled)?;
        let result = binary::import_cancellable(&bytes, ccd_directory, cancelled);
        if matches!(result, Err(binary::BinaryCifImportError::Cancelled)) {
            return Err(FileImportError::Cancelled);
        }
        check_cancelled(cancelled)?;
        return result.map_err(|error| FileImportError::Parse(ImportError::BinaryCif(error)));
    }
    let format = match extension.as_deref() {
        Some("ent" | "pdb") => ImportFormat::Pdb,
        Some("pdbqt") => ImportFormat::Pdbqt,
        Some("pqr") => ImportFormat::Pqr,
        Some("cif" | "mmcif") => ImportFormat::Mmcif,
        Some("mol") => ImportFormat::Mol,
        Some("sdf") => ImportFormat::Sdf,
        Some("mol2") => ImportFormat::Mol2,
        Some("cml") => ImportFormat::Cml,
        Some("mae" | "maegz") => ImportFormat::Maestro,
        Some("gro") => ImportFormat::Gro,
        Some("prmtop" | "parm7" | "psf") => return Err(FileImportError::MdCoordinatesRequired),
        Some("top" | "itp") => return Err(FileImportError::GromacsCoordinatesRequired),
        Some("xyz") => ImportFormat::Xyz,
        _ => return Err(FileImportError::UnsupportedExtension),
    };
    let bytes = read_structure_bytes(path, cancelled)?;
    let text = std::str::from_utf8(&bytes).map_err(FileImportError::InvalidText)?;
    let text = text.trim_start_matches('\u{feff}');
    if let Some(detected) = detect_text_format(text)
        && detected != format
        && !matches!(
            (detected, format),
            (ImportFormat::Mol, ImportFormat::Sdf)
                | (ImportFormat::Pdb, ImportFormat::Pdbqt | ImportFormat::Pqr)
        )
    {
        return Err(FileImportError::FormatMismatch {
            expected: format,
            detected,
        });
    }
    check_cancelled(cancelled)?;
    let result = if format == ImportFormat::Mmcif {
        mmcif::import_mmcif_text_with_ccd(text, ccd_directory, cancelled).map_err(Into::into)
    } else {
        import_text_cancellable(format, text, cancelled)
    };
    check_cancelled(cancelled)?;
    result.map_err(|error| match error {
        ImportError::Cancelled => FileImportError::Cancelled,
        error => FileImportError::Parse(error),
    })
}

pub(crate) fn inner_extension(path: &Path) -> Option<&str> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("gz") {
        Path::new(path.file_stem()?).extension()?.to_str()
    } else {
        Some(extension)
    }
}

pub(crate) fn check_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), FileImportError> {
    if cancelled() {
        Err(FileImportError::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn read_structure_bytes(
    path: &Path,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<u8>, FileImportError> {
    read_structure_bytes_bounded(path, TEXT_BYTE_LIMIT, cancelled)
}

pub(crate) fn read_structure_bytes_bounded(
    path: &Path,
    limit: usize,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<u8>, FileImportError> {
    check_cancelled(cancelled)?;
    let gzip = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gz") || ext.eq_ignore_ascii_case("maegz"));
    let mut reader = BufReader::new(File::open(path).map_err(FileImportError::Read)?);
    let gzip_signature = reader
        .fill_buf()
        .map_err(FileImportError::Read)?
        .starts_with(&[0x1f, 0x8b]);
    if gzip_signature != gzip {
        return Err(FileImportError::CompressionMismatch);
    }
    if gzip {
        read_bounded(MultiGzDecoder::new(reader), limit, cancelled)
    } else {
        read_bounded(reader, limit, cancelled)
    }
}

pub(crate) fn read_bounded(
    reader: impl Read,
    limit: usize,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<u8>, FileImportError> {
    let mut reader = reader.take(limit as u64 + 1);
    let mut decoded = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        check_cancelled(cancelled)?;
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => decoded.extend_from_slice(&buffer[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FileImportError::Read(error)),
        }
    }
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
    if crate::ligand::maestro::has_signature(text) {
        return Some(ImportFormat::Maestro);
    }
    if crate::ligand::cml::has_signature(text) {
        return Some(ImportFormat::Cml);
    }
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
    if first
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data_"))
    {
        return Some(ImportFormat::Mmcif);
    }
    if first.starts_with("@<TRIPOS>") {
        return Some(ImportFormat::Mol2);
    }
    if let Some(atom) = text
        .lines()
        .take(128)
        .find(|line| crate::pdb::variants::is_atom_line(line))
        && let Some(format) = crate::pdb::variants::detect(atom)
    {
        return Some(format);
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
    fn bounds_reader_text_before_utf8_decoding() {
        assert_eq!(read_text("é".as_bytes(), 2).unwrap(), "é");
        let error = read_text(&b"12\xc3\xa9"[..], 2).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "structure input exceeds 2 bytes");
        assert_eq!(
            read_text(&b"\xff"[..], 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn bounds_decoded_payload() {
        assert_eq!(read_bounded(&b"123"[..], 3, &|| false).unwrap(), b"123");
        assert!(matches!(
            read_bounded(&b"1234"[..], 3, &|| false),
            Err(FileImportError::TooLarge { limit: 3 })
        ));
    }

    #[test]
    fn cancellation_stops_a_bounded_read_between_chunks() {
        let reads = std::cell::Cell::new(0);
        let reader = io::repeat(b'A');
        let result = read_bounded(reader, 256 * 1024, &|| reads.replace(reads.get() + 1) == 1);
        assert!(matches!(result, Err(FileImportError::Cancelled)));
        assert_eq!(reads.get(), 2);
    }
}
