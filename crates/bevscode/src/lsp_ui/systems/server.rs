//! Server lifecycle: initialize, init-failed, request-failed, shutdown-ack, and crash handling.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::completion::LspCompletionPopup;
use super::super::state::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, LspCodeActionsPopup,
    LspDebounceTimers, LspDocumentHighlights, LspHoverPopup, LspInlayHints, LspRenamePopup,
    LspSignatureHelpPopup, RenameLifecycle, SignatureLifecycle,
};
use bevy_lsp::{
    LspAttachedDocuments, LspRequestFailed, LspServerCrashed, LspServerInitFailed,
    LspServerInitialized, LspShutdownAck,
};

#[derive(QueryData)]
#[query_data(mutable)]
pub struct CrashedServerRow {
    completion_state: &'static mut LspCompletionPopup,
    hover_state: &'static mut LspHoverPopup,
    sig_state: &'static mut LspSignatureHelpPopup,
    action_state: &'static mut LspCodeActionsPopup,
    highlight_state: &'static mut LspDocumentHighlights,
    rename_state: &'static mut LspRenamePopup,
    inlay_hints: &'static mut LspInlayHints,
    debounce: &'static mut LspDebounceTimers,
    completion_lc: &'static mut CompletionLifecycle,
    hover_lc: &'static mut HoverLifecycle,
    sig_lc: &'static mut SignatureLifecycle,
    action_lc: &'static mut CodeActionsLifecycle,
    rename_lc: &'static mut RenameLifecycle,
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct FailedRequestRow {
    completion_state: &'static mut LspCompletionPopup,
    highlight_state: &'static mut LspDocumentHighlights,
    inlay_hints: &'static mut LspInlayHints,
    rename_state: &'static mut LspRenamePopup,
    completion_lc: &'static mut CompletionLifecycle,
    hover_lc: &'static mut HoverLifecycle,
    sig_lc: &'static mut SignatureLifecycle,
    action_lc: &'static mut CodeActionsLifecycle,
    rename_lc: &'static mut RenameLifecycle,
}

/// Logs when the language server finishes `initialize`. Service-to-editor
/// [`bevy_lsp::ServerCapabilities`] synchronization runs via
/// `sync_capabilities_from_service`.
pub fn on_lsp_initialized(trigger: On<LspServerInitialized>) {
    let ev = trigger.event();
    #[cfg(debug_assertions)]
    debug!("[LSP] Server initialized for {}", ev.entity);
}

pub fn on_lsp_init_failed(trigger: On<LspServerInitFailed>) {
    let ev = trigger.event();
    warn!(
        "[LSP] Server initialization failed for {}: {}",
        ev.entity, ev.message
    );
}

pub fn on_lsp_request_failed(
    trigger: On<LspRequestFailed>,
    mut q: Query<FailedRequestRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    debug!(
        "[LSP] Request {} (id={}) failed on {}: {}",
        ev.method, ev.id, ev.entity, ev.message
    );
    let Ok(mut row) = q.get_mut(ev.entity) else {
        return;
    };
    match ev.method {
        "textDocument/documentHighlight" => {
            row.highlight_state.in_flight_position = None;
        }
        "textDocument/inlayHint" => {
            row.inlay_hints.cached_range = None;
            row.inlay_hints.needs_refresh = true;
        }
        "completionItem/resolve" => {
            if row
                .completion_state
                .pending_resolve
                .as_ref()
                .is_some_and(|(_, pending_id)| *pending_id == ev.id)
            {
                row.completion_state.pending_resolve = None;
            }
        }
        "textDocument/completion" => row.completion_lc.fail_request(ev.id),
        "textDocument/hover" => row.hover_lc.fail_request(ev.id),
        "textDocument/signatureHelp" => row.sig_lc.fail_request(ev.id),
        "textDocument/codeAction" => row.action_lc.fail_request(ev.id),
        "textDocument/prepareRename" | "textDocument/rename" => {
            row.rename_lc.fail_request(ev.id);
            row.rename_state.reset();
        }
        _ => {}
    }
}

pub fn on_lsp_shutdown_ack(_trigger: On<LspShutdownAck>) {
    debug!("[LSP] ShutdownAck received");
}

pub fn on_lsp_server_crashed(
    trigger: On<LspServerCrashed>,
    attached_q: Query<&LspAttachedDocuments>,
    mut q: Query<CrashedServerRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    warn!("[LSP] server reported crashed / channel closed");

    let mut targets = Vec::new();
    if let Ok(attached) = attached_q.get(ev.entity) {
        targets.extend(attached.iter());
    }
    targets.push(ev.entity);

    for target in targets {
        let Ok(mut row) = q.get_mut(target) else {
            continue;
        };
        row.completion_state.dismiss();
        row.completion_lc.dismiss();
        row.hover_state.dismiss();
        row.hover_lc.dismiss();
        row.sig_state.dismiss();
        row.sig_lc.dismiss();
        row.action_state.dismiss();
        row.action_lc.dismiss();
        row.highlight_state.reset();
        row.rename_state.dismiss();
        row.rename_lc.dismiss();
        row.inlay_hints.cached_range = None;
        row.inlay_hints.needs_refresh = true;
        row.debounce.pending_completion = None;
        row.debounce.pending_hover = None;
    }
}
