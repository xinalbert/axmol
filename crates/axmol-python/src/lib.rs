//! Python bindings for `AXMol`'s synchronous, windowless application commands.

use std::{ffi::OsString, io, path::PathBuf, sync::Mutex};

use axmol_app::commands::{
    self, AtomInput, BondEdit, Color, Command, CommandError, Outcome, ProjectionMode,
    ScriptRepresentation, Session as RustSession, StructureEdit,
};
use pyo3::{create_exception, exceptions::PyException, prelude::*};

create_exception!(axmol, AXMolError, PyException, "An AXMol command failed.");
create_exception!(
    axmol,
    LoadError,
    AXMolError,
    "A structure could not be loaded."
);
create_exception!(
    axmol,
    SelectionError,
    AXMolError,
    "A selection could not be resolved."
);
create_exception!(
    axmol,
    ColorError,
    AXMolError,
    "The requested color is invalid."
);
create_exception!(
    axmol,
    FrameError,
    AXMolError,
    "An object's frame could not be set."
);
create_exception!(
    axmol,
    MeasurementError,
    AXMolError,
    "A distance could not be measured."
);
create_exception!(
    axmol,
    SessionClosedError,
    AXMolError,
    "The session has been closed."
);

create_exception!(axmol, ViewError, AXMolError, "A camera operation failed.");
create_exception!(
    axmol,
    ExportError,
    AXMolError,
    "A PNG could not be exported."
);

/// An independent, windowless molecular session.
///
/// Use `with Session() as scene` to release the structures when the block
/// exits. Use `scene.cmd` to load structures, select atoms and measure them.
#[pyclass(frozen, module = "axmol")]
struct Session {
    cmd: Py<Commands>,
}

#[pymethods]
impl Session {
    #[new]
    fn new(py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            cmd: Py::new(
                py,
                Commands {
                    state: Mutex::new(Some(RustSession::new())),
                },
            )?,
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
        let commands = self.cmd.get();
        py.detach(|| {
            let state = commands
                .state
                .lock()
                .map_err(|_| SessionError::Poisoned)?
                .take();
            drop(state);
            Ok(())
        })
        .map_err(SessionError::into_python)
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

/// Load, select, count, show, hide, color, switch frames and measure distances.
///
/// Obtain this object from `Session().cmd`. Calls on one session are
/// serialized and use the active frame of each object.
#[pyclass(frozen, module = "axmol")]
struct Commands {
    state: Mutex<Option<RustSession>>,
}

impl Commands {
    fn execute(&self, py: Python<'_>, command: Command<'_>) -> PyResult<Outcome> {
        self.run(py, |session| {
            session
                .execute(command)
                .map_err(|error| SessionError::Command(Box::new((command, error))))
        })
    }

    fn display(
        &self,
        py: Python<'_>,
        rep: &str,
        selection: Option<&str>,
        show: bool,
    ) -> PyResult<usize> {
        let representation = ScriptRepresentation::parse(rep).ok_or_else(|| {
            AXMolError::new_err(format!(
                "unknown representation {rep:?}; expected sticks, spheres or cartoon"
            ))
        })?;
        match self.execute(
            py,
            Command::Display {
                representation,
                selection,
                show,
            },
        )? {
            Outcome::Displayed { atoms, .. } => Ok(atoms),
            _ => Err(unexpected_outcome()),
        }
    }

    fn edit(
        &self,
        py: Python<'_>,
        object_name: &str,
        edit: StructureEdit<'_>,
    ) -> PyResult<(usize, usize)> {
        match self.execute(py, Command::Edit { object_name, edit })? {
            Outcome::Edited { atoms, residues } => Ok((atoms, residues)),
            _ => Err(unexpected_outcome()),
        }
    }

    fn run<'input, T: Send>(
        &self,
        py: Python<'_>,
        operation: impl FnOnce(&mut RustSession) -> Result<T, SessionError<'input>> + Send,
    ) -> PyResult<T> {
        py.detach(|| {
            let mut state = self.state.lock().map_err(|_| SessionError::Poisoned)?;
            let session = state.as_mut().ok_or(SessionError::Closed)?;
            operation(session)
        })
        .map_err(SessionError::into_python)
    }
}

#[pymethods]
impl Commands {
    /// Delete exactly one named object.
    fn delete_object(&self, py: Python<'_>, object_name: &str) -> PyResult<()> {
        match self.execute(py, Command::DeleteObject { object_name })? {
            Outcome::DeletedObject(_) => Ok(()),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Add an atom to one selected residue. Return (atom count, residue count).
    #[pyo3(signature = (object_name, *, selection, name, element, position))]
    fn add_atom(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
        name: &str,
        element: &str,
        position: [f64; 3],
    ) -> PyResult<(usize, usize)> {
        self.edit(
            py,
            object_name,
            StructureEdit::AddAtom {
                selection,
                atom: AtomInput {
                    name,
                    element,
                    position,
                },
            },
        )
    }

    /// Change one selected atom. Coordinates in Å apply to the current frame.
    #[pyo3(signature = (object_name, *, selection, name=None, element=None, position=None))]
    fn set_atom(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
        name: Option<&str>,
        element: Option<&str>,
        position: Option<[f64; 3]>,
    ) -> PyResult<(usize, usize)> {
        self.edit(
            py,
            object_name,
            StructureEdit::ChangeAtom {
                selection,
                name,
                element,
                position,
            },
        )
    }

    /// Delete selected atoms and their incident bonds.
    #[pyo3(signature = (object_name, *, selection))]
    fn delete_atoms(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
    ) -> PyResult<(usize, usize)> {
        self.edit(py, object_name, StructureEdit::DeleteAtoms { selection })
    }

    /// Add a covalent bond between two selected atoms. Return (atom count, residue count).
    #[pyo3(signature = (object_name, *, selection, order))]
    fn add_bond(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
        order: &str,
    ) -> PyResult<(usize, usize)> {
        let order = commands::parse_bond_order(order)
            .map_err(|error| AXMolError::new_err(error.to_string()))?;
        self.edit(
            py,
            object_name,
            StructureEdit::Bond {
                selection,
                action: BondEdit::Add(order),
            },
        )
    }

    /// Set the order of an existing covalent bond between two selected atoms.
    #[pyo3(signature = (object_name, *, selection, order))]
    fn set_bond(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
        order: &str,
    ) -> PyResult<(usize, usize)> {
        let order = commands::parse_bond_order(order)
            .map_err(|error| AXMolError::new_err(error.to_string()))?;
        self.edit(
            py,
            object_name,
            StructureEdit::Bond {
                selection,
                action: BondEdit::SetOrder(order),
            },
        )
    }

    /// Delete the bond between two selected atoms, keeping both atoms.
    #[pyo3(signature = (object_name, *, selection))]
    fn delete_bond(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
    ) -> PyResult<(usize, usize)> {
        self.edit(
            py,
            object_name,
            StructureEdit::Bond {
                selection,
                action: BondEdit::Delete,
            },
        )
    }

    /// Add a residue and its first atom, creating the chain if needed.
    #[pyo3(signature = (object_name, *, chain, number, name, atom_name, element, position, insertion=None))]
    #[allow(clippy::too_many_arguments, reason = "public Python keyword arguments")]
    fn add_residue(
        &self,
        py: Python<'_>,
        object_name: &str,
        chain: &str,
        number: i32,
        name: &str,
        atom_name: &str,
        element: &str,
        position: [f64; 3],
        insertion: Option<&str>,
    ) -> PyResult<(usize, usize)> {
        self.edit(
            py,
            object_name,
            StructureEdit::AddResidue {
                chain,
                number,
                insertion,
                name,
                atom: AtomInput {
                    name: atom_name,
                    element,
                    position,
                },
            },
        )
    }

    /// Rename exactly one residue touched by the selection.
    #[pyo3(signature = (object_name, *, selection, name))]
    fn rename_residue(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
        name: &str,
    ) -> PyResult<(usize, usize)> {
        self.edit(
            py,
            object_name,
            StructureEdit::RenameResidue { selection, name },
        )
    }

    /// Delete entire residues touched by the selection, with their incident bonds.
    #[pyo3(signature = (object_name, *, selection))]
    fn delete_residues(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
    ) -> PyResult<(usize, usize)> {
        self.edit(py, object_name, StructureEdit::DeleteResidues { selection })
    }

    /// Load the first coordinate-bearing structure in a local file.
    ///
    /// Supply a path string or os.PathLike. The object name defaults to
    /// the file stem. Set replace=True to replace an object with the same
    /// name. A load failure raises `LoadError` and preserves the scene.
    /// Returns a `LoadReport` with counts, record numbers and diagnostics.
    ///
    /// Example
    ///     scene.cmd.load("1crn.pdb", name="crambin")
    // PyO3 extracts an owned path from str or os.PathLike.
    #[allow(clippy::needless_pass_by_value)]
    #[pyo3(signature = (path, *, name=None, replace=false))]
    fn load(
        &self,
        py: Python<'_>,
        path: PathBuf,
        name: Option<&str>,
        replace: bool,
    ) -> PyResult<LoadReport> {
        let outcome = self.execute(
            py,
            Command::Load {
                path: &path,
                name,
                replace,
            },
        )?;
        match outcome {
            Outcome::Loaded(report) => Ok(report.into()),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Save matching atoms under a name and return their count.
    ///
    /// Members are retained across frame changes and new object loads.
    /// A second select with the same name replaces its membership.
    /// Invalid expressions or reserved names raise `SelectionError`.
    ///
    /// Example
    ///     scene.cmd.select("trace", expr="chain A and name CA")
    #[pyo3(signature = (name, *, expr))]
    fn select(&self, py: Python<'_>, name: &str, expr: &str) -> PyResult<usize> {
        match self.execute(
            py,
            Command::Select {
                name,
                expression: expr,
            },
        )? {
            Outcome::Selected(count) => Ok(count),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Count members of a named selection or an expression.
    ///
    /// The default is all atoms. The count includes members with missing
    /// coordinates. Invalid selections raise `SelectionError`.
    ///
    /// Example
    ///     scene.cmd.count(selection="trace")
    #[pyo3(signature = (*, selection=None))]
    fn count(&self, py: Python<'_>, selection: Option<&str>) -> PyResult<usize> {
        match self.execute(py, Command::Count { selection })? {
            Outcome::Count(count) => Ok(count),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Color matching atoms and return the number of members updated.
    ///
    /// Use a named color, element, chain, or an RGB tuple with components
    /// in 0–1. The default selection is all atoms. Invalid colors raise
    /// `ColorError` and invalid selections raise `SelectionError`.
    ///
    /// Example
    ///     scene.cmd.color("cyan", selection="trace")
    #[pyo3(signature = (color, *, selection=None))]
    fn color(&self, py: Python<'_>, color: ColorInput, selection: Option<&str>) -> PyResult<usize> {
        let color = match color {
            ColorInput::Name(name) => {
                Color::parse(&name).map_err(|error| ColorError::new_err(error.to_string()))?
            }
            ColorInput::Rgb((red, green, blue)) => Color::Solid([red, green, blue]),
        };
        match self.execute(py, Command::Color { color, selection })? {
            Outcome::Colored(count) => Ok(count),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Enable sticks, spheres or cartoon and return the affected atom count.
    ///
    /// The default selection is all atoms. Cartoon expands the selection to
    /// whole residues. Invalid names raise `AXMolError` and invalid selections
    /// raise `SelectionError`.
    ///
    /// Example
    ///     scene.cmd.show("sticks", selection="trace")
    #[pyo3(signature = (rep, *, selection=None))]
    fn show(&self, py: Python<'_>, rep: &str, selection: Option<&str>) -> PyResult<usize> {
        self.display(py, rep, selection, true)
    }

    /// Disable sticks, spheres or cartoon and return the affected atom count.
    ///
    /// The default selection is all atoms. Cartoon expands the selection to
    /// whole residues. Invalid names raise `AXMolError` and invalid selections
    /// raise `SelectionError`.
    ///
    /// Example
    ///     scene.cmd.hide("cartoon", selection="object crambin")
    #[pyo3(signature = (rep, *, selection=None))]
    fn hide(&self, py: Python<'_>, rep: &str, selection: Option<&str>) -> PyResult<usize> {
        self.display(py, rep, selection, false)
    }

    /// Set and return an object's one-based active frame number.
    ///
    /// An unknown object or invalid number raises `FrameError`.
    ///
    /// Example
    ///
    ///     scene.cmd.frame(2, object_name="ensemble")
    #[pyo3(signature = (number, *, object_name))]
    fn frame(&self, py: Python<'_>, number: i64, object_name: &str) -> PyResult<usize> {
        let number = usize::try_from(number)
            .map_err(|_| FrameError::new_err(format!("frame {number} must be positive")))?;
        match self.execute(
            py,
            Command::Frame {
                object_name,
                number,
            },
        )? {
            Outcome::Frame(number) => Ok(number),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Measure the Cartesian distance in Å between two scene atoms.
    ///
    /// Each endpoint expression must match exactly one atom with coordinates
    /// in its object's active frame. Invalid endpoint selections raise
    /// `SelectionError`. Ambiguous or missing coordinates raise `MeasurementError`.
    ///
    /// Example
    ///     scene.cmd.distance(start="resi 1 and name CA", end="resi 2 and name CA")
    #[pyo3(signature = (*, start, end))]
    fn distance(&self, py: Python<'_>, start: &str, end: &str) -> PyResult<f64> {
        match self.execute(py, Command::Distance { start, end })? {
            Outcome::Distance(distance) => Ok(distance),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Frame the active coordinates of a selection and return their atom count.
    ///
    /// Defaults to all objects. The fitted coordinates are captured when this
    /// method runs. Call it again after changing frames to use the new positions.
    /// The PNG dimensions determine the framing aspect ratio.
    ///
    /// Example
    ///     scene.cmd.fit(selection="chain A and ca")
    #[pyo3(signature = (*, selection=None))]
    fn fit(&self, py: Python<'_>, selection: Option<&str>) -> PyResult<usize> {
        match self.execute(py, Command::Fit { selection })? {
            Outcome::Fitted(count) => Ok(count),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Set and return the active camera projection.
    ///
    /// Accepted modes are `perspective` (the default) and `orthographic`.
    ///
    /// Example
    ///     scene.cmd.projection("orthographic")
    fn projection(&self, py: Python<'_>, mode: &str) -> PyResult<&'static str> {
        let mode = ProjectionMode::parse(mode).ok_or_else(|| {
            ViewError::new_err(format!(
                "unknown projection {mode:?}, expected perspective or orthographic"
            ))
        })?;
        match self.execute(py, Command::Projection { mode })? {
            Outcome::Projection(mode) => Ok(mode.name()),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Export the current scene to a PNG with wgpu and return its file and backend.
    ///
    /// Width and height are required positive pixel counts. Without a prior
    /// fit, the camera frames the active coordinates of all objects.
    /// A missing GPU, invalid dimensions or write failure raises `ExportError`.
    ///
    /// Example
    ///     scene.cmd.png("crambin.png", width=641, height=480)
    // PyO3 extracts an owned path from str or os.PathLike.
    #[allow(clippy::needless_pass_by_value)]
    #[pyo3(signature = (path, *, width, height))]
    fn png(&self, py: Python<'_>, path: PathBuf, width: i64, height: i64) -> PyResult<PngReport> {
        let dimension = |name, pixels| {
            u32::try_from(pixels)
                .ok()
                .filter(|&count| count > 0)
                .ok_or_else(|| {
                    ExportError::new_err(format!("{name} must be a positive pixel count"))
                })
        };
        let width = dimension("width", width)?;
        let height = dimension("height", height)?;
        match self.execute(
            py,
            Command::ExportPng {
                path: &path,
                width,
                height,
            },
        )? {
            Outcome::Png(report) => Ok(PngReport {
                path: report.path,
                width: report.width,
                height: report.height,
                backend: report.backend,
            }),
            _ => Err(unexpected_outcome()),
        }
    }
}

#[derive(FromPyObject)]
enum ColorInput {
    Name(String),
    Rgb((f32, f32, f32)),
}

/// A recoverable input issue with a one-based line number and a message.
#[pyclass(frozen, get_all, module = "axmol")]
#[derive(Clone)]
struct ImportDiagnostic {
    line: usize,
    message: String,
}

/// Structure counts and diagnostics from a successful load.
///
/// The record field is the one-based source record number.
#[pyclass(frozen, get_all, module = "axmol")]
struct LoadReport {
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
struct PngReport {
    path: PathBuf,
    width: u32,
    height: u32,
    backend: &'static str,
}

enum SessionError<'input> {
    Closed,
    Poisoned,
    Command(Box<(Command<'input>, CommandError)>),
}

impl SessionError<'_> {
    fn into_python(self) -> PyErr {
        match self {
            Self::Closed => SessionClosedError::new_err("session has been closed"),
            Self::Poisoned => AXMolError::new_err("session state is unavailable"),
            Self::Command(failure) => {
                let (command, error) = *failure;
                let message = error.to_string();
                if matches!(
                    error,
                    CommandError::SelectionSyntax { .. }
                        | CommandError::SelectionEvaluation { .. }
                        | CommandError::InvalidSelectionName { .. }
                ) {
                    return SelectionError::new_err(message);
                }
                match command {
                    Command::Load { .. } => LoadError::new_err(message),
                    Command::Select { .. } | Command::Count { .. } => {
                        SelectionError::new_err(message)
                    }
                    Command::Display { .. }
                    | Command::Edit { .. }
                    | Command::DeleteObject { .. } => AXMolError::new_err(message),
                    Command::Color { .. } => ColorError::new_err(message),
                    Command::Frame { .. } => FrameError::new_err(message),
                    Command::Distance { .. } => MeasurementError::new_err(message),
                    Command::Fit { .. } | Command::Projection { .. } => ViewError::new_err(message),
                    Command::ExportPng { .. } => ExportError::new_err(message),
                }
            }
        }
    }
}

fn unexpected_outcome() -> PyErr {
    AXMolError::new_err("unexpected result from the Rust command")
}

/// Run the `AXMol` command-line interface with the given argument list.
#[pyfunction]
fn _run_cli(py: Python<'_>, args: Vec<OsString>) -> u8 {
    py.detach(move || commands::run_cli(&args, io::stdout().lock(), io::stderr().lock()))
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
