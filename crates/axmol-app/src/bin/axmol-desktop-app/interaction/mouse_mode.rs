use egui::{Modifiers, PointerButton, Ui};

use crate::{AxmolApp, Command};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MouseMode {
    #[default]
    Viewing,
    Editing,
}

impl MouseMode {
    pub(crate) const ALL: [Self; 2] = [Self::Viewing, Self::Editing];

    pub(crate) const HELP: &[&str] = &[
        "mouse [viewing|editing]   report or set the viewport mouse mode",
        "Viewing is the startup mode. Left click selects, and left drag rotates the scene.",
        "Middle drag or Alt + left drag pans. Right drag or the wheel zooms.",
        "Viewing also accepts Ctrl + left drag for panning.",
        "In Editing, hold Ctrl when pressing the left button. Drag label text to move that label, or drag an atom to move it or its selection.",
        "macOS also accepts Command for editing and Option + left drag for panning.",
        "Release the mouse button to commit. Escape or switching modes cancels an unfinished drag.",
        "Use undo to revert a committed move. The move and label move commands are available in both modes.",
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Viewing => "viewing",
            Self::Editing => "editing",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Viewing => "Viewing",
            Self::Editing => "Editing",
        }
    }

    pub(crate) fn parse(arguments: &str) -> Result<Option<Self>, String> {
        if arguments.is_empty() {
            return Ok(None);
        }
        Self::ALL
            .into_iter()
            .find(|mode| mode.name().eq_ignore_ascii_case(arguments))
            .map(Some)
            .ok_or_else(|| "usage: mouse [viewing|editing]".into())
    }

    pub(crate) fn drag(self, button: PointerButton, modifiers: Modifiers) -> Option<DragAction> {
        let control = modifiers.ctrl || modifiers.mac_cmd;
        match (button, modifiers.shift, control, modifiers.alt) {
            (PointerButton::Primary, false, true, false) if self == Self::Editing => {
                Some(DragAction::MoveAtoms)
            }
            (PointerButton::Primary, false, false, false) => Some(DragAction::Rotate),
            (PointerButton::Primary, false, false, true)
            | (PointerButton::Middle, false, false, false) => Some(DragAction::Pan),
            (PointerButton::Primary, false, true, false) if self == Self::Viewing => {
                Some(DragAction::Pan)
            }
            (PointerButton::Secondary, false, false, false) => Some(DragAction::Zoom),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragAction {
    Rotate,
    Pan,
    Zoom,
    MoveAtoms,
}

impl AxmolApp {
    pub(crate) fn mouse_mode_command(&mut self, mode: Option<MouseMode>) {
        if let Some(mode) = mode
            && mode != self.mouse_mode
        {
            self.cancel_atom_drag();
            self.label_drag = None;
            self.viewport_drag = None;
            self.viewport_press = None;
            self.finish_camera_gestures(false, false);
            self.mouse_mode = mode;
        }
        self.say(format!("mouse {}", self.mouse_mode.name()));
    }

    pub(crate) fn mouse_mode_options(&mut self, ui: &mut Ui) {
        for mode in MouseMode::ALL {
            if ui
                .selectable_label(self.mouse_mode == mode, mode.label())
                .clicked()
            {
                self.submit(Command::Mouse(Some(mode)));
                ui.close();
            }
        }
    }

    pub(crate) fn mouse_mode_control(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Mouse");
            ui.menu_button(self.mouse_mode.label(), |ui| self.mouse_mode_options(ui));
        });
        let pan_hint = if self.mouse_mode == MouseMode::Viewing {
            "Middle drag, Alt/Option + left drag, or Ctrl + left drag"
        } else {
            "Middle drag or Alt/Option + left drag"
        };
        egui::Grid::new("mouse_bindings")
            .spacing(egui::vec2(7.0, 2.0))
            .show(ui, |ui| {
                for (gesture, action, hint) in [
                    ("Left drag", "Rotate", "Drag the structure to rotate"),
                    ("Middle drag", "Pan", pan_hint),
                    ("Right drag / wheel", "Zoom", "Drag up or down, or scroll"),
                ] {
                    ui.label(egui::RichText::new(gesture).size(11.0))
                        .on_hover_text(hint);
                    ui.label(egui::RichText::new(action).size(11.0));
                    ui.end_row();
                }
                if self.mouse_mode == MouseMode::Editing {
                    ui.label(egui::RichText::new("Ctrl+left drag").size(11.0))
                        .on_hover_text("Drag a label or an atom with Ctrl held. macOS also accepts ⌘. Release to commit, or press Esc to cancel.");
                    ui.label(egui::RichText::new("Move").size(11.0));
                    ui.end_row();
                }
            });
    }
}
