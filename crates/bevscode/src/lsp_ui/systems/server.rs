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
    signature_state: &'static mut LspSignatureHelpPopup,
    action_state: &'static mut LspCodeActionsPopup,
    highlight_state: &'static mut LspDocumentHighlights,
    rename_state: &'static mut LspRenamePopup,
    inlay_hints: &'static mut LspInlayHints,
    debounce: &'static mut LspDebounceTimers,
    completion_lifecycle: &'static mut CompletionLifecycle,
    hover_lifecycle: &'static mut HoverLifecycle,
    signature_lifecycle: &'static mut SignatureLifecycle,
    actions_lifecycle: &'static mut CodeActionsLifecycle,
    rename_lifecycle: &'static mut RenameLifecycle,
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct FailedRequestRow {
    completion_state: &'static mut LspCompletionPopup,
    highlight_state: &'static mut LspDocumentHighlights,
    inlay_hints: &'static mut LspInlayHints,
    rename_state: &'static mut LspRenamePopup,
    completion_lifecycle: &'static mut CompletionLifecycle,
    hover_lifecycle: &'static mut HoverLifecycle,
    signature_lifecycle: &'static mut SignatureLifecycle,
    actions_lifecycle: &'static mut CodeActionsLifecycle,
    rename_lifecycle: &'static mut RenameLifecycle,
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
    mut query: Query<FailedRequestRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    debug!(
        "[LSP] Request {} (id={}) failed on {}: {}",
        ev.method, ev.id, ev.entity, ev.message
    );
    let Ok(mut row) = query.get_mut(ev.entity) else {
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
        "textDocument/completion" => row.completion_lifecycle.fail_request(ev.id),
        "textDocument/hover" => row.hover_lifecycle.fail_request(ev.id),
        "textDocument/signatureHelp" => row.signature_lifecycle.fail_request(ev.id),
        "textDocument/codeAction" => row.actions_lifecycle.fail_request(ev.id),
        "textDocument/prepareRename" | "textDocument/rename" => {
            // Rename is a single-flight modal flow whose ids come from several allocators,
            // so any failure closes it rather than relying on an id match.
            row.rename_lifecycle.dismiss();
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
    attached_query: Query<&LspAttachedDocuments>,
    mut query: Query<CrashedServerRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    warn!("[LSP] server reported crashed / channel closed");

    let mut targets = Vec::new();
    if let Ok(attached) = attached_query.get(ev.entity) {
        targets.extend(attached.iter());
    }
    targets.push(ev.entity);

    for target in targets {
        let Ok(mut row) = query.get_mut(target) else {
            continue;
        };
        row.completion_state.dismiss();
        row.completion_lifecycle.dismiss();
        row.hover_state.dismiss();
        row.hover_lifecycle.dismiss();
        row.signature_state.dismiss();
        row.signature_lifecycle.dismiss();
        row.action_state.dismiss();
        row.actions_lifecycle.dismiss();
        row.highlight_state.reset();
        row.rename_state.dismiss();
        row.rename_lifecycle.dismiss();
        row.inlay_hints.cached_range = None;
        row.inlay_hints.needs_refresh = true;
        row.debounce.pending_completion = None;
        row.debounce.pending_hover = None;
    }
}
