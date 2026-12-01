//! Server lifecycle: initialize, init-failed, request-failed, shutdown-ack, and crash handling.

use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::completion::LspCompletionPopup;
use super::super::state::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, LspCodeActionsPopup,
    LspDocumentHighlights, LspHoverPopup, LspRenamePopup, LspSignatureHelpPopup, RenameLifecycle,
    SignatureLifecycle,
};
use bevy_lsp::{
    LspRequestFailed, LspServerCrashed, LspServerInitFailed, LspServerInitialized, LspShutdownAck,
    ServerCapabilities,
};

type LspServerCrashedQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut LspCompletionPopup,
        &'static mut LspHoverPopup,
        &'static mut LspSignatureHelpPopup,
        &'static mut LspCodeActionsPopup,
        &'static mut LspDocumentHighlights,
        &'static mut LspRenamePopup,
        &'static mut CompletionLifecycle,
        &'static mut HoverLifecycle,
        &'static mut SignatureLifecycle,
        &'static mut CodeActionsLifecycle,
        &'static mut RenameLifecycle,
    ),
    With<CodeEditor>,
>;

/// Records server capabilities on the editor when the server finishes
/// `initialize`. `LspClient.initialized` is already flipped by `bevy_lsp`'s
/// drain.
pub fn on_lsp_initialized(
    trigger: On<LspServerInitialized>,
    mut q: Query<&mut ServerCapabilities, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(mut capabilities) = q.get_mut(ev.entity) else {
        return;
    };
    capabilities.set(ev.capabilities.clone());
    #[cfg(debug_assertions)]
    debug!("[LSP] Server initialized");
}

pub fn on_lsp_init_failed(trigger: On<LspServerInitFailed>) {
    let ev = trigger.event();
    warn!(
        "[LSP] Server initialization failed for {}: {}",
        ev.entity, ev.message
    );
}

pub fn on_lsp_request_failed(trigger: On<LspRequestFailed>) {
    let ev = trigger.event();
    debug!(
        "[LSP] Request {} (id={}) failed on {}: {}",
        ev.method, ev.id, ev.entity, ev.message
    );
}

pub fn on_lsp_shutdown_ack(_trigger: On<LspShutdownAck>) {
    debug!("[LSP] ShutdownAck received");
}

pub fn on_lsp_server_crashed(
    trigger: On<LspServerCrashed>,
    mut q: LspServerCrashedQuery,
) {
    let ev = trigger.event();
    let Ok((
        mut completion_state,
        mut hover_state,
        mut sig_state,
        mut action_state,
        mut highlight_state,
        mut rename_state,
        mut completion_lc,
        mut hover_lc,
        mut sig_lc,
        mut action_lc,
        mut rename_lc,
    )) = q.get_mut(ev.entity)
    else {
        return;
    };
    warn!("[LSP] server reported crashed / channel closed");
    completion_state.dismiss();
    completion_lc.dismiss();
    hover_state.reset();
    hover_lc.dismiss();
    sig_state.dismiss();
    sig_lc.dismiss();
    action_state.dismiss();
    action_lc.dismiss();
    highlight_state.reset();
    rename_state.reset();
    rename_lc.dismiss();
}
