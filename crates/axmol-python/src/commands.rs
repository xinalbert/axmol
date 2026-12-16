use std::{path::PathBuf, sync::Mutex};

use axmol_app::commands::{
    AtomInput, BondEdit, Color, Command, Outcome, ProjectionMode, ScriptRepresentation,
    Session as RustSession, StructureEdit, parse_bond_order,
};
use pyo3::prelude::*;

use crate::{
    error::{
        AXMolError, ColorError, ExportError, FrameError, SessionError, ViewError,
        unexpected_outcome,
    },
    reports::{LoadReport, PngReport},
};

/// Load, select, count, show, hide, color, switch frames and measure distances.
///
/// Obtain this object from `Session().cmd`. Calls on one session are
/// serialized and use the active frame of each object.
#[pyclass(frozen, module = "axmol")]
pub(super) struct Commands {
    state: Mutex<Option<RustSession>>,
}

impl Commands {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(Some(RustSession::new())),
        }
    }

    pub(super) fn close(&self, py: Python<'_>) -> PyResult<()> {
        py.detach(|| {
            let state = self
                .state
                .lock()
                .map_err(|_| SessionError::Poisoned)?
                .take();
            drop(state);
            Ok(())
        })
        .map_err(SessionError::into_python)
    }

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

    pub(super) fn run<'input, T: Send>(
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

    /// Add missing standard protein hydrogens. Return (atom count, residue count).
    #[pyo3(signature = (object_name, *, selection="all"))]
    fn h_add(
        &self,
        py: Python<'_>,
        object_name: &str,
        selection: &str,
    ) -> PyResult<(usize, usize)> {
        self.edit(py, object_name, StructureEdit::AddHydrogens { selection })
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
        let order =
            parse_bond_order(order).map_err(|error| AXMolError::new_err(error.to_string()))?;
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
        let order =
            parse_bond_order(order).map_err(|error| AXMolError::new_err(error.to_string()))?;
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

    /// Reset defaults. Without arguments this clears the entire session.
    #[pyo3(signature = (scope="everything", target=None))]
    fn reinitialize(&self, py: Python<'_>, scope: &str, target: Option<&str>) -> PyResult<()> {
        let scope = axmol_app::commands::ResetScope::parse(scope, target)
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        self.execute(py, Command::Reinitialize { scope, target })?;
        Ok(())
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
    #[pyo3(signature = (path, *, width, height, aa=1, ao=false))]
    fn png(
        &self,
        py: Python<'_>,
        path: PathBuf,
        width: i64,
        height: i64,
        aa: u32,
        ao: bool,
    ) -> PyResult<PngReport> {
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
                quality: axmol_app::commands::PngQuality::new(aa, ao)
                    .map_err(ExportError::new_err)?,
                path: &path,
                width,
                height,
            },
        )? {
            Outcome::Png(report) => Ok(report.into()),
            _ => Err(unexpected_outcome()),
        }
    }

    /// Export PNG, JPEG, TIFF, SVG or PDF according to the path extension.
    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    #[pyo3(signature=(path, *, width=None, height=None, width_mm=None, height_mm=None, dpi=300, bg=None, quality=None, aa=1, ao=false, shadows=false))]
    fn image(
        &self,
        py: Python<'_>,
        path: PathBuf,
        width: Option<u32>,
        height: Option<u32>,
        width_mm: Option<f64>,
        height_mm: Option<f64>,
        dpi: u16,
        bg: Option<&str>,
        quality: Option<u8>,
        aa: u32,
        ao: bool,
        shadows: bool,
    ) -> PyResult<PngReport> {
        use axmol_app::commands::{Figure, PngQuality};
        let size = match (width, height, width_mm, height_mm) {
            (None, None, None, None) => [2400, 1600],
            (Some(w), Some(h), None, None) => [w, h],
            (None, None, Some(w), Some(h)) => [
                Figure::pixels(w, dpi).map_err(ExportError::new_err)?,
                Figure::pixels(h, dpi).map_err(ExportError::new_err)?,
            ],
            _ => {
                return Err(ExportError::new_err(
                    "provide either width and height or width_mm and height_mm",
                ));
            }
        };
        let mut sampling = PngQuality::new(aa, ao).map_err(ExportError::new_err)?;
        sampling.shadows = shadows;
        let figure =
            Figure::new(&path, size, sampling, dpi, bg, quality).map_err(ExportError::new_err)?;
        match self.execute(
            py,
            Command::ExportImage {
                path: &path,
                figure,
            },
        )? {
            Outcome::Png(report) => Ok(report.into()),
            _ => Err(unexpected_outcome()),
        }
    }
}

#[derive(FromPyObject)]
enum ColorInput {
    Name(String),
    Rgb((f32, f32, f32)),
}
