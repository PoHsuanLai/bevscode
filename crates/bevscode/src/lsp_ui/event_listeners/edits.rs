use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{rope_byte_to_lsp_position, ServerCapabilities};
use lsp_types::{Range, TextDocumentContentChangeEvent};

use crate::settings::LspConfig;
use crate::text_view::InstancedText;
use crate::types::events::TextEdited;
use crate::types::CodeEditor;

use super::super::state::LspDidChangeBatcher;

/// Queue text edits into the [`LspDidChangeBatcher`] and arm its debounce
/// timer. The batched flush happens in
/// [`super::super::systems::sync_lsp_document`] when the timer expires.
///
/// Builds incremental [`TextDocumentContentChangeEvent`]s when each edit
/// carries a pre-edit rope snapshot (the editor entity has
/// [`bevy_instanced_text_editor::SnapshotPreEdit`]); otherwise the next flush
/// promotes to a full-document sync. The spec guarantees full-doc is
/// always valid, and `LspConfig::full_document_sync` forces this path
/// for recovery.
pub fn listen_text_edit_events(
    mut events: MessageReader<TextEdited>,
    mut query: Query<
        (
            &InstancedText<RopeBuffer>,
            &ServerCapabilities,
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
    let mut queued_any = false;
    for event in events.read() {
        queued_any = true;
        if settings.full_document_sync || event.pre_edit_rope.is_none() {
            batcher.force_full_doc = true;
            continue;
        }
        let pre = event.pre_edit_rope.as_ref().expect("checked above");
        let delta = &event.delta;
        let start = rope_byte_to_lsp_position(pre, delta.start_byte, enc);
        let end = rope_byte_to_lsp_position(pre, delta.old_end_byte, enc);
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
        batcher.pending.push(TextDocumentContentChangeEvent {
            range: Some(Range { start, end }),
            range_length: None,
            text: new_text,
        });
    }

    if queued_any {
        let duration = std::time::Duration::from_millis(settings.did_change_delay_ms);
        if batcher.timer.duration() != duration {
            batcher.timer.set_duration(duration);
        }
        batcher.timer.reset();
    }
}
