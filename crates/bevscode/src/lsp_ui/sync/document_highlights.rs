use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::components::{DocumentHighlightData, LspUiElement};
use super::super::state::LspDocumentHighlights;
use super::despawn_all;

/// Sync document highlights to marker entities.
///
/// Each entity carries a `DocumentHighlightData` describing *what* to
/// highlight (line + character range + read/write kind). The renderer
/// (in the host crate) composes the world rectangle from these fields
/// and the editor's `RowMetrics`, so this system doesn't need to re-run
/// on viewport or scroll changes — the renderer reads live state.
pub fn sync_document_highlights(
    mut commands: Commands,
    query: Query<Ref<LspDocumentHighlights>, With<CodeEditor>>,
    existing: Query<Entity, With<DocumentHighlightData>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok(highlight_state) = query.get(focused) else {
        return;
    };

    if !highlight_state.is_changed() {
        return;
    }

    despawn_all(&mut commands, existing.iter());

    if !highlight_state.visible || highlight_state.highlights.is_empty() {
        return;
    }

    for highlight in &highlight_state.highlights {
        let is_write = matches!(
            highlight.kind,
            Some(lsp_types::DocumentHighlightKind::WRITE),
        );

        let start_line = highlight.range.start.line;
        let end_line = highlight.range.end.line;

        if start_line == end_line {
            commands.spawn((
                DocumentHighlightData {
                    line: start_line,
                    start_character: highlight.range.start.character,
                    end_character: highlight.range.end.character,
                    is_write,
                },
                LspUiElement,
                Name::new("DocumentHighlight"),
            ));
        } else {
            for line in start_line..=end_line {
                let (start_char, end_char) = if line == start_line {
                    (highlight.range.start.character, u32::MAX)
                } else if line == end_line {
                    (0, highlight.range.end.character)
                } else {
                    (0, u32::MAX)
                };

                commands.spawn((
                    DocumentHighlightData {
                        line,
                        start_character: start_char,
                        end_character: end_char,
                        is_write,
                    },
                    LspUiElement,
                    Name::new("DocumentHighlight"),
                ));
            }
        }
    }
}
