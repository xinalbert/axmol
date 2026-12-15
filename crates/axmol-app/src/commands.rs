//! Synchronous structure, selection and color commands for an independent session.

mod color;
mod edit;
mod figure;
pub use figure::{Figure, Format};
mod representation;
mod script;
mod view;

use std::{
    collections::HashMap,
    error::Error,
    fmt, io,
    path::{Path, PathBuf},
};

use axmol_core::PositionAngstrom;
use axmol_io::{FileImportError, ImportDiagnostic, ImportResult, ImportedStructure};

use crate::{
    DistanceMode, Document, DocumentError, ObjectKey, SceneAtomRef, SceneAtomSet,
    cartesian_distance,
    scene::{Camera, FitPoint},
    select::{SelectionExpr, SelectionParseError, parse_selection},
};

pub use color::{Color, ColorError, named_color};
pub use edit::{AtomInput, BondEdit, StructureEdit, edit_object, parse_bond_order, prepare_edit};
pub use representation::{
    ScriptRepresentation, default_representation_masks, representation_slots, selection_slots,
};
pub use script::{Invocation, ScriptError, help, parse_line, reference, run_cli, run_script};

pub use crate::scene::ProjectionMode;
pub use view::{PngReport, selection_fit_points};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PngQuality {
    scale_log2: u32,
    pub ao: bool,
    pub shadows: bool,
}

impl PngQuality {
    /// # Errors
    /// Returns an error for sample counts other than 1, 4 or 16.
    pub fn new(samples: u32, ao: bool) -> Result<Self, String> {
        let scale_log2 = match samples {
            1 => 0,
            4 => 1,
            16 => 2,
            _ => return Err("--aa expects 1, 4 or 16 samples per pixel".into()),
        };
        Ok(Self {
            scale_log2,
            ao,
            shadows: false,
        })
    }

    #[must_use]
    pub fn scale(self) -> u32 {
        1 << self.scale_log2
    }
}

/// Library command with borrowed parameters. Each command validates before updating the session.
#[derive(Debug, Clone, Copy)]
pub enum Command<'a> {
    Reinitialize {
        scope: ResetScope,
        target: Option<&'a str>,
    },
    /// Loads the first coordinate-bearing structure in a local file.
    Load {
        path: &'a Path,
        name: Option<&'a str>,
        replace: bool,
    },
    /// Deletes a named object from the session.
    DeleteObject {
        object_name: &'a str,
    },
    /// Edits a named object's structure using its active frame.
    Edit {
        object_name: &'a str,
        edit: StructureEdit<'a>,
    },
    /// Saves the current matching members under a name.
    Select {
        name: &'a str,
        expression: &'a str,
    },
    /// Counts members, including those without coordinates. The default selection is `all`.
    Count {
        selection: Option<&'a str>,
    },
    /// Colors matching atoms. The default selection is `all`.
    Color {
        color: Color,
        selection: Option<&'a str>,
    },
    /// Updates one representation for the selected members.
    Display {
        representation: ScriptRepresentation,
        selection: Option<&'a str>,
        show: bool,
    },
    /// Sets the active frame of an object. Frame numbers start at one.
    Frame {
        object_name: &'a str,
        number: usize,
    },
    /// Frames the active coordinates of a selection. The default selection is `all`.
    Fit {
        selection: Option<&'a str>,
    },
    /// Chooses perspective or orthographic projection.
    Projection {
        mode: ProjectionMode,
    },
    /// Renders the scene to a PNG at the requested pixel size.
    ExportPng {
        path: &'a Path,
        width: u32,
        height: u32,
        quality: PngQuality,
    },
    ExportImage {
        path: &'a Path,
        figure: Figure,
    },
    /// Measures the Cartesian distance between two uniquely selected atoms in Å.
    Distance {
        start: &'a str,
        end: &'a str,
    },
}

/// Result of successfully executing a command.
#[derive(Debug)]
pub enum Outcome {
    Reinitialized(ResetScope),
    Loaded(LoadReport),
    DeletedObject(String),
    Edited {
        atoms: usize,
        residues: usize,
    },
    Selected(usize),
    Count(usize),
    Colored(usize),
    Displayed {
        representation: ScriptRepresentation,
        show: bool,
        atoms: usize,
    },
    Frame(usize),
    Distance(f64),
    Fitted(usize),
    Projection(ProjectionMode),
    Png(PngReport),
}

/// Properties of the newly loaded object and diagnostics from its source file.
#[derive(Debug)]
pub struct LoadReport {
    pub object: ObjectKey,
    pub name: String,
    pub atoms: usize,
    pub bonds: usize,
    pub frames: usize,
    /// One-based source record used by this object.
    pub record: usize,
    pub record_count: usize,
    pub diagnostics: Vec<ImportDiagnostic>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResetScope {
    Everything,
    Settings,
    Style,
    Lighting,
    Camera,
    Colors,
    Representations,
    Selections,
    Measurements,
    Labels,
    Animation,
    Ui,
}

impl ResetScope {
    pub const ALL: [(Self, &'static str); 12] = [
        (Self::Everything, "everything"),
        (Self::Settings, "settings"),
        (Self::Style, "style"),
        (Self::Lighting, "lighting"),
        (Self::Camera, "camera"),
        (Self::Colors, "colors"),
        (Self::Representations, "representations"),
        (Self::Selections, "selections"),
        (Self::Measurements, "measurements"),
        (Self::Labels, "labels"),
        (Self::Animation, "animation"),
        (Self::Ui, "ui"),
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    /// # Errors
    /// Reject unknown scopes and targets that would otherwise be silently ignored.
    pub fn parse(name: &str, target: Option<&str>) -> Result<Self, String> {
        let scope = Self::ALL
            .into_iter()
            .find(|(_, key)| key.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| format!("unknown reinitialize scope '{name}'"))?
            .0;
        if let Some(target) = target
            && (target.trim().is_empty()
                || !matches!(scope, Self::Style | Self::Colors | Self::Representations))
        {
            return Err("only style, colors and representations accept a nonempty target".into());
        }
        Ok(scope)
    }
}

/// An independent application session with a lazy windowless renderer.
#[derive(Debug, Default)]
pub struct Session {
    document: Document,
    sources: HashMap<ObjectKey, LoadedObject>,
    camera: Camera,
    fit: Option<Vec<FitPoint>>,
    #[cfg(feature = "offscreen")]
    offscreen: Option<crate::gpu::offscreen::Offscreen>,
}

#[derive(Debug)]
struct LoadedObject {
    structure: ImportedStructure,
    colors: Vec<[f32; 3]>,
    explicit_colors: Vec<bool>,
    frame_index: usize,
    representations: [Vec<bool>; ScriptRepresentation::ALL.len()],
}

impl Session {
    /// Creates an empty session.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current scene for read-only queries.
    #[must_use]
    pub const fn document(&self) -> &Document {
        &self.document
    }

    /// Returns the displayed RGB value for a current atom reference.
    #[must_use]
    pub fn atom_color(&self, atom: SceneAtomRef) -> Option<[f32; 3]> {
        if self.document.scene_atom(atom.instance(), atom.atom()) != Some(atom) {
            return None;
        }
        let object = self.document.object(atom.object()).ok()?;
        let slot = object.topology().atom_index(atom.atom())?.get();
        self.sources.get(&atom.object())?.colors.get(slot).copied()
    }

    /// Runs one application command.
    ///
    /// # Errors
    ///
    /// Returns a diagnostic for invalid input, unavailable data, or invalid scene state.
    pub fn execute(&mut self, command: Command<'_>) -> Result<Outcome, CommandError> {
        if let Some(outcome) = execute_document(&mut self.document, command)? {
            return Ok(outcome);
        }
        match command {
            Command::Load {
                path,
                name,
                replace,
            } => self.load(path, name, replace).map(Outcome::Loaded),
            Command::DeleteObject { object_name } => {
                let object = edit_object(&self.document, object_name)?;
                self.document.remove_object(object)?;
                self.sources.remove(&object);
                self.fit = None;
                Ok(Outcome::DeletedObject(object_name.to_owned()))
            }
            Command::Edit { object_name, edit } => self.edit_structure(object_name, edit),
            Command::Color { color, selection } => self
                .color(color, selection.unwrap_or("all"))
                .map(Outcome::Colored),
            Command::Display {
                representation,
                selection,
                show,
            } => {
                let scopes = representation_slots(&self.document, representation, selection)?;
                let atoms = scopes.values().map(Vec::len).sum();
                for (object, slots) in scopes {
                    let source = self
                        .sources
                        .get_mut(&object)
                        .ok_or(DocumentError::UnknownObject { object })?;
                    for slot in slots {
                        source.representations[representation as usize][slot] = show;
                    }
                }
                Ok(Outcome::Displayed {
                    representation,
                    show,
                    atoms,
                })
            }
            Command::Frame {
                object_name,
                number,
            } => self.frame(object_name, number).map(Outcome::Frame),
            Command::Reinitialize { scope, target } => self.reinitialize(scope, target),
            Command::Fit { selection } => {
                let points = selection_fit_points(&self.document, selection)?;
                let count = points.len();
                self.fit = Some(points);
                Ok(Outcome::Fitted(count))
            }
            Command::Projection { mode } => {
                self.camera.projection = mode;
                Ok(Outcome::Projection(mode))
            }
            Command::ExportPng {
                path,
                width,
                height,
                quality,
            } => self
                .png(path, Figure::png([width, height], quality))
                .map(Outcome::Png),
            Command::ExportImage { path, figure } => self.png(path, figure).map(Outcome::Png),
            Command::Select { .. } | Command::Count { .. } | Command::Distance { .. } => {
                unreachable!("handled by execute_document")
            }
        }
    }

    /// Reports whether the representation is enabled for this atom or residue.
    #[must_use]
    pub fn representation_at(
        &self,
        representation: ScriptRepresentation,
        atom: SceneAtomRef,
    ) -> Option<bool> {
        if self.document.scene_atom(atom.instance(), atom.atom()) != Some(atom) {
            return None;
        }
        let object = self.document.object(atom.object()).ok()?;
        let slot = object.topology().atom_index(atom.atom())?.get();
        self.sources.get(&atom.object())?.representations[representation as usize]
            .get(slot)
            .copied()
    }

    fn load(
        &mut self,
        path: &Path,
        name: Option<&str>,
        replace: bool,
    ) -> Result<LoadReport, CommandError> {
        let prepared = prepare_load(&self.document, path, name, replace)?;
        let structure = prepared.result.structures()[0].clone();
        let topology = structure.topology();
        let colors = Color::Element.for_topology(topology);
        let representations = default_representation_masks(topology);
        let object = prepared.register(&mut self.document, path)?;
        if let Some(key) = prepared.previous {
            self.sources.remove(&key);
        }
        let report = prepared.report(object);
        let explicit_colors = vec![false; colors.len()];
        self.sources.insert(
            object,
            LoadedObject {
                structure,
                colors,
                explicit_colors,
                frame_index: 0,
                representations,
            },
        );
        Ok(report)
    }

    fn frame(&mut self, name: &str, number: usize) -> Result<usize, CommandError> {
        let object =
            object_key(&self.document, name).ok_or_else(|| CommandError::UnknownObjectName {
                name: name.to_owned(),
            })?;
        let source = self
            .sources
            .get_mut(&object)
            .ok_or(DocumentError::UnknownObject { object })?;
        let (index, frame) = read_frame(&source.structure, name, number)?;
        self.document.set_object_frame(object, frame)?;
        source.frame_index = index;
        Ok(index + 1)
    }

    fn edit_structure(
        &mut self,
        name: &str,
        edit: StructureEdit<'_>,
    ) -> Result<Outcome, CommandError> {
        let object = edit_object(&self.document, name)?;
        let source = self
            .sources
            .get_mut(&object)
            .ok_or(DocumentError::UnknownObject { object })?;
        let edited = prepare_edit(
            &self.document,
            object,
            &source.structure,
            source.frame_index,
            edit,
        )?;
        let frame = edited
            .structure
            .load_frame(source.frame_index)
            .map_err(|error| CommandError::Edit(error.to_string()))?;
        let mut colors = Color::Element.for_topology(edited.structure.topology());
        let mut representations = default_representation_masks(edited.structure.topology());
        let mut explicit_colors = vec![false; colors.len()];
        for (slot, previous) in edited.previous_slots.iter().copied().enumerate() {
            if let Some(previous) = previous {
                if source.explicit_colors[previous] {
                    explicit_colors[slot] = true;
                    colors[slot] = source.colors[previous];
                }
                for (mask, old_mask) in representations.iter_mut().zip(&source.representations) {
                    mask[slot] = old_mask[previous];
                }
            }
        }
        self.document
            .install_edited_record(object, &edited, frame)?;
        let outcome = Outcome::Edited {
            atoms: edited.structure.topology().atom_count(),
            residues: edited.structure.topology().residues().len(),
        };
        source.structure = edited.structure;
        source.colors = colors;
        source.explicit_colors = explicit_colors;
        source.representations = representations;
        self.fit = None;
        Ok(outcome)
    }

    fn reinitialize(
        &mut self,
        scope: ResetScope,
        target: Option<&str>,
    ) -> Result<Outcome, CommandError> {
        use ResetScope as R;
        R::parse(scope.name(), target).map_err(CommandError::Edit)?;
        match scope {
            R::Everything => *self = Self::new(),
            R::Selections => self.document.delete_named_selections(None),
            R::Settings | R::Camera | R::Colors | R::Representations | R::Style => {
                if matches!(scope, R::Settings | R::Camera) {
                    self.camera = Camera::default();
                    self.fit = None;
                }
                if scope != R::Camera {
                    let object = target.and_then(|name| object_key(&self.document, name));
                    let scopes = if let Some(key) = object {
                        std::collections::BTreeMap::from([(
                            key,
                            (0..self.sources[&key].colors.len()).collect(),
                        )])
                    } else {
                        selection_slots(&self.document, target)?
                    };
                    for (key, slots) in scopes {
                        let source = self
                            .sources
                            .get_mut(&key)
                            .ok_or(DocumentError::UnknownObject { object: key })?;
                        let topology = source.structure.topology();
                        if scope != R::Representations {
                            let colors = Color::Element.for_topology(topology);
                            for &slot in &slots {
                                source.colors[slot] = colors[slot];
                                source.explicit_colors[slot] = false;
                            }
                        }
                        if scope != R::Colors {
                            for (mask, defaults) in source
                                .representations
                                .iter_mut()
                                .zip(default_representation_masks(topology))
                            {
                                for &slot in &slots {
                                    mask[slot] = defaults[slot];
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                return Err(CommandError::Edit(format!(
                    "reinitialize {} requires the desktop",
                    scope.name()
                )));
            }
        }
        Ok(Outcome::Reinitialized(scope))
    }

    fn color(&mut self, color: Color, expression: &str) -> Result<usize, CommandError> {
        color.validate()?;
        let scopes = selection_slots(&self.document, Some(expression))?;
        let mut changed = 0;
        for (object, slots) in scopes {
            let topology = self.document.object(object)?.topology();
            let palette = color.for_topology(topology);
            let source = self
                .sources
                .get_mut(&object)
                .ok_or(DocumentError::UnknownObject { object })?;
            for index in slots {
                source.colors[index] = palette[index];
                source.explicit_colors[index] = true;
                changed += 1;
            }
        }
        Ok(changed)
    }
}

/// Executes commands whose entire state lives in the document.
///
/// # Errors
///
/// Reports invalid selections or measurement endpoints.
pub fn execute_document(
    document: &mut Document,
    command: Command<'_>,
) -> Result<Option<Outcome>, CommandError> {
    let result = match command {
        Command::Select { name, expression } => {
            let selection = prepare_named_selection(document, name, expression)?;
            let count = selection.len();
            document.define_named_snapshot(name, selection)?;
            Outcome::Selected(count)
        }
        Command::Count { selection } => Outcome::Count(
            SelectionQuery(selection.unwrap_or("all"))
                .evaluate(document, DistanceMode::Cartesian)?
                .len(),
        ),
        Command::Distance { start, end } => {
            let first = measurement_position(document, start)?;
            let second = measurement_position(document, end)?;
            let distance = cartesian_distance(first, second);
            if !distance.is_finite() {
                return Err(CommandError::MeasurementRange);
            }
            Outcome::Distance(distance)
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

/// Validates a selection name and resolves its members before storage.
///
/// # Errors
/// Reports an invalid name or selection expression.
pub fn prepare_named_selection(
    document: &Document,
    name: &str,
    expression: &str,
) -> Result<SceneAtomSet, CommandError> {
    validate_selection_name(name)?;
    SelectionQuery(expression).evaluate(document, DistanceMode::Cartesian)
}

fn measurement_position(
    document: &Document,
    expression: &str,
) -> Result<PositionAngstrom, CommandError> {
    let selection = SelectionQuery(expression).evaluate(document, DistanceMode::Cartesian)?;
    let count = selection.len();
    if count != 1 {
        return Err(CommandError::MeasurementCardinality {
            expression: expression.to_owned(),
            count,
        });
    }
    document
        .positions(&selection)?
        .first()
        .map(|atom| atom.position)
        .ok_or_else(|| CommandError::MissingMeasurementCoordinates {
            expression: expression.to_owned(),
        })
}

/// Finds an object by its scene name.
#[must_use]
pub fn object_key(document: &Document, name: &str) -> Option<ObjectKey> {
    document
        .objects()
        .iter()
        .find(|object| object.name() == name)
        .map(crate::MolecularObject::key)
}

/// Validates a one-based frame number and loads its coordinates.
///
/// # Errors
///
/// Reports an out-of-range frame or a decoding error.
pub fn read_frame(
    structure: &ImportedStructure,
    name: &str,
    number: usize,
) -> Result<(usize, std::sync::Arc<axmol_core::CoordinateFrame>), CommandError> {
    let frames = structure.frame_count();
    let index = number
        .checked_sub(1)
        .filter(|&index| index < frames)
        .ok_or_else(|| CommandError::FrameOutOfRange {
            name: name.to_owned(),
            number,
            frames,
        })?;
    let frame = structure
        .load_frame(index)
        .map_err(|source| CommandError::ReadFrame {
            name: name.to_owned(),
            number,
            source,
        })?;
    Ok((index, frame))
}

/// Validated input to install the first coordinate-bearing record.
pub struct PreparedLoad {
    pub name: String,
    pub previous: Option<ObjectKey>,
    pub result: ImportResult,
    record: usize,
    record_count: usize,
}

impl PreparedLoad {
    /// Registers the new object in a document.
    ///
    /// # Errors
    ///
    /// Reports a frame or document error.
    pub fn register(
        &self,
        document: &mut Document,
        path: &Path,
    ) -> Result<ObjectKey, CommandError> {
        register_structure(
            document,
            self.name.clone(),
            &self.result.structures()[0],
            self.previous.is_some(),
        )
        .map_err(|source| CommandError::Register {
            path: path.to_owned(),
            source: Box::new(source),
        })
    }

    /// Describes the loaded object.
    #[must_use]
    pub fn report(&self, object: ObjectKey) -> LoadReport {
        let structure = &self.result.structures()[0];
        LoadReport {
            object,
            name: self.name.clone(),
            atoms: structure.topology().atoms().len(),
            bonds: structure.topology().bonds().len(),
            frames: structure.frame_count(),
            record: self.record,
            record_count: self.record_count,
            diagnostics: self.result.diagnostics().to_vec(),
        }
    }
}

/// Resolves and imports the record selected by the shared load command.
///
/// # Errors
///
/// Reports duplicate names, format errors, or files without coordinates.
pub fn prepare_load(
    document: &Document,
    path: &Path,
    name: Option<&str>,
    replace: bool,
) -> Result<PreparedLoad, CommandError> {
    let name = name.map_or_else(
        || {
            path.file_stem().map_or_else(
                || "molecule".to_owned(),
                |stem| stem.to_string_lossy().into_owned(),
            )
        },
        str::to_owned,
    );
    if name.trim().is_empty() {
        return Err(CommandError::InvalidObjectName);
    }
    let previous = object_key(document, &name);
    if previous.is_some() && !replace {
        return Err(DocumentError::DuplicateObjectName { name }.into());
    }
    let result = load_file(path, &|| false)?;
    let record_count = result.structures().len();
    let record = result
        .structures()
        .iter()
        .position(|structure| structure.frame_count() > 0);
    let result = record
        .and_then(|index| result.into_record(index))
        .ok_or_else(|| CommandError::NoCoordinateRecords {
            path: path.to_owned(),
        })?;
    Ok(PreparedLoad {
        name,
        previous,
        result,
        record: record.unwrap_or_default() + 1,
        record_count,
    })
}

/// Imports a structure file using the same dispatch for library and desktop requests.
///
/// # Errors
///
/// Reports the path and underlying file or format error. Cancellation is propagated from the importer.
pub fn load_file(path: &Path, cancelled: &impl Fn() -> bool) -> Result<ImportResult, CommandError> {
    axmol_io::import_file_cancellable(path, cancelled).map_err(|source| CommandError::Load {
        path: path.to_owned(),
        source: Box::new(source),
    })
}

/// Installs a normalized structure and its initial frame in a document.
///
/// # Errors
///
/// Returns a frame decoding or document error. The old scene stays valid on failure.
pub fn register_structure(
    document: &mut Document,
    name: String,
    structure: &ImportedStructure,
    replace: bool,
) -> Result<ObjectKey, CommandError> {
    let frame = structure
        .load_frame(0)
        .map_err(|source| CommandError::ReadFrame {
            name: name.clone(),
            number: 1,
            source,
        })?;
    Ok(document.insert_object(name, structure.shared_topology(), frame, replace)?)
}

/// Selection input shared by the library and desktop command adapters.
pub struct SelectionQuery<'a>(pub &'a str);

impl SelectionQuery<'_> {
    /// Parses selection input using the `AXMol` grammar.
    ///
    /// # Errors
    ///
    /// Reports malformed input with its parse location when available.
    pub fn parse(&self) -> Result<SelectionExpr, CommandError> {
        parse_selection(self.0).map_err(|source| CommandError::SelectionSyntax {
            expression: self.0.to_owned(),
            source,
        })
    }

    /// Resolves the selection in the given scene and distance mode.
    ///
    /// # Errors
    ///
    /// Reports syntax and scene evaluation errors with the original expression.
    pub fn evaluate(
        &self,
        document: &Document,
        mode: DistanceMode,
    ) -> Result<SceneAtomSet, CommandError> {
        let parsed = self.parse()?;
        document
            .evaluate(&parsed, mode)
            .map_err(|source| CommandError::SelectionEvaluation {
                expression: self.0.to_owned(),
                source,
            })
    }
}

/// Checks that a selection name can be used as a bare selection expression.
///
/// # Errors
///
/// Rejects reserved names and names parsed as predicates or compound expressions.
pub fn validate_selection_name(name: &str) -> Result<(), CommandError> {
    let bare_name = !name.chars().any(char::is_whitespace)
        && matches!(parse_selection(name), Ok(SelectionExpr::Named(parsed)) if parsed == name);
    if bare_name
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "and" | "or" | "within" | "around" | "of" | "sel" | "sele" | "previous"
        )
    {
        return Ok(());
    }
    Err(CommandError::InvalidSelectionName {
        name: name.to_owned(),
    })
}

/// Failure from a shared application command.
#[derive(Debug)]
pub enum CommandError {
    Edit(String),
    Load {
        path: PathBuf,
        source: Box<FileImportError>,
    },
    Register {
        path: PathBuf,
        source: Box<Self>,
    },
    NoCoordinateRecords {
        path: PathBuf,
    },
    InvalidObjectName,
    UnknownObjectName {
        name: String,
    },
    InvalidSelectionName {
        name: String,
    },
    SelectionSyntax {
        expression: String,
        source: SelectionParseError,
    },
    SelectionEvaluation {
        expression: String,
        source: DocumentError,
    },
    FrameOutOfRange {
        name: String,
        number: usize,
        frames: usize,
    },
    ReadFrame {
        name: String,
        number: usize,
        source: io::Error,
    },
    MeasurementCardinality {
        expression: String,
        count: usize,
    },
    MissingMeasurementCoordinates {
        expression: String,
    },
    MeasurementRange,
    Fit(String),
    Png {
        path: PathBuf,
        message: String,
    },
    Color(ColorError),
    Scene(DocumentError),
}

impl fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Register { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::NoCoordinateRecords { path } => write!(
                formatter,
                "{}: no coordinate-bearing structures",
                path.display()
            ),
            Self::InvalidObjectName => formatter.write_str("object name cannot be empty"),
            Self::UnknownObjectName { name } => write!(formatter, "unknown object {name:?}"),
            Self::InvalidSelectionName { name } => {
                write!(formatter, "invalid or reserved selection name {name:?}")
            }
            Self::SelectionSyntax { expression, source } => {
                write!(formatter, "selection {expression:?}: {source}")
            }
            Self::SelectionEvaluation { expression, source } => {
                write!(formatter, "selection {expression:?}: {source}")
            }
            Self::FrameOutOfRange {
                name,
                number,
                frames,
            } => write!(
                formatter,
                "frame {number} is out of range for {name:?}; expected 1–{frames}"
            ),
            Self::ReadFrame {
                name,
                number,
                source,
            } => write!(
                formatter,
                "cannot read frame {number} of {name:?}: {source}"
            ),
            Self::MeasurementCardinality { expression, count } => write!(
                formatter,
                "measurement endpoint {expression:?} matched {count} atoms (expected one)"
            ),
            Self::MissingMeasurementCoordinates { expression } => write!(
                formatter,
                "measurement endpoint {expression:?} has no coordinates in the active frame"
            ),
            Self::MeasurementRange => formatter.write_str("measurement exceeds the numeric range"),
            Self::Edit(message) | Self::Fit(message) => formatter.write_str(message),
            Self::Png { path, message } => write!(formatter, "{}: {message}", path.display()),
            Self::Color(source) => source.fmt(formatter),
            Self::Scene(source) => source.fmt(formatter),
        }
    }
}

impl Error for CommandError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Load { source, .. } => Some(source.as_ref()),
            Self::Register { source, .. } => Some(source.as_ref()),
            Self::ReadFrame { source, .. } => Some(source),
            Self::SelectionSyntax { source, .. } => Some(source),
            Self::SelectionEvaluation { source, .. } | Self::Scene(source) => Some(source),
            Self::Color(source) => Some(source),
            _ => None,
        }
    }
}

impl From<DocumentError> for CommandError {
    fn from(source: DocumentError) -> Self {
        Self::Scene(source)
    }
}

impl From<ColorError> for CommandError {
    fn from(source: ColorError) -> Self {
        Self::Color(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::tests::structure;

    #[test]
    fn distance_rejects_an_endpoint_without_coordinates() {
        let (topology, frame) = structure(vec![None, Some([1.0, 0.0, 0.0]), None], false);
        let mut session = Session::new();
        session
            .document
            .add_object("fixture", topology, frame)
            .unwrap();
        assert!(matches!(
            session.execute(Command::Distance {
                start: "name CA",
                end: "name CB",
            }),
            Err(CommandError::MissingMeasurementCoordinates { expression }) if expression == "name CA"
        ));
    }
}
