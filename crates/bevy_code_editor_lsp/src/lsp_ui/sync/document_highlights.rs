use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::LspServerCapabilities;

use bevy_code_editor::highlights::{HighlightKind, RangeHighlight, RangeHighlights};
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

use super::super::state::LspDocumentHighlights;
use super::position_to_char;

type HighlightSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, LspDocumentHighlights>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Option<Ref<'static, LspServerCapabilities>>,
        &'static mut RangeHighlights,
    ),
    With<CodeEditor>,
>;

/// Fill each editor's [`RangeHighlights`] from its server's document
/// highlights when the server sends new ones; between answers, edits move
/// them ([`bevy_code_editor::char_offsets`]). Cleared while the editor has no server.
pub fn sync_document_highlights(mut editors: HighlightSyncQuery) {
    for (highlight_state, buffer, caps, mut highlights) in &mut editors {
        let Some(caps) = caps else {
            if !highlights.is_empty() {
                highlights.clear();
            }
            continue;
        };
        if !highlight_state.is_changed() && !caps.is_changed() {
            continue;
        }
        let rope = buffer.rope();
        let next: Vec<RangeHighlight> = highlight_state
            .highlights()
            .iter()
            .map(|h| {
                let start = position_to_char(rope, &caps, h.range.start);
                let end = position_to_char(rope, &caps, h.range.end).max(start);
                RangeHighlight {
                    range: start..end,
                    kind: match h.kind {
                        Some(lsp_types::DocumentHighlightKind::WRITE) => HighlightKind::Write,
                        Some(lsp_types::DocumentHighlightKind::READ) => HighlightKind::Read,
                        _ => HighlightKind::Text,
                    },
                }
            })
            .collect();
        if highlights.0 != next {
            highlights.0 = next;
        }
    }
}
