//! Multi-cursor command observers — AddCursor{AtNextOccurrence,Above,Below},
//! ClearSecondaryCursors.

use crate::input::commands::{
    AddCursorAbove, AddCursorAtNextOccurrence, AddCursorBelow, ClearSecondaryCursors,
};
use crate::input::rope_search::add_cursor_at_next_occurrence;
use crate::types::*;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

type EditorView<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut CursorState,
        &'static crate::text_view::InstancedText<RopeBuffer>,
    ),
    With<CodeEditor>,
>;

type EditorViewWithSelection<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut CursorState,
        &'static crate::text_view::InstancedText<RopeBuffer>,
        &'static crate::settings::SelectionConfig,
    ),
    With<CodeEditor>,
>;

pub fn on_add_cursor_at_next_occurrence(
    trigger: On<AddCursorAtNextOccurrence>,
    mut q: EditorViewWithSelection,
    modal: super::ModalGuard,
) {
    if modal.blocks(trigger.event().entity) {
        return;
    }
    let Ok((mut sel, mut cursor, buffer, selection_cfg)) = q.get_mut(trigger.event().entity) else {
        return;
    };
    if selection_cfg.limit > 0 && sel.selections.iter().count() >= selection_cfg.limit as usize {
        return;
    }
    let _ = add_cursor_at_next_occurrence(
        &mut sel,
        &mut cursor,
        buffer,
        &selection_cfg.word_separators,
    );
}

pub fn on_add_cursor_above(
    trigger: On<AddCursorAbove>,
    mut q: EditorView,
    modal: super::ModalGuard,
) {
    if modal.blocks(trigger.event().entity) {
        return;
    }
    let Ok((mut sel, mut cursor, buffer)) = q.get_mut(trigger.event().entity) else {
        return;
    };
    add_cursor_above(&mut sel, &mut cursor, buffer);
}

pub fn on_add_cursor_below(
    trigger: On<AddCursorBelow>,
    mut q: EditorView,
    modal: super::ModalGuard,
) {
    if modal.blocks(trigger.event().entity) {
        return;
    }
    let Ok((mut sel, mut cursor, buffer)) = q.get_mut(trigger.event().entity) else {
        return;
    };
    add_cursor_below(&mut sel, &mut cursor, buffer);
}

pub fn on_clear_secondary_cursors(trigger: On<ClearSecondaryCursors>, mut q: EditorView) {
    let Ok((mut sel, mut cursor, _buffer)) = q.get_mut(trigger.event().entity) else {
        return;
    };
    if sel.has_multiple_selections() {
        sel.clear_secondary_selections(&mut cursor);
    }
}

/// Add a cursor on the line above the primary cursor.
fn add_cursor_above(
    sel: &mut SelectionState,
    cursor: &mut CursorState,
    buffer: &crate::text_view::InstancedText<RopeBuffer>,
) {
    let primary_pos = sel.selections.primary().head_offset().0;
    let line_idx = buffer.char_to_line(primary_pos);

    if line_idx == 0 {
        return;
    }

    let line_start = buffer.line_to_char(line_idx);
    let col_offset = primary_pos - line_start;

    let prev_line_start = buffer.line_to_char(line_idx - 1);
    let prev_line_len = buffer.line(line_idx - 1).len_chars().saturating_sub(1);
    let new_pos = prev_line_start + col_offset.min(prev_line_len);

    sel.add_selection_cursor_at(&**buffer, new_pos);
    sel.refresh_primary_cursor(cursor);
}

/// Add a cursor on the line below the primary cursor.
fn add_cursor_below(
    sel: &mut SelectionState,
    cursor: &mut CursorState,
    buffer: &crate::text_view::InstancedText<RopeBuffer>,
) {
    let primary_pos = sel.selections.primary().head_offset().0;
    let line_idx = buffer.char_to_line(primary_pos);

    if line_idx + 1 >= buffer.len_lines() {
        return;
    }

    let line_start = buffer.line_to_char(line_idx);
    let col_offset = primary_pos - line_start;

    let next_line_start = buffer.line_to_char(line_idx + 1);
    let next_line_len = buffer.line(line_idx + 1).len_chars().saturating_sub(1);
    let new_pos = next_line_start + col_offset.min(next_line_len);

    sel.add_selection_cursor_at(&**buffer, new_pos);
    sel.refresh_primary_cursor(cursor);
}
