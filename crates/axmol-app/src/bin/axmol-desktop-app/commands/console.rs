mod completion;
mod syntax;

use self::completion::Completion;
use crate::object_tree::Node;
use std::collections::VecDeque;

use egui::{
    Context, Event, Id, Key, Modifiers, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

const HISTORY_CAPACITY: usize = 200;

pub(crate) fn command_id() -> Id {
    Id::new("console_command")
}

pub(crate) fn copy_log(ctx: &Context, lines: &[String]) {
    ctx.copy_text(lines.join("\n"));
}

pub(crate) fn show_log(ui: &mut Ui, lines: &[String]) {
    for line in lines {
        let row = ui.add(egui::Label::new(syntax::log(ui, line)).selectable(true));
        row.context_menu(|ui| {
            if ui.button("Copy Line").clicked() {
                ui.copy_text(line.clone());
                ui.close();
            }
            if ui.button("Copy Console Log").clicked() {
                copy_log(ui.ctx(), lines);
                ui.close();
            }
        });
    }
}

#[derive(Default)]
pub(crate) struct Console {
    input: String,
    history: VecDeque<String>,
    recall: Option<Recall>,
    initialized: bool,
    tab: Option<TabCycle>,
}

struct Recall {
    index: usize,
    draft: String,
}

struct TabCycle {
    completion: Completion,
    cursor: usize,
    choice: Option<usize>,
}

impl Console {
    pub(crate) fn show(&mut self, ui: &mut Ui, nodes: &[Node]) -> Option<String> {
        let id = command_id();
        if !self.initialized {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.initialized = true;
        }

        let focused = ui.memory(|memory| memory.has_focus(id));
        let complete = focused && consume_key(ui, Key::Tab);
        if focused {
            // TextEdit coalesces typing. Keep a separate undo point for a cut
            // or paste even when it immediately follows typing a draft.
            if ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Cut | Event::Paste(_)))
            }) && let Some(mut state) = TextEdit::load_state(ui.ctx(), id)
                && let Some(cursor) = state.cursor.char_range()
            {
                let mut undoer = state.undoer();
                undoer.add_undo(&(cursor, self.input.clone()));
                state.set_undoer(undoer);
            }
            let recalled = if consume_key(ui, Key::ArrowUp) {
                self.recall_previous()
            } else if consume_key(ui, Key::ArrowDown) {
                self.recall_next()
            } else {
                false
            };
            if recalled {
                self.set_cursor(ui, id, self.input.len());
            }
            if let Some(tab) = &self.tab {
                let mut hint = tab
                    .completion
                    .choices
                    .iter()
                    .take(5)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("  ");
                if tab.completion.choices.len() > 5 {
                    hint.push_str("  …");
                }
                ui.add(egui::Label::new(egui::RichText::new(hint).monospace().small()).truncate())
                    .on_hover_text(tab.completion.choices.join("  "));
            }
        }

        let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, width| {
            let mut job = syntax::code(ui, buffer.as_str());
            job.wrap.max_width = width;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let response = ui
            .horizontal(|ui| {
                ui.label(">");
                ui.add_sized(
                    [ui.available_width(), 22.0],
                    TextEdit::singleline(&mut self.input)
                        .id(id)
                        .code_editor()
                        .layouter(&mut layouter)
                        .hint_text("command · Tab to complete")
                        .return_key(None),
                )
            })
            .inner;
        // egui decides Tab traversal before widgets run. On the first
        // focused frame its TextEdit filter may not be installed yet.
        if complete && !response.has_focus() {
            response.request_focus();
            ui.ctx().request_repaint();
        }
        let cursor = TextEdit::load_state(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range())
            .and_then(|range| self.input.char_indices().nth(range.primary.index.into()))
            .map_or(self.input.len(), |(index, _)| index);
        if (!response.has_focus()
            || response.changed()
            || self.tab.as_ref().is_some_and(|tab| tab.cursor != cursor))
            && self.tab.take().is_some()
        {
            ui.ctx().request_repaint();
        }
        if complete && let Some(cursor) = self.complete(cursor, nodes) {
            self.set_cursor(ui, id, cursor);
            ui.ctx().request_repaint();
        }
        if response.has_focus() && consume_key(ui, Key::Enter) {
            let command = self.submit();
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                state.clear_undoer();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(0))));
                state.store(ui.ctx(), id);
            }
            return command;
        }
        None
    }

    pub(crate) fn has_text_edit(
        &self,
        ctx: &Context,
        action: crate::edit_history::HistoryAction,
    ) -> bool {
        if !self.input.is_empty() {
            return true;
        }
        let Some(state) = TextEdit::load_state(ctx, command_id()) else {
            return false;
        };
        let cursor = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
        let current = (cursor, self.input.clone());
        match action {
            crate::edit_history::HistoryAction::Undo => state.undoer().has_undo(&current),
            crate::edit_history::HistoryAction::Redo => state.undoer().has_redo(&current),
        }
    }

    fn set_cursor(&self, ui: &Ui, id: Id, byte: usize) {
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
            let cursor = CCursor::new(self.input[..byte].chars().count());
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            TextEdit::store_state(ui.ctx(), id, state);
        }
    }

    fn complete(&mut self, cursor: usize, nodes: &[Node]) -> Option<usize> {
        self.recall = None;
        if let Some(tab) = &mut self.tab
            && tab.cursor == cursor
        {
            let choice = tab
                .choice
                .map_or(0, |index| (index + 1) % tab.completion.choices.len());
            tab.cursor = tab.completion.replace(&mut self.input, Some(choice), false);
            tab.choice = Some(choice);
            return Some(tab.cursor);
        }
        self.tab = None;
        let mut completion = Completion::at(&self.input, cursor, nodes)?;
        if completion.choices.len() == 1 {
            return Some(completion.replace(&mut self.input, Some(0), true));
        }
        let cursor = if completion.common_prefix(&self.input).is_some() {
            completion.replace(&mut self.input, None, false)
        } else {
            cursor
        };
        self.tab = Some(TabCycle {
            completion,
            cursor,
            choice: None,
        });
        Some(cursor)
    }

    fn submit(&mut self) -> Option<String> {
        self.tab = None;
        self.recall = None;
        let input = std::mem::take(&mut self.input);
        let command = input.trim();
        if command.is_empty() {
            return None;
        }
        if self.history.back().is_none_or(|last| last != command) {
            if self.history.len() == HISTORY_CAPACITY {
                self.history.pop_front();
            }
            self.history.push_back(command.to_owned());
        }
        Some(command.to_owned())
    }

    fn recall_previous(&mut self) -> bool {
        self.tab = None;
        if let Some(recall) = &mut self.recall {
            if recall.index == 0 {
                return false;
            }
            recall.index -= 1;
            self.input.clone_from(&self.history[recall.index]);
        } else if let Some(command) = self.history.back() {
            self.recall = Some(Recall {
                index: self.history.len() - 1,
                draft: std::mem::replace(&mut self.input, command.clone()),
            });
        } else {
            return false;
        }
        true
    }

    fn recall_next(&mut self) -> bool {
        self.tab = None;
        let Some(recall) = &mut self.recall else {
            return false;
        };
        recall.index += 1;
        if let Some(command) = self.history.get(recall.index) {
            self.input.clone_from(command);
        } else if let Some(recall) = self.recall.take() {
            self.input = recall.draft;
        }
        true
    }
}

fn consume_key(ui: &Ui, key: Key) -> bool {
    ui.input_mut(|input| {
        let before = input.events.len();
        input.events.retain(|event| {
            !matches!(event, Event::Key { key: pressed_key, modifiers: Modifiers::NONE, pressed: true, .. }
                if *pressed_key == key)
        });
        input.events.len() != before
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_completes_and_cycles_without_submitting() {
        let mut console = Console::default();
        let context = egui::Context::default();
        let mut draw = |events| {
            let mut submitted = None;
            context
                .run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        submitted = console.show(ui, &[]);
                    },
                )
                .drop_without_applying_deltas();
            (console.input.clone(), submitted)
        };
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        draw(Vec::new());
        assert_eq!(
            draw(vec![Event::Text("sho".into()), key(Key::Tab)]),
            ("show ".into(), None)
        );
        assert_eq!(
            draw(vec![Event::Text("car".into()), key(Key::Tab)]),
            ("show cartoon ".into(), None)
        );
        assert_eq!(
            draw(vec![key(Key::Enter)]).1.as_deref(),
            Some("show cartoon")
        );
        assert_eq!(
            draw(vec![Event::Text("sele".into()), key(Key::Tab)]).0,
            "sele"
        );
        assert_eq!(draw(vec![key(Key::Tab)]).0, "sele");
        assert_eq!(draw(vec![key(Key::Tab)]).0, "select");
        assert_eq!(draw(vec![key(Key::ArrowUp)]).0, "show cartoon");
        assert_eq!(draw(vec![key(Key::ArrowDown)]).0, "select");
    }

    #[test]
    fn completion_preserves_text_after_the_token_and_quoted_paths() {
        let mut console = Console {
            input: "show car, chain 蛋白".into(),
            ..Default::default()
        };
        assert_eq!(
            console.complete("show car".len(), &[]),
            Some("show cartoon".len())
        );
        assert_eq!(console.input, "show cartoon, chain 蛋白");
        assert!(Completion::at("open \"demo 蛋白", "open \"demo 蛋白".len(), &[]).is_none());
        console.input = "appearance sho".into();
        console.complete(console.input.len(), &[]);
        assert_eq!(console.input, "appearance show ");
        console.input = "appearance window hi".into();
        console.complete(console.input.len(), &[]);
        assert_eq!(console.input, "appearance window hide ");
    }

    #[test]
    fn camera_completion_includes_defaults_names_and_ids() {
        let mut tree = crate::object_tree::ObjectTree::default();
        tree.add("蛋白 complex", false).unwrap();
        let mut console = Console {
            input: "zoom al".into(),
            ..Default::default()
        };
        let nodes = tree.nodes();
        let choices = Completion::at("orient ", 7, nodes).unwrap().choices;
        assert_eq!(choices, ["all", "active", "sele", "\"蛋白 complex\""]);
        for (before, after) in [
            ("zoom al", "zoom all "),
            ("orient #", "orient #1 "),
            ("center #", "center #1 "),
            ("centre fr", "centre front "),
            ("scene atoms 1 hide hy", "scene atoms 1 hide hydrogens "),
            ("orient \"蛋白 c", "orient \"蛋白 complex\" "),
            ("label resi", "label residue"),
            ("label residues, se", "label residues, sele "),
            ("label chains, #", "label chains, #1 "),
            ("show sticks, #", "show sticks, #1 "),
            ("hide water, act", "hide water, active "),
            ("color cyan, act", "color cyan, active "),
            ("show sticks, \"蛋白 c", "show sticks, \"蛋白 complex\" "),
            ("color cyan, \"蛋白 c", "color cyan, \"蛋白 complex\" "),
            (
                "label style size 18, \"蛋白 c",
                "label style size 18, \"蛋白 complex\" ",
            ),
        ] {
            console.input = before.into();
            assert_eq!(
                console.complete(console.input.len(), nodes),
                Some(after.len())
            );
            assert_eq!(console.input, after);
        }
    }

    #[test]
    fn completion_offers_unused_png_size_arguments() {
        let choices = |input: &str| Completion::at(input, input.len(), &[]).unwrap().choices;
        assert_eq!(choices("help sav"), ["save", "save_session"]);
        assert_eq!(choices("help lo"), ["load", "log"]);
        assert_eq!(choices("help scene g"), ["group"]);
        assert_eq!(choices("help set orth"), ["orthoscopic"]);
        assert_eq!(choices("get label_c"), ["label_color"]);
        assert_eq!(choices("unset stick_r"), ["stick_radius"]);
        assert_eq!(choices("set orthoscopic, tr"), ["true"]);
        assert_eq!(choices("set surface_color, cy"), ["cyan"]);
        assert_eq!(choices("get surface_color, al"), ["all"]);
        assert_eq!(choices("set line_width, 3, act"), ["active"]);
        assert_eq!(choices("set surface_color [0.1, 0.2, 0.3], al"), ["all"]);
        assert_eq!(choices("mouse "), ["editing", "viewing"]);
        assert_eq!(
            choices("help label "),
            ["expressions", "fields", "style", "targets"]
        );
        assert_eq!(
            choices("scene label 1 by resi"),
            ["residue-code", "residue-id", "residue-name", "residues"]
        );
        assert_eq!(choices("sele label by occ"), ["occupancy"]);
        assert_eq!(choices("label occ"), ["occupancy"]);
        assert_eq!(choices("label style font s"), ["sans"]);
        assert_eq!(choices("label style bac"), ["background"]);
        assert_eq!(choices("label style background non"), ["none"]);
        assert_eq!(
            choices("png \"my figure.png\" --w"),
            ["--width", "--width-mm"]
        );
        assert_eq!(
            choices("png \"my figure.png\" --width 1200 "),
            ["--aa", "--ao", "--bg", "--dpi", "--height", "--shadows"]
        );
        let input = "png view.png --width ";
        assert!(Completion::at(input, input.len(), &[]).is_none());
        for input in ["save model.pdb ", "save model.cif.gz ", "save work.axmol "] {
            assert!(Completion::at(input, input.len(), &[]).is_none());
        }
    }
}
