use pyo3::prelude::*;

use crate::commands::Commands;

/// An independent, windowless molecular session.
///
/// Use `with Session() as scene` to release the structures when the block
/// exits. Use `scene.cmd` to load structures, select atoms and measure them.
#[pyclass(frozen, module = "axmol")]
pub(super) struct Session {
    cmd: Py<Commands>,
}

#[pymethods]
impl Session {
    #[new]
    fn new(py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            cmd: Py::new(py, Commands::new())?,
        })
    }

    /// Return the bound commands for this session.
    #[getter]
    fn cmd(&self, py: Python<'_>) -> Py<Commands> {
        self.cmd.clone_ref(py)
    }

    /// Release the structures and invalidate all bound commands.
    ///
    /// Repeated calls are safe. Commands raise `SessionClosedError` after close.
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        self.cmd.get().close(py)
    }

    fn __enter__(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<Self>> {
        slf.get().cmd.get().run(py, |_| Ok(()))?;
        Ok(slf)
    }

    fn __exit__(
        &self,
        py: Python<'_>,
        _exc_type: &Bound<'_, PyAny>,
        _exc_value: &Bound<'_, PyAny>,
        _traceback: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        self.close(py)
    }
}
