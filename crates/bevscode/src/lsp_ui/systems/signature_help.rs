//! Signature help: handle responses and helper to request signature help.

use bevy::prelude::*;
use lsp_types::*;

use crate::types::CodeEditor;

use super::super::state::{LspSignatureHelpPopup, SignatureLifecycle};
use bevy_lsp::{LspMessage, LspRequest, LspSignatureHelpResponse, ServerCapabilities};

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
    signature_state.signatures = ev.signatures.clone();
    signature_state.active_signature = ev.active_signature.unwrap_or(0) as usize;
    signature_state.active_parameter = ev.active_parameter.unwrap_or(0) as usize;
    signature_state.visible = !signature_state.signatures.is_empty();
}

/// Helper to send signature help request. The id-bump lives on
/// [`SignatureLifecycle`] so the response handler can drop stale results.
pub fn request_signature_help(
    entity: Entity,
    service_ref: Option<&bevy_lsp::LspServiceRef>,
    capabilities: &ServerCapabilities,
    uri: &Url,
    position: Position,
    signature_lifecycle: &mut SignatureLifecycle,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    if capabilities.supports_signature_help() {
        let id = signature_lifecycle.new_request();
        lsp_requests.write(LspRequest::routed(
            entity,
            service_ref,
            LspMessage::SignatureHelp {
                uri: uri.clone(),
                position,
                id,
            },
        ));
    }
}
