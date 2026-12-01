//! Server lifecycle: initialize, init-failed, request-failed, shutdown, and crash handling.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::completion::{CompletionResolveState, LspCompletionPopup};
use super::super::state::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, LspCodeActionsPopup,
    LspDebounceTimers, LspDocumentHighlights, LspHoverPopup, LspInlayHints, LspRenamePopup,
    LspSignatureHelpPopup, RenameLifecycle, SignatureLifecycle,
};
use super::diagnostics::DiagnosticMarker;
use bevy_lsp::{
    LspAttachedDocuments, LspMethod, LspRequestFailed, LspServerCrashed, LspServerInitFailed,
    LspServerInitialized, LspServerShutdown,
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
    hover_state: &'static mut LspHoverPopup,
    signature_state: &'static mut LspSignatureHelpPopup,
    action_state: &'static mut LspCodeActionsPopup,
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
/// [`bevy_lsp::LspServerCapabilities`] synchronization runs via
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
        ev.entity, ev.error
    );
}

pub fn on_lsp_request_failed(
    trigger: On<LspRequestFailed>,
    mut query: Query<FailedRequestRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    debug!(
        "[LSP] Request {} (id={}) failed on {}: {}",
        ev.method, ev.id, ev.entity, ev.error
    );
    let Ok(mut row) = query.get_mut(ev.entity) else {
        return;
    };
    match ev.method {
        LspMethod::DocumentHighlight => {
            if matches!(
                *row.highlight_state,
                LspDocumentHighlights::InFlight { request_id, .. } if request_id == ev.id
            ) {
                row.highlight_state.reset();
            }
        }
        LspMethod::InlayHint => {
            row.inlay_hints.fail_request(ev.id);
        }
        LspMethod::ResolveCompletionItem => {
            if matches!(
                &row.completion_state.resolve_state,
                CompletionResolveState::InFlight { request_id, .. } if *request_id == ev.id
            ) {
                row.completion_state.resolve_state = CompletionResolveState::Idle;
            }
        }
        LspMethod::Completion if row.completion_lifecycle.fail_request(ev.id) => {
            row.completion_state.dismiss();
        }
        LspMethod::Hover if row.hover_lifecycle.fail_request(ev.id) => {
            row.hover_state.dismiss();
        }
        LspMethod::SignatureHelp if row.signature_lifecycle.fail_request(ev.id) => {
            row.signature_state.dismiss();
        }
        LspMethod::CodeAction if row.actions_lifecycle.fail_request(ev.id) => {
            row.action_state.dismiss();
        }
        LspMethod::PrepareRename if row.rename_lifecycle.fail_request(ev.id) => {
            row.rename_state.fail(ev.error.to_string());
        }
        // Rename requests are stamped with a fresh id rather than the lifecycle's, so an id
        // match can never succeed; the rename flow is single-flight, so always surface it.
        LspMethod::Rename => {
            row.rename_lifecycle.fail_request(ev.id);
            row.rename_state.fail(ev.error.to_string());
        }
        _ => {}
    }
}

pub fn on_lsp_server_shutdown(_trigger: On<LspServerShutdown>) {
    debug!("[LSP] Server shutdown acknowledged");
}

pub fn on_lsp_server_crashed(
    trigger: On<LspServerCrashed>,
    mut commands: Commands,
    attached_query: Query<&LspAttachedDocuments>,
    diagnostics_q: Query<(Entity, &DiagnosticMarker)>,
    mut query: Query<CrashedServerRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    warn!("[LSP] server crashed on {}: {}", ev.entity, ev.reason);

    let mut targets = Vec::new();
    if let Ok(attached) = attached_query.get(ev.entity) {
        targets.extend(attached.iter());
    }
    targets.push(ev.entity);

    for (marker_entity, marker) in diagnostics_q.iter() {
        if targets.contains(&marker.editor) {
            commands
                .entity(marker_entity)
                .queue_silenced(bevy::ecs::system::entity_command::despawn());
        }
    }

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
        row.inlay_hints.invalidate();
        row.debounce.completion = None;
        row.debounce.hover = None;
        // Drop the stale capabilities so capability gates stop issuing requests to the dead
        // server; `sync_capabilities_from_service` re-inserts them after a new initialize.
        commands
            .entity(target)
            .remove::<bevy_lsp::LspServerCapabilities>();
    }
}
