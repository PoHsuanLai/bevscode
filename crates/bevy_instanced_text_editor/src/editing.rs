//! Direct edits on [`EditHistoryState`]: for systems that change the text
//! themselves instead of queueing a command.
//!
//! The text change is journaled by [`RopeBuffer`] and reaches consumers
//! through [`OnEdit`](crate::OnEdit) like any other edit; these methods add
//! the undo record.

use bevy_instanced_text::{
    AnchorBias, AnchorId, CharAnchor, InstancedText, SelectionCollection, SelectionState,
};
use ropey::Rope;

use crate::history::{EditKind, EditOperation};
use crate::text::{ByteEdit, RopeBuffer};
use crate::text_state::EditHistoryState;

#[derive(Clone, Debug)]
pub struct EditOutcome {
    pub start: usize,
    pub new_cursor_pos: usize,
}

/// The undo record for one journaled edit.
pub(crate) fn operation_of(
    e: &ByteEdit,
    kind: EditKind,
    before: usize,
    after: usize,
) -> EditOperation {
    EditOperation {
        removed_text: e.removed.clone(),
        inserted_text: e.inserted.clone(),
        position: e.start_char,
        cursor_before: before,
        cursor_after: after,
        kind,
    }
}

impl EditHistoryState {
    /// Replace `[start_char..end_char]` with `text`, recording it in the undo
    /// history unless `record_history` is `false`.
    pub fn replace_range(
        &mut self,
        buffer: &mut InstancedText<RopeBuffer>,
        start_char: usize,
        end_char: usize,
        text: &str,
        kind: EditKind,
        record_history: bool,
    ) -> EditOutcome {
        let len = buffer.len_chars();
        let start = start_char.min(len);
        let end = end_char.min(len).max(start);
        let journaled = buffer.journal().len();
        let new_cursor_pos = buffer.replace(start..end, text);
        self.sync_anchors(buffer);
        if record_history {
            if let Some(e) = buffer.journal().get(journaled) {
                self.history
                    .record(operation_of(e, kind, start, new_cursor_pos));
            }
        }
        EditOutcome {
            start,
            new_cursor_pos,
        }
    }

    /// Undo the last step; the selection collapses to where it began.
    pub fn undo(
        &mut self,
        sel: &mut SelectionState,
        buffer: &mut InstancedText<RopeBuffer>,
    ) -> bool {
        let Some(transaction) = self.history.pop_undo() else {
            return false;
        };
        for op in transaction.operations.iter().rev() {
            let end = op.position + op.inserted_text.chars().count();
            buffer.replace(op.position..end, &op.removed_text);
        }
        self.sync_anchors(buffer);
        if let Some(first) = transaction.operations.first() {
            sel.selections = SelectionCollection::with_cursor(first.cursor_before);
        }
        self.history.push_redo(transaction);
        true
    }

    /// Redo the last undone step; the selection collapses to where it ended.
    pub fn redo(
        &mut self,
        sel: &mut SelectionState,
        buffer: &mut InstancedText<RopeBuffer>,
    ) -> bool {
        let Some(transaction) = self.history.pop_redo() else {
            return false;
        };
        for op in &transaction.operations {
            let end = op.position + op.removed_text.chars().count();
            buffer.replace(op.position..end, &op.inserted_text);
        }
        self.sync_anchors(buffer);
        if let Some(last) = transaction.operations.last() {
            sel.selections = SelectionCollection::with_cursor(last.cursor_after);
        }
        self.history.push_undo(transaction);
        true
    }

    pub fn create_anchor(&mut self, rope: &Rope, offset: usize, bias: AnchorBias) -> CharAnchor {
        let offset = offset.min(rope.len_chars());
        self.anchors.anchor_at(offset, bias)
    }

    pub fn anchor_at(&mut self, rope: &Rope, offset: usize) -> CharAnchor {
        self.create_anchor(rope, offset, AnchorBias::Left)
    }

    pub fn resolve_anchor(&self, rope: &Rope, anchor: &CharAnchor) -> usize {
        self.anchors.resolve(anchor).0.min(rope.len_chars())
    }

    pub fn apply_anchor_edits(&mut self) {
        self.anchors.apply_pending_edits();
    }

    pub fn remove_anchor(&mut self, id: AnchorId) -> Option<CharAnchor> {
        self.anchors.remove(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_round_trip_and_are_journaled() {
        let mut buffer = InstancedText::new(RopeBuffer::new("hello\n"));
        let mut sel = SelectionState::default();
        let mut hist = EditHistoryState::default();
        hist.replace_range(&mut buffer, 5, 5, " world", EditKind::Other, true);
        assert_eq!(buffer.rope().to_string(), "hello world\n");

        assert!(hist.undo(&mut sel, &mut buffer));
        assert_eq!(buffer.rope().to_string(), "hello\n");
        assert_eq!(sel.selections.primary().head_offset().0, 5);

        assert!(hist.redo(&mut sel, &mut buffer));
        assert_eq!(buffer.rope().to_string(), "hello world\n");
        assert_eq!(sel.selections.primary().head_offset().0, 11);

        // Insert, its undo and its redo are all reported.
        assert_eq!(buffer.journal().len(), 3);
    }
}
