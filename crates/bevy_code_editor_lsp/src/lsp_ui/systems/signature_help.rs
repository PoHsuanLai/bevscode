//! Signature help: answers into the popup state.

use bevy::prelude::*;

use bevy_code_editor::types::CodeEditor;

use super::super::state::{LspSignatureHelpPopup, SignatureLifecycle};
use bevy_lsp::LspSignatureHelpResponse;

pub fn on_lsp_signature_help(
    trigger: On<LspSignatureHelpResponse>,
    mut query: Query<(&mut LspSignatureHelpPopup, &mut SignatureLifecycle), With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((mut signature_state, mut signature_lifecycle)) = query.get_mut(ev.entity) else {
        return;
    };
    #[cfg(debug_assertions)]
    debug!(
        "[LSP] SignatureHelp(id={}): {} signature(s)",
        ev.id,
        ev.signatures.len()
    );
    if !signature_lifecycle.accept_response(ev.id) {
        return;
    }
    if ev.signatures.is_empty() {
        // Out of the call: the server has nothing to show.
        signature_state.dismiss();
        signature_lifecycle.dismiss();
        return;
    }
    signature_state.signatures = ev.signatures.clone();
    signature_state.active_signature = ev.active_signature.unwrap_or(0) as usize;
    signature_state.active_parameter = ev.active_parameter.unwrap_or(0) as usize;
}
