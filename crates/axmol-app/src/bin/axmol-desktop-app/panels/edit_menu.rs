//! Routes Edit menu and keyboard operations to the focused text editor or scene.

use egui::{Context, Event, Key, KeyboardShortcut, Modifiers, TextEdit, Ui, ViewportCommand};

use crate::{
    AxmolApp,
    command::{Command, Selection},
    console,
    edit_history::HistoryAction,
    object_panel::SceneCommand,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) enum EditAction {
    History(HistoryAction),
    Cut,
    Copy,
    Paste,
    SelectAll,
    CopyLog,
}

#[derive(Clone, Copy)]
struct TextTarget {
    id: egui::Id,
    cursor: Option<egui::text::CCursorRange>,
}

#[derive(Clone, Copy, Default)]
struct EditPopupFocus {
    text: Option<TextTarget>,
    captured: bool,
}

pub(crate) struct EditRequest {
    action: EditAction,
    text: Option<TextTarget>,
}

impl From<EditAction> for EditRequest {
    fn from(action: EditAction) -> Self {
        Self { action, text: None }
    }
}

pub(crate) const EDIT_GROUPS: [&[(&str, EditAction)]; 3] = [
    &[
        ("Undo", EditAction::History(HistoryAction::Undo)),
        ("Redo", EditAction::History(HistoryAction::Redo)),
    ],
    &[
        ("Cut", EditAction::Cut),
        ("Copy", EditAction::Copy),
        ("Paste", EditAction::Paste),
        ("Select All", EditAction::SelectAll),
    ],
    &[("Copy Console Log", EditAction::CopyLog)],
];

impl EditAction {
    fn shortcut(self) -> Option<KeyboardShortcut> {
        let (key, modifiers) = match self {
            Self::History(HistoryAction::Undo) => (Key::Z, Modifiers::COMMAND),
            Self::History(HistoryAction::Redo) => (Key::Z, Modifiers::COMMAND | Modifiers::SHIFT),
            Self::Cut => (Key::X, Modifiers::COMMAND),
            Self::Copy => (Key::C, Modifiers::COMMAND),
            Self::Paste => (Key::V, Modifiers::COMMAND),
            Self::SelectAll => (Key::A, Modifiers::COMMAND),
            Self::CopyLog => return None,
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn accelerator(self) -> Option<muda::accelerator::Accelerator> {
        use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code, Modifiers as NativeModifiers};

        let shortcut = self.shortcut()?;
        let key = match shortcut.logical_key {
            Key::Z => Code::KeyZ,
            Key::X => Code::KeyX,
            Key::C => Code::KeyC,
            Key::V => Code::KeyV,
            Key::A => Code::KeyA,
            _ => return None,
        };
        let modifiers = if shortcut.modifiers.shift {
            CMD_OR_CTRL | NativeModifiers::SHIFT
        } else {
            CMD_OR_CTRL
        };
        Some(Accelerator::new(Some(modifiers), key))
    }
}

fn focused_editor(ctx: &Context) -> Option<egui::Id> {
    let focus = ctx.memory(egui::Memory::focused)?;
    TextEdit::load_state(ctx, focus).map(|_| focus)
}

fn enqueue_key(ctx: &Context, shortcut: KeyboardShortcut) {
    ctx.input_mut(|input| {
        input.events.push(Event::Key {
            key: shortcut.logical_key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: shortcut.modifiers,
        });
    });
}

impl AxmolApp {
    fn text_history_focused(&self, ctx: &Context, action: HistoryAction) -> bool {
        self.text_history_available(ctx, action, focused_editor(ctx))
    }

    fn text_history_available(
        &self,
        ctx: &Context,
        action: HistoryAction,
        focus: Option<egui::Id>,
    ) -> bool {
        focus.is_some_and(|focus| {
            focus != console::command_id() || self.console.has_text_edit(ctx, action)
        })
    }

    pub(crate) fn history_command(&self, action: HistoryAction) -> Option<Command<'static>> {
        let view = self.history.latest(action);
        let scene = self.scene_history.latest(action);
        if scene > view {
            Some(Command::Scene(match action {
                HistoryAction::Undo => SceneCommand::Undo,
                HistoryAction::Redo => SceneCommand::Redo,
            }))
        } else {
            view.map(|_| Command::History(action))
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn edit_action_enabled(&self, ctx: &Context, action: EditAction) -> bool {
        self.edit_enabled_for(ctx, action, focused_editor(ctx))
    }

    fn edit_enabled_for(&self, ctx: &Context, action: EditAction, focus: Option<egui::Id>) -> bool {
        match action {
            EditAction::History(action) => {
                self.text_history_available(ctx, action, focus)
                    || self.history_command(action).is_some()
            }
            EditAction::Cut => focus.is_some(),
            EditAction::SelectAll => focus.is_some() || self.mol.is_some(),
            EditAction::CopyLog => !self.log.is_empty(),
            EditAction::Copy | EditAction::Paste => true,
        }
    }

    pub(crate) fn handle_edit_actions(&mut self, ctx: &Context) {
        for EditRequest { action, text } in std::mem::take(&mut self.pending_edit_actions) {
            if let Some(text) = text
                && let Some(mut state) = TextEdit::load_state(ctx, text.id)
            {
                state.cursor.set_char_range(text.cursor);
                state.store(ctx, text.id);
                ctx.memory_mut(|memory| memory.request_focus(text.id));
            }
            if let Some(shortcut) = action.shortcut() {
                ctx.input_mut(|input| input.consume_shortcut(&shortcut));
            }
            self.run_edit_action(ctx, action);
        }
        for action in [HistoryAction::Redo, HistoryAction::Undo] {
            if self.text_history_focused(ctx, action) {
                continue;
            }
            let shortcut = EditAction::History(action)
                .shortcut()
                .expect("history shortcut");
            let pressed = ctx.input_mut(|input| {
                let alternate = cfg!(not(target_os = "macos"))
                    && matches!(action, HistoryAction::Redo)
                    && input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y));
                input.consume_shortcut(&shortcut) || alternate
            });
            if pressed && let Some(command) = self.history_command(action) {
                self.submit(command);
            }
        }
        if focused_editor(ctx).is_none() {
            if ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::A))
            }) {
                self.run_edit_action(ctx, EditAction::SelectAll);
            }
            if ctx.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Paste(_)))
            }) {
                ctx.memory_mut(|memory| memory.request_focus(console::command_id()));
            }
        }
    }

    fn run_edit_action(&mut self, ctx: &Context, action: EditAction) {
        match action {
            EditAction::History(history) => {
                if self.text_history_focused(ctx, history) {
                    enqueue_key(ctx, action.shortcut().expect("history shortcut"));
                } else if let Some(command) = self.history_command(history) {
                    self.submit(command);
                }
            }
            EditAction::Cut => ctx.input_mut(|input| {
                if !input.events.iter().any(|event| matches!(event, Event::Cut)) {
                    input.events.push(Event::Cut);
                }
            }),
            EditAction::Copy => ctx.input_mut(|input| {
                if !input
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Copy))
                {
                    input.events.push(Event::Copy);
                }
            }),
            EditAction::Paste => {
                if focused_editor(ctx).is_none() {
                    ctx.memory_mut(|memory| memory.request_focus(console::command_id()));
                }
                if !ctx.input(|input| {
                    input
                        .events
                        .iter()
                        .any(|event| matches!(event, Event::Paste(_)))
                }) {
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                }
            }
            EditAction::SelectAll => {
                if focused_editor(ctx).is_some() {
                    enqueue_key(ctx, action.shortcut().expect("select all shortcut"));
                } else if self.mol.is_some() {
                    self.submit(Command::Select(Selection::Expression("all")));
                }
            }
            EditAction::CopyLog => console::copy_log(ctx, &self.log),
        }
    }

    pub(crate) fn fallback_edit_menu(&mut self, ui: &mut Ui) {
        let key = ui.id().with("edit_menu_text_focus");
        let ctx = ui.ctx().clone();
        let focused = focused_editor(&ctx);
        let previous = ui
            .data(|data| data.get_temp::<EditPopupFocus>(key))
            .unwrap_or_default();
        let capture = |id| TextTarget {
            id,
            cursor: TextEdit::load_state(&ctx, id).and_then(|state| state.cursor.char_range()),
        };
        let saved = if previous.captured {
            previous.text
        } else {
            focused.or(previous.text.map(|text| text.id)).map(capture)
        };
        let menu = ui.menu_button("Edit", |ui| {
            for (index, group) in EDIT_GROUPS.into_iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                for &(label, action) in group {
                    let mut button = egui::Button::new(label);
                    if let Some(shortcut) = action.shortcut() {
                        button = button.shortcut_text(ui.ctx().format_shortcut(&shortcut));
                    }
                    if ui
                        .add_enabled(
                            self.edit_enabled_for(ui.ctx(), action, saved.map(|text| text.id)),
                            button,
                        )
                        .clicked()
                    {
                        self.pending_edit_actions.push(EditRequest {
                            action,
                            text: saved,
                        });
                        ui.ctx().request_repaint();
                        ui.close();
                    }
                }
            }
        });
        let captured = menu.inner.is_some()
            || (menu.response.contains_pointer() && ui.input(|input| input.pointer.primary_down()));
        let text = if captured {
            saved
        } else {
            focused.map(capture)
        };
        ui.data_mut(|data| data.insert_temp(key, EditPopupFocus { text, captured }));
    }
}
