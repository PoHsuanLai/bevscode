//! Rename: prepare/rename responses, request helpers, and workspace-edit event.

use bevy::prelude::*;
use lsp_types::*;

use bevy_code_editor::types::CodeEditor;

use super::super::state::{LspRenamePopup, RenameLifecycle};
use crate::lsp_ui::workspace_edit::{is_empty, WorkspaceEditRequested, WorkspaceEdits};
use bevy_lsp::{
    LspDocumentOf, LspOutbound, LspPrepareRenameResponse, LspRenameResponse, LspRequest,
    LspRequestId, LspServerCapabilities, PrepareRenameOutcome,
};

pub fn on_lsp_prepare_rename(
    trigger: On<LspPrepareRenameResponse>,
    mut q: Query<(&mut LspRenamePopup, &mut RenameLifecycle), With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((mut rename_state, mut rename_lifecycle)) = q.get_mut(ev.entity) else {
        return;
    };
    if !rename_lifecycle.accept_response(ev.id) {
        return;
    }
    trace!("[LSP] PrepareRename(id={}): {:?}", ev.id, ev.outcome);
    match &ev.outcome {
        PrepareRenameOutcome::Range(range) => rename_state.enter_editing(*range, None),
        PrepareRenameOutcome::RangeWithPlaceholder { range, placeholder } => {
            rename_state.enter_editing(*range, Some(placeholder.clone()));
        }
        PrepareRenameOutcome::CannotRename | PrepareRenameOutcome::DefaultBehavior => {
            rename_state.dismiss();
            rename_lifecycle.dismiss();
        }
    }
}

/// Apply a rename through [`WorkspaceEdits`]: open documents change in their
/// editors, the rest goes to the app as [`WorkspaceEditRequested`].
pub fn on_lsp_rename(
    trigger: On<LspRenameResponse>,
    mut popups: Query<(&mut LspRenamePopup, Option<&LspDocumentOf>), With<CodeEditor>>,
    mut edits: WorkspaceEdits,
    mut commands: Commands,
) {
    let ev = trigger.event();
    let Ok((mut rename_state, link)) = popups.get_mut(ev.entity) else {
        return;
    };
    let client = link.map_or(ev.entity, |l| l.0);
    rename_state.dismiss();
    let Some(edit) = &ev.edit else {
        return;
    };
    match edits.apply(client, edit) {
        Ok(rest) if is_empty(&rest) => {}
        Ok(rest) => {
            commands.trigger(WorkspaceEditRequested {
                entity: ev.entity,
                edit: rest,
                reply: None,
            });
        }
        Err(err) => warn!("bevy_code_editor: rename not applied: {err}"),
    }
}

/// Helper to request `textDocument/prepareRename`, stamped on [`RenameLifecycle`].
pub fn request_prepare_rename(
    entity: Entity,
    document_of: Option<&LspDocumentOf>,
    capabilities: &LspServerCapabilities,
    uri: &Url,
    position: Position,
    rename_lifecycle: &mut RenameLifecycle,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    if capabilities.supports_prepare_rename() {
        let id = rename_lifecycle.new_request();
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::PrepareRename {
                uri: uri.clone(),
                position,
                id,
            },
        ));
    }
}

pub fn execute_rename(
    entity: Entity,
    document_of: Option<&LspDocumentOf>,
    capabilities: &LspServerCapabilities,
    uri: &Url,
    position: Position,
    new_name: String,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    if capabilities.supports_rename() {
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::Rename {
                uri: uri.clone(),
                position,
                new_name,
                id: LspRequestId::next(),
            },
        ));
    }
}
