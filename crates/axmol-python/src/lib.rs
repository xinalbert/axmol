//! Python bindings for `AXMol`'s synchronous, windowless application commands.

mod commands;
mod error;
mod reports;
mod session;

use std::{ffi::OsString, io};

use pyo3::prelude::*;

use commands::Commands;
use error::{
    AXMolError, ColorError, ExportError, FrameError, LoadError, MeasurementError, SelectionError,
    SessionClosedError, ViewError,
};
use reports::{ImportDiagnostic, LoadReport, PngReport};
use session::Session;

/// Run the `AXMol` command-line interface with the given argument list.
#[pyfunction]
fn _run_cli(py: Python<'_>, args: Vec<OsString>) -> u8 {
    py.detach(move || axmol_app::commands::run_cli(&args, io::stdout().lock(), io::stderr().lock()))
}

#[pymodule(gil_used = true)]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_function(wrap_pyfunction!(_run_cli, module)?)?;
    module.add_class::<Session>()?;
    module.add_class::<Commands>()?;
    module.add_class::<LoadReport>()?;
    module.add_class::<PngReport>()?;
    module.add_class::<ImportDiagnostic>()?;
    module.add("AXMolError", py.get_type::<AXMolError>())?;
    module.add("LoadError", py.get_type::<LoadError>())?;
    module.add("SelectionError", py.get_type::<SelectionError>())?;
    module.add("ColorError", py.get_type::<ColorError>())?;
    module.add("ViewError", py.get_type::<ViewError>())?;
    module.add("ExportError", py.get_type::<ExportError>())?;
    module.add("FrameError", py.get_type::<FrameError>())?;
    module.add("MeasurementError", py.get_type::<MeasurementError>())?;
    module.add("SessionClosedError", py.get_type::<SessionClosedError>())?;
    Ok(())
}
