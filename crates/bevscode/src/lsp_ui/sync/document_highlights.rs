use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{lsp_position_to_rope_byte, LspServerCapabilities};

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::components::DocumentHighlightData;
use super::super::state::LspDocumentHighlights;
use super::despawn_all;

type HighlightSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspDocumentHighlights>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, LspServerCapabilities>,
    ),
    With<CodeEditor>,
>;

/// Sync per-editor document highlights to UTF-8 line-byte [`DocumentHighlightData`] entities.
pub fn sync_document_highlights(
    mut commands: Commands,
    query: HighlightSyncQuery,
    existing: Query<(Entity, &DocumentHighlightData)>,
) {
    for (editor, highlight_state, buffer, caps) in &query {
        if !highlight_state.is_changed() && !buffer.is_changed() && !caps.is_changed() {
            continue;
        }

        let stale = existing
            .iter()
            .filter(|(_, h)| h.editor == editor)
            .map(|(e, _)| e);
        despawn_all(&mut commands, stale);

        let highlights = highlight_state.highlights();
        if highlights.is_empty() {
            continue;
        }

        let rope = buffer.rope();
        let enc = caps.position_encoding();
        let line_count = rope.len_lines();

        for highlight in highlights {
            let is_write = matches!(
                highlight.kind,
                Some(lsp_types::DocumentHighlightKind::WRITE),
            );

            let start_line = highlight.range.start.line;
            let end_line = highlight.range.end.line;

            let start_byte_abs =
                lsp_position_to_rope_byte(rope, highlight.range.start, enc).get();
            let end_byte_abs = lsp_position_to_rope_byte(rope, highlight.range.end, enc).get();

            if start_line == end_line {
                let Some(line_idx) = usize::try_from(start_line).ok().filter(|&l| l < line_count)
                else {
                    continue;
                };
                let line_start = rope.line_to_byte(line_idx);
                let start_byte = start_byte_abs.saturating_sub(line_start);
                let end_byte = end_byte_abs.saturating_sub(line_start);
                commands.spawn((
                    DocumentHighlightData {
                        editor,
                        line: start_line,
                        start_byte,
                        end_byte: Some(end_byte),
                        is_write,
                    },
                    Name::new("DocumentHighlight"),
                ));
            } else {
                for line in start_line..=end_line {
                    let Some(line_idx) = usize::try_from(line).ok().filter(|&l| l < line_count)
                    else {
                        continue;
                    };
                    let line_start = rope.line_to_byte(line_idx);
                    let (start_byte, end_byte) = if line == start_line {
                        (start_byte_abs.saturating_sub(line_start), None)
                    } else if line == end_line {
                        (0, Some(end_byte_abs.saturating_sub(line_start)))
                    } else {
                        (0, None)
                    };

                    commands.spawn((
                        DocumentHighlightData {
                            editor,
                            line,
                            start_byte,
                            end_byte,
                            is_write,
                        },
                        Name::new("DocumentHighlight"),
                    ));
                }
            }
        }
    }
}
