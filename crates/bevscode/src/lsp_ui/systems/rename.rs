//! Rename: prepare/rename responses, request helpers, and workspace-edit event.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::state::LspRenamePopup;
use super::shared::apply_text_edits;
use bevy_lsp::{
    LspDocument, LspMessage, LspPrepareRenameResponse, LspRenameResponse, LspRequest,
    PositionEncoding, ServerCapabilities,
};

/// Message emitted when a workspace edit needs to be applied
#[derive(bevy::prelude::Message, Clone, Debug)]
pub struct WorkspaceEditRequested {
    /// The workspace edit to apply
    pub edit: WorkspaceEdit,
}

pub fn on_lsp_prepare_rename(
    trigger: On<LspPrepareRenameResponse>,
    mut q: Query<&mut LspRenamePopup, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(mut rename_state) = q.get_mut(ev.entity) else {
        return;
    };
    trace!(
        "[LSP] PrepareRename: range={:?}, placeholder={:?}",
        ev.range,
        ev.placeholder
    );
    if let Some(range) = ev.range {
        rename_state.on_prepare_response(range, ev.placeholder.clone());
    } else {
        rename_state.reset();
    }
}

/// Editor state read/mutated by [`on_lsp_rename`]: the buffer and document
/// to apply the workspace edit against, plus the mutable rename popup state.
#[derive(QueryData)]
#[query_data(mutable)]
pub struct RenameResponseRow {
    buffer: &'static InstancedText<RopeBuffer>,
    lsp_document: Option<&'static LspDocument>,
    capabilities: Option<&'static ServerCapabilities>,
    rename_state: &'static mut LspRenamePopup,
}

pub fn on_lsp_rename(
    trigger: On<LspRenameResponse>,
    mut q: Query<RenameResponseRow, With<CodeEditor>>,
    mut workspace_edit_events: MessageWriter<WorkspaceEditRequested>,
    mut replace_writer: MessageWriter<bevy_instanced_text_editor::ReplaceRangeRequested>,
) {
    let ev = trigger.event();
    let Ok(row) = q.get_mut(ev.entity) else {
        return;
    };
    let RenameResponseRowItem {
        buffer,
        lsp_document,
        capabilities,
        mut rename_state,
    } = row;
    #[cfg(debug_assertions)]
    debug!("[LSP] Rename: workspace edit received");

    let encoding = capabilities
        .map(ServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);
    if let Some(edit) = &ev.edit {
        if let Some(changes) = &edit.changes {
            if let Some(doc) = lsp_document {
                if let Some(edits) = changes.get(&doc.uri) {
                    apply_text_edits(
                        ev.entity,
                        buffer,
                        encoding,
                        edits.clone(),
                        &mut replace_writer,
                    );
                }
            }
        }

        // The current document's edits were applied above; forward only the rest so a
        // host applying `WorkspaceEditRequested` doesn't apply them a second time.
        let mut forwarded = edit.clone();
        if let (Some(changes), Some(doc)) = (forwarded.changes.as_mut(), lsp_document) {
            changes.remove(&doc.uri);
        }
        workspace_edit_events.write(WorkspaceEditRequested { edit: forwarded });
    }
    rename_state.reset();
}

/// Helper to request prepare rename
pub fn request_prepare_rename(
    entity: Entity,
    service_ref: Option<&bevy_lsp::LspServiceRef>,
    capabilities: &ServerCapabilities,
    uri: &Url,
    position: Position,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    if capabilities.supports_prepare_rename() {
        lsp_requests.write(LspRequest::routed(
            entity,
            service_ref,
            LspMessage::PrepareRename {
                uri: uri.clone(),
                position,
                id: crate::lsp_ui::session::next_lsp_request_id(),
            },
        ));
    }
}

pub fn execute_rename(
    entity: Entity,
    service_ref: Option<&bevy_lsp::LspServiceRef>,
    capabilities: &ServerCapabilities,
    uri: &Url,
    position: Position,
    new_name: String,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    if capabilities.supports_rename() {
        lsp_requests.write(LspRequest::routed(
            entity,
            service_ref,
            LspMessage::Rename {
                uri: uri.clone(),
                position,
                new_name,
                id: crate::lsp_ui::session::next_lsp_request_id(),
            },
        ));
    }
}
