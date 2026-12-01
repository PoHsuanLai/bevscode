//! Shared helpers used across LSP system features.

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;

/// Apply text edits by emitting `ReplaceRangeRequested` events. The editor's
/// handler routes each through `replace_range`, keeping history, anchors,
/// and `OnEdit` consistent.
pub(super) fn apply_text_edits(
    entity: Entity,
    buffer: &InstancedText<RopeBuffer>,
    encoding: bevy_lsp::PositionEncoding,
    edits: Vec<TextEdit>,
    writer: &mut MessageWriter<bevy_instanced_text_editor::ReplaceRangeRequested>,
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
        let start_pos = bevy_lsp::lsp_position_to_rope_char(rope, edit.range.start, encoding);
        let end_pos = bevy_lsp::lsp_position_to_rope_char(rope, edit.range.end, encoding);

        writer.write(bevy_instanced_text_editor::ReplaceRangeRequested {
            entity,
            start: start_pos,
            end: end_pos,
            text: edit.new_text,
            kind: bevy_instanced_text_editor::EditKind::Other,
            record_history: true,
        });
    }
}
