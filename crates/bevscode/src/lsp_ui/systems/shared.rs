//! Shared helpers used across LSP system features.

use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;

/// Queue LSP text edits on the editor, last in the document first, so each
/// range is still valid when it is applied.
pub(super) fn apply_text_edits(
    buffer: &InstancedText<RopeBuffer>,
    encoding: bevy_lsp::PositionEncoding,
    edits: Vec<TextEdit>,
    queue: &mut bevy_instanced_text_editor::CodeEditQueue,
) {
    let mut edits_sorted = edits;
    edits_sorted.sort_by(|a, b| {
        let a_pos = (a.range.start.line, a.range.start.character);
        let b_pos = (b.range.start.line, b.range.start.character);
        b_pos.cmp(&a_pos)
    });

    let rope = buffer.rope();
    for edit in edits_sorted {
        // Stale or out-of-range edits must be skipped, not clamped onto the last line.
        if edit.range.start.line as usize >= rope.len_lines() {
            continue;
        }
        let start_pos = bevy_lsp::lsp_position_to_rope_char(rope, edit.range.start, encoding).get();
        let end_pos = bevy_lsp::lsp_position_to_rope_char(rope, edit.range.end, encoding).get();

        queue.push(bevy_instanced_text_editor::CodeEdit::Replace {
            range: start_pos..end_pos,
            text: edit.new_text,
        });
    }
}
