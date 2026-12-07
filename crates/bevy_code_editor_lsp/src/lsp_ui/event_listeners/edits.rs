use bevy::prelude::*;
use bevy_instanced_text_editor::{OnEdit, RopeBuffer};
use bevy_lsp::{rope_byte_to_lsp_position, ByteOffset, LspServerCapabilities};
use lsp_types::{Range, TextDocumentContentChangeEvent};

use crate::settings::LspConfig;
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

use super::super::state::LspDidChangeBatcher;

/// Queue the edited document's changes into its [`LspDidChangeBatcher`] and
/// arm the debounce timer.
///
/// LSP applies a change list in order, each against the text the previous
/// one left, which is exactly how [`OnEdit::edits`] replays: positions are
/// taken from the text before each edit, rebuilt from the edits themselves.
pub fn listen_text_edit_events(
    trigger: On<OnEdit>,
    mut query: Query<
        (
            &InstancedText<RopeBuffer>,
            &LspServerCapabilities,
            &mut LspDidChangeBatcher,
            &LspConfig,
        ),
        With<CodeEditor>,
    >,
) {
    let event = trigger.event();
    let Ok((buffer, caps, mut batcher, settings)) = query.get_mut(event.entity) else {
        return;
    };
    let delay_ms = settings.did_change_delay_ms;
    if settings.full_document_sync {
        batcher.promote_full_document(delay_ms);
        return;
    }
    let enc = caps.position_encoding();
    let mut text = event.text_before(buffer.rope());
    for edit in &event.edits {
        let start = rope_byte_to_lsp_position(&text, ByteOffset(edit.start_byte), enc);
        let end = rope_byte_to_lsp_position(&text, ByteOffset(edit.old_end_byte), enc);
        batcher.queue_incremental(
            delay_ms,
            TextDocumentContentChangeEvent {
                range: Some(Range { start, end }),
                range_length: None,
                text: edit.inserted.clone(),
            },
        );
        text.remove(edit.start_char..edit.old_end_char);
        text.insert(edit.start_char, &edit.inserted);
    }
}
