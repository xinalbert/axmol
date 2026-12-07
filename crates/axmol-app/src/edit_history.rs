use std::collections::VecDeque;

const EDIT_LIMIT: usize = 32;
const BYTE_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) enum HistoryAction {
    Undo,
    Redo,
}

impl HistoryAction {
    pub(super) fn command(self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    pub(super) fn opposite(self) -> Self {
        match self {
            Self::Undo => Self::Redo,
            Self::Redo => Self::Undo,
        }
    }
}

pub(super) trait PatchSize {
    fn bytes(&self) -> usize;
}

pub(super) struct HistoryEntry<P> {
    pub order: u64,
    pub patch: P,
}

pub(super) struct EditHistory<P> {
    undo: VecDeque<HistoryEntry<P>>,
    redo: VecDeque<HistoryEntry<P>>,
    bytes: usize,
}

impl<P> Default for EditHistory<P> {
    fn default() -> Self {
        Self {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            bytes: 0,
        }
    }
}

impl<P: PatchSize> EditHistory<P> {
    pub(super) fn retained_bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    pub(super) fn latest(&self, action: HistoryAction) -> Option<u64> {
        match action {
            HistoryAction::Undo => &self.undo,
            HistoryAction::Redo => &self.redo,
        }
        .back()
        .map(|entry| entry.order)
    }

    pub(super) fn clear_redo(&mut self) {
        self.bytes -= self
            .redo
            .drain(..)
            .map(|entry| entry.patch.bytes())
            .sum::<usize>();
    }

    pub(super) fn record(&mut self, order: u64, patch: P) -> bool {
        self.clear_redo();
        self.push(HistoryAction::Undo, HistoryEntry { order, patch })
    }

    pub(super) fn push(&mut self, action: HistoryAction, entry: HistoryEntry<P>) -> bool {
        let bytes = entry.patch.bytes();
        if bytes > BYTE_LIMIT {
            *self = Self::default();
            return false;
        }
        while self.undo.len() + self.redo.len() >= EDIT_LIMIT || self.bytes + bytes > BYTE_LIMIT {
            let oldest = self.undo.pop_front().or_else(|| self.redo.pop_front());
            if let Some(oldest) = oldest {
                self.bytes -= oldest.patch.bytes();
            }
        }
        self.bytes += bytes;
        self.stack_mut(action).push_back(entry);
        true
    }

    pub(super) fn pop(&mut self, action: HistoryAction) -> Option<HistoryEntry<P>> {
        let entry = self.stack_mut(action).pop_back()?;
        self.bytes -= entry.patch.bytes();
        Some(entry)
    }

    fn stack_mut(&mut self, action: HistoryAction) -> &mut VecDeque<HistoryEntry<P>> {
        match action {
            HistoryAction::Undo => &mut self.undo,
            HistoryAction::Redo => &mut self.redo,
        }
    }
}

impl crate::AxmolApp {
    pub(super) fn next_edit_order(&mut self) -> u64 {
        self.edit_order = self.edit_order.saturating_add(1);
        self.edit_order
    }

    pub(super) fn record_edit_order(&mut self) -> u64 {
        self.history.clear_redo();
        self.scene_history.clear_redo();
        for object in &mut self.other_objects {
            object.history.clear_redo();
        }
        self.next_edit_order()
    }
}
