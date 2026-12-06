//! Sequence-only FASTA input. Records retain their source order and letter case.

use std::path::Path;

use crate::{
    FileImportError, TEXT_BYTE_LIMIT,
    file::{check_cancelled, inner_extension, read_structure_bytes},
};

/// Maximum number of sequence records per FASTA input.
pub const FASTA_RECORD_LIMIT: usize = 100_000;

/// A FASTA definition line and its concatenated sequence.
#[derive(Debug, PartialEq, Eq)]
pub struct FastaRecord {
    header: String,
    sequence: String,
}

impl FastaRecord {
    /// Definition line without the marker or leading and trailing whitespace.
    pub fn header(&self) -> &str {
        &self.header
    }

    /// Sequence symbols in source case, with whitespace removed.
    pub fn sequence(&self) -> &str {
        &self.sequence
    }
}

/// Recognizes `.fasta` and `.fa`, including gzip-wrapped and mixed-case filenames.
pub fn is_fasta_path(path: &Path) -> bool {
    inner_extension(path)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("fasta") || ext.eq_ignore_ascii_case("fa"))
}

/// Loads FASTA records from a file, optionally wrapped in gzip.
///
/// # Errors
///
/// Returns an error for I/O, compression, size, encoding, or FASTA syntax failures.
pub fn import_fasta_file(path: impl AsRef<Path>) -> Result<Vec<FastaRecord>, FileImportError> {
    import_fasta_file_cancellable(path, &|| false)
}

/// Loads FASTA records with cancellation checks during decoding and parsing.
///
/// # Errors
///
/// Returns the same errors as [`import_fasta_file`] or a cancellation error.
pub fn import_fasta_file_cancellable(
    path: impl AsRef<Path>,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<FastaRecord>, FileImportError> {
    let bytes = read_structure_bytes(path.as_ref(), cancelled)?;
    let text = std::str::from_utf8(&bytes).map_err(FileImportError::InvalidText)?;
    parse(text, cancelled)
}

/// Reads FASTA from UTF-8 text. Accepts ASCII letters, gaps (`-`) and stop
/// symbols (`*`) without inferring a protein or nucleotide alphabet.
///
/// # Errors
///
/// Returns an error for oversized input, missing definitions, empty records
/// or invalid symbols.
pub fn import_fasta_text(text: &str) -> Result<Vec<FastaRecord>, FileImportError> {
    if text.len() > TEXT_BYTE_LIMIT {
        return Err(FileImportError::TooLarge {
            limit: TEXT_BYTE_LIMIT,
        });
    }
    parse(text, &|| false)
}

fn parse(text: &str, cancelled: &impl Fn() -> bool) -> Result<Vec<FastaRecord>, FileImportError> {
    let mut records: Vec<FastaRecord> = Vec::new();
    let mut definition_line = 1;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.lines().enumerate() {
        check_cancelled(cancelled)?;
        let line_number = index + 1;
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('>') {
            check_record(&records, definition_line)?;
            if records.len() == FASTA_RECORD_LIMIT {
                return Err(invalid(line_number, "sequence record limit exceeded"));
            }
            let header = header.trim();
            if header.is_empty() || header.chars().any(|ch| ch.is_control() && ch != '\t') {
                return Err(invalid(line_number, "empty or invalid definition"));
            }
            records.push(FastaRecord {
                header: header.into(),
                sequence: String::new(),
            });
            definition_line = line_number;
        } else {
            let record = records
                .last_mut()
                .ok_or_else(|| invalid(line_number, "expected a definition beginning with >"))?;
            for chunk in line.as_bytes().chunks(64 * 1024) {
                check_cancelled(cancelled)?;
                for &byte in chunk {
                    if byte.is_ascii_alphabetic() || matches!(byte, b'-' | b'*') {
                        record.sequence.push(char::from(byte));
                    } else if !byte.is_ascii_whitespace() {
                        return Err(invalid(line_number, "invalid sequence symbol"));
                    }
                }
            }
        }
    }
    check_cancelled(cancelled)?;
    if records.is_empty() {
        return Err(invalid(1, "no sequence records"));
    }
    check_record(&records, definition_line)?;
    Ok(records)
}

fn check_record(records: &[FastaRecord], line: usize) -> Result<(), FileImportError> {
    if records
        .last()
        .is_some_and(|record| record.sequence.is_empty())
    {
        return Err(invalid(line, "record has no sequence"));
    }
    Ok(())
}

fn invalid(line: usize, reason: &'static str) -> FileImportError {
    FileImportError::Fasta { line, reason }
}
