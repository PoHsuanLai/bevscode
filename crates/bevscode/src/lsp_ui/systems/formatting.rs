//! Formatting: apply formatting responses to the buffer.

use bevy::prelude::*;
use bevy_instanced_text_editor::{CodeEditQueue, RopeBuffer};

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::shared::apply_text_edits;
use bevy_lsp::{LspFormattingResponse, LspServerCapabilities, PositionEncoding};

type FormatTarget = (
    &'static InstancedText<RopeBuffer>,
    Option<&'static LspServerCapabilities>,
    &'static mut CodeEditQueue,
);

pub fn on_lsp_format(
    trigger: On<LspFormattingResponse>,
    mut q: Query<FormatTarget, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((buffer, capabilities, mut queue)) = q.get_mut(ev.entity) else {
        return;
    };
    let encoding = capabilities
        .map(LspServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);
    trace!("[LSP] Formatting: {} edit(s)", ev.edits.len());
    apply_text_edits(buffer, encoding, ev.edits.clone(), &mut queue);
}
