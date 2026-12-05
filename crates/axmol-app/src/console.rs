use std::collections::VecDeque;

use egui::{
    Event, Id, Key, Modifiers, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

const HISTORY_CAPACITY: usize = 200;

#[derive(Default)]
pub(super) struct Console {
    input: String,
    history: VecDeque<String>,
    recall: Option<Recall>,
    initialized: bool,
}

struct Recall {
    index: usize,
    draft: String,
}

impl Console {
    pub(super) fn show(&mut self, ui: &mut Ui) -> Option<String> {
        let id = Id::new("console_command");
        if !self.initialized {
            ui.memory_mut(|memory| memory.request_focus(id));
            self.initialized = true;
        }

        if ui.memory(|memory| memory.has_focus(id)) {
            let recalled = if consume_key(ui, Key::ArrowUp) {
                self.recall_previous()
            } else if consume_key(ui, Key::ArrowDown) {
                self.recall_next()
            } else {
                false
            };
            if recalled && let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                let end = CCursor::new(self.input.chars().count());
                state.cursor.set_char_range(Some(CCursorRange::one(end)));
                TextEdit::store_state(ui.ctx(), id, state);
            }
        }

        let response = ui
            .horizontal(|ui| {
                ui.label(">");
                ui.add_sized(
                    [ui.available_width(), 22.0],
                    TextEdit::singleline(&mut self.input)
                        .id(id)
                        .hint_text("command — help")
                        .return_key(None),
                )
            })
            .inner;
        if response.has_focus() && consume_key(ui, Key::Enter) {
            return self.submit();
        }
        None
    }

    fn submit(&mut self) -> Option<String> {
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
