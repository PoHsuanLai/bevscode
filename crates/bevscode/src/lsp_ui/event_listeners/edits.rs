use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{rope_byte_to_lsp_position, ByteOffset, LspServerCapabilities};
use lsp_types::{Range, TextDocumentContentChangeEvent};

use crate::settings::LspConfig;
use crate::text_view::InstancedText;
use crate::types::events::TextEdited;
use crate::types::CodeEditor;

use super::super::state::LspDidChangeBatcher;

/// Queue text edits into [`LspDidChangeBatcher`] and arm its debounce timer.
pub fn listen_text_edit_events(
    mut events: MessageReader<TextEdited>,
    mut query: Query<
        (
            &InstancedText<RopeBuffer>,
            &LspServerCapabilities,
            &mut LspDidChangeBatcher,
            &LspConfig,
        ),
        With<CodeEditor>,
    >,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((buffer, caps, mut batcher, settings)) = query.get_mut(focused) else {
        return;
    };

    let enc = caps.position_encoding();
    let delay_ms = settings.did_change_delay_ms;

    for event in events.read() {
        if settings.full_document_sync {
            batcher.promote_full_document(delay_ms);
            continue;
        }
        let Some(pre) = event.pre_edit_rope.as_ref() else {
            batcher.promote_full_document(delay_ms);
            continue;
        };
        let delta = &event.delta;
        let start = rope_byte_to_lsp_position(pre, ByteOffset(delta.start_byte), enc);
        let end = rope_byte_to_lsp_position(pre, ByteOffset(delta.old_end_byte), enc);
        let new_text = if delta.start_byte == delta.new_end_byte {
            String::new()
        } else {
            let new_start_char = buffer.byte_to_char(delta.start_byte);
            let new_end_char = buffer.byte_to_char(delta.new_end_byte);
            buffer
                .rope()
                .slice(new_start_char..new_end_char)
                .chars()
                .collect()
        };
        batcher.queue_incremental(
            delay_ms,
            TextDocumentContentChangeEvent {
                range: Some(Range { start, end }),
                range_length: None,
                text: new_text,
            },
        );
    }
}
