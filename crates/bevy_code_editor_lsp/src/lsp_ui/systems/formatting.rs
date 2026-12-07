//! Formatting: apply formatting responses to the buffer.

use bevy::prelude::*;
use bevy_lsp::LspFormattingResponse;

use crate::lsp_ui::workspace_edit::WorkspaceEdits;

pub fn on_lsp_format(trigger: On<LspFormattingResponse>, mut edits: WorkspaceEdits) {
    let ev = trigger.event();
    trace!("[LSP] Formatting: {} edit(s)", ev.edits.len());
    if let Err(err) = edits.apply_text_edits(ev.entity, &ev.edits) {
        warn!("bevy_code_editor: formatting not applied: {err}");
    }
}
