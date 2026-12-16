/// Severity assigned to a non-fatal import diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportDiagnosticSeverity {
    /// Import continued after preserving or explicitly omitting a source detail.
    Warning,
}

/// Stable category for a non-fatal import diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportDiagnosticCode {
    /// A required source identifier was absent but import can continue.
    MissingSourceIdentifier,
    /// An optional source value could not be parsed and was omitted.
    InvalidOptionalField,
    /// An atom lacks an explicit source element field.
    MissingElement,
    /// An explicit source element field is not recognized by the normalized model.
    UnknownElement,
    /// A source model identifier did not contain a valid numeric value.
    InvalidModelNumber,
    /// A source model contained no atom records.
    EmptyModel,
    /// A valid source unit cell was already retained; a later one was ignored.
    DuplicateUnitCell,
    /// Source unit-cell fields could not produce a physically valid unit cell.
    InvalidUnitCell,
    /// An explicit source connection could not identify all of its endpoints.
    UnresolvedConnection,
    /// A helix or strand range could not be mapped to one chain.
    UnresolvedSecondaryStructure,
    /// A repeated explicit source connection did not add a second topology bond.
    DuplicateConnection,
    /// A source atom identifier is ambiguous for connection resolution.
    DuplicateSourceSerial,
    /// Repeated PDB atom labels were distinguished by serial or source line.
    RepeatedAtomLabel,
    /// A model has a different atom-identity set and became a separate structure.
    ModelTopologySplit,
    /// A source feature has no current `AXMol` interpretation.
    UnsupportedFeature,
}

/// Source location associated with an import diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportLocation {
    line: usize,
}

impl ImportLocation {
    pub(crate) const fn new(line: usize) -> Self {
        Self { line }
    }

    /// Returns the one-based input line number.
    #[must_use]
    pub const fn line(&self) -> usize {
        self.line
    }
}

/// A recoverable issue encountered while normalizing an input structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportDiagnostic {
    severity: ImportDiagnosticSeverity,
    code: ImportDiagnosticCode,
    location: ImportLocation,
    message: String,
}

impl ImportDiagnostic {
    pub(crate) fn warning(
        code: ImportDiagnosticCode,
        line: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: ImportDiagnosticSeverity::Warning,
            code,
            location: ImportLocation::new(line),
            message: message.into(),
        }
    }

    /// Returns the diagnostic severity.
    #[must_use]
    pub const fn severity(&self) -> ImportDiagnosticSeverity {
        self.severity
    }

    /// Returns the stable diagnostic category.
    #[must_use]
    pub const fn code(&self) -> ImportDiagnosticCode {
        self.code
    }

    /// Returns the source location.
    #[must_use]
    pub const fn location(&self) -> ImportLocation {
        self.location
    }

    /// Returns a human-readable explanation of the normalization decision.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}
