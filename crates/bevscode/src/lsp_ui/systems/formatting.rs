//! Formatting: apply formatting responses to the buffer.

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::shared::apply_text_edits;
use bevy_lsp::{LspFormattingResponse, LspServerCapabilities, PositionEncoding};

pub fn on_lsp_format(
    trigger: On<LspFormattingResponse>,
    q: Query<(&InstancedText<RopeBuffer>, Option<&LspServerCapabilities>), With<CodeEditor>>,
    mut replace_writer: MessageWriter<bevy_instanced_text_editor::ReplaceRangeRequested>,
) {
    let ev = trigger.event();
    let Ok((buffer, capabilities)) = q.get(ev.entity) else {
        return;
    };
    let encoding = capabilities
        .map(LspServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);
    trace!("[LSP] Formatting: {} edit(s)", ev.edits.len());
    apply_text_edits(
        ev.entity,
        buffer,
        encoding,
        ev.edits.clone(),
        &mut replace_writer,
    );
}
