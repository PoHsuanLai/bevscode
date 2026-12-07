//! Keeping the provider-agnostic models' char offsets on their text
//! through edits: [`crate::diagnostics::Diagnostics`],
//! [`crate::annotations::InlineAnnotations`] and
//! [`crate::highlights::RangeHighlights`] move with the text an edit
//! leaves in place, so they stay on it until their provider replaces them.

use std::ops::Range;

use bevy::prelude::*;
use bevy_instanced_text_editor::{map_char_offset, ByteEdit, OnEdit};

use crate::annotations::InlineAnnotations;
use crate::diagnostics::Diagnostics;
use crate::highlights::RangeHighlights;

/// Where char `offset` (a point between chars) is after `edit`: text
/// inserted at it goes after it; inside replaced text it moves to the
/// replacement's start.
pub fn shift_offset(offset: usize, edit: &ByteEdit) -> usize {
    map_char_offset(offset, edit, false)
}

/// Both ends of a range after `edit`. Text inserted exactly at either end
/// stays outside; a range whose text was replaced collapses to the
/// replacement's end.
pub fn shift_range(range: &Range<usize>, edit: &ByteEdit) -> Range<usize> {
    let start = map_char_offset(range.start, edit, true);
    let end = map_char_offset(range.end, edit, false);
    start..end.max(start)
}

/// Move every model's offsets through an editor's edits.
pub(crate) fn shift_models_on_edit(
    edit: On<OnEdit>,
    mut editors: Query<(
        Option<&mut Diagnostics>,
        Option<&mut InlineAnnotations>,
        Option<&mut RangeHighlights>,
    )>,
) {
    let Ok((diagnostics, annotations, highlights)) = editors.get_mut(edit.entity) else {
        return;
    };
    let edits = &edit.edits;
    if let Some(mut diagnostics) = diagnostics.filter(|d| !d.is_empty()) {
        for d in diagnostics.iter_mut() {
            for e in edits {
                d.range = shift_range(&d.range, e);
            }
        }
    }
    if let Some(mut annotations) = annotations.filter(|a| !a.is_empty()) {
        for a in annotations.iter_mut() {
            for e in edits {
                a.offset = shift_offset(a.offset, e);
            }
        }
    }
    if let Some(mut highlights) = highlights.filter(|h| !h.is_empty()) {
        for h in highlights.iter_mut() {
            for e in edits {
                h.range = shift_range(&h.range, e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An edit replacing chars `start..old_end` with `new_len` chars.
    fn edit(start: usize, old_end: usize, new_len: usize) -> ByteEdit {
        let point = bevy_instanced_text_editor::EditPoint::default();
        ByteEdit {
            start_byte: start,
            old_end_byte: old_end,
            new_end_byte: start + new_len,
            start_position: point,
            old_end_position: point,
            new_end_position: point,
            start_char: start,
            old_end_char: old_end,
            new_end_char: start + new_len,
            removed: String::new(),
            inserted: String::new(),
        }
    }

    #[test]
    fn offsets_before_stay_and_after_move() {
        let typed = edit(5, 5, 3);
        assert_eq!(shift_offset(2, &typed), 2);
        assert_eq!(shift_offset(5, &typed), 5, "an insertion at it goes after");
        assert_eq!(shift_offset(9, &typed), 12);
        let deleted = edit(5, 8, 0);
        assert_eq!(shift_offset(6, &deleted), 5, "inside a deletion: its start");
        assert_eq!(shift_offset(10, &deleted), 7);
    }

    #[test]
    fn a_range_keeps_its_text_and_does_not_swallow_typing_at_its_end() {
        assert_eq!(shift_range(&(4..7), &edit(7, 7, 2)), 4..7);
        assert_eq!(
            shift_range(&(4..7), &edit(5, 5, 2)),
            4..9,
            "typing inside grows it"
        );
        assert_eq!(shift_range(&(4..7), &edit(0, 0, 2)), 6..9);
        assert_eq!(
            shift_range(&(4..7), &edit(4, 4, 2)),
            6..9,
            "typing at its start"
        );
        assert_eq!(shift_range(&(4..7), &edit(3, 8, 0)), 3..3);
    }
}
