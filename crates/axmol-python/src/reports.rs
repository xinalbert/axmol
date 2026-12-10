use std::path::PathBuf;

use pyo3::prelude::*;

/// A recoverable input issue with a one-based line number and a message.
#[pyclass(frozen, get_all, module = "axmol")]
#[derive(Clone)]
pub(super) struct ImportDiagnostic {
    line: usize,
    message: String,
}

/// Structure counts and diagnostics from a successful load.
///
/// The record field is the one-based source record number.
#[pyclass(frozen, get_all, module = "axmol")]
pub(super) struct LoadReport {
    name: String,
    atoms: usize,
    bonds: usize,
    frames: usize,
    record: usize,
    record_count: usize,
    diagnostics: Vec<ImportDiagnostic>,
}

impl From<axmol_app::commands::LoadReport> for LoadReport {
    fn from(report: axmol_app::commands::LoadReport) -> Self {
        Self {
            name: report.name,
            atoms: report.atoms,
            bonds: report.bonds,
            frames: report.frames,
            record: report.record,
            record_count: report.record_count,
            diagnostics: report
                .diagnostics
                .into_iter()
                .map(|diagnostic| ImportDiagnostic {
                    line: diagnostic.location().line(),
                    message: diagnostic.message().to_owned(),
                })
                .collect(),
        }
    }
}

/// Destination, pixel dimensions and wgpu backend of a completed PNG export.
#[pyclass(frozen, get_all, module = "axmol")]
pub(super) struct PngReport {
    path: PathBuf,
    width: u32,
    height: u32,
    backend: &'static str,
}

impl From<axmol_app::commands::PngReport> for PngReport {
    fn from(report: axmol_app::commands::PngReport) -> Self {
        Self {
            path: report.path,
            width: report.width,
            height: report.height,
            backend: report.backend,
        }
    }
}
