use axmol_app::commands::{Command, CommandError};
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

pub(super) enum SessionError<'input> {
    Closed,
    Poisoned,
    Command(Box<(Command<'input>, CommandError)>),
}

impl SessionError<'_> {
    pub(super) fn into_python(self) -> PyErr {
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
                    | Command::Reinitialize { .. }
                    | Command::Edit { .. }
                    | Command::DeleteObject { .. } => AXMolError::new_err(message),
                    Command::Color { .. } => ColorError::new_err(message),
                    Command::Frame { .. } => FrameError::new_err(message),
                    Command::Distance { .. } => MeasurementError::new_err(message),
                    Command::Fit { .. } | Command::Projection { .. } => ViewError::new_err(message),
                    Command::ExportPng { .. } | Command::ExportImage { .. } => {
                        ExportError::new_err(message)
                    }
                }
            }
        }
    }
}

pub(super) fn unexpected_outcome() -> PyErr {
    AXMolError::new_err("unexpected result from the Rust command")
}
