//! Rename: prepare/rename responses, request helpers, and workspace-edit event.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::state::{LspRenamePopup, RenameLifecycle};
use super::shared::apply_text_edits;
use bevy_lsp::{
    LspDocument, LspDocumentOf, LspOutbound, LspPrepareRenameResponse, LspRenameResponse,
    LspRequest, LspRequestId, LspServerCapabilities, PositionEncoding, PrepareRenameOutcome,
};

/// Message emitted when a workspace edit needs to be applied.
#[derive(bevy::prelude::Message, Clone, Debug)]
pub struct WorkspaceEditRequested {
    pub edit: WorkspaceEdit,
}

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

#[derive(QueryData)]
#[query_data(mutable)]
pub struct RenameResponseRow {
    buffer: &'static InstancedText<RopeBuffer>,
    lsp_document: Option<&'static LspDocument>,
    capabilities: Option<&'static LspServerCapabilities>,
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
        .map(LspServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);
    if let Some(edit) = &ev.edit {
        if let Some(doc) = lsp_document {
            let local_edits = collect_edits_for_uri(edit, &doc.uri);
            if !local_edits.is_empty() {
                apply_text_edits(
                    ev.entity,
                    buffer,
                    encoding,
                    local_edits,
                    &mut replace_writer,
                );
            }
        }

        // The current document's edits were applied above; forward only the rest so a
        // host applying `WorkspaceEditRequested` doesn't apply them a second time.
        let mut forwarded = (**edit).clone();
        if let Some(doc) = lsp_document {
            strip_edits_for_uri(&mut forwarded, &doc.uri);
        }
        workspace_edit_events.write(WorkspaceEditRequested { edit: forwarded });
    }
    rename_state.dismiss();
}

fn strip_edits_for_uri(edit: &mut WorkspaceEdit, uri: &Url) {
    if let Some(changes) = edit.changes.as_mut() {
        changes.remove(uri);
    }
    match &mut edit.document_changes {
        Some(DocumentChanges::Edits(edits)) => {
            edits.retain(|e| &e.text_document.uri != uri);
        }
        Some(DocumentChanges::Operations(ops)) => ops.retain(
            |op| !matches!(op, DocumentChangeOperation::Edit(e) if &e.text_document.uri == uri),
        ),
        None => {}
    }
}

fn collect_edits_for_uri(edit: &WorkspaceEdit, uri: &Url) -> Vec<TextEdit> {
    if let Some(changes) = &edit.changes {
        if let Some(edits) = changes.get(uri) {
            return edits.clone();
        }
    }
    let Some(doc_changes) = &edit.document_changes else {
        return Vec::new();
    };
    let doc_edits = match doc_changes {
        DocumentChanges::Edits(edits) => edits.as_slice(),
        DocumentChanges::Operations(ops) => {
            let mut out = Vec::new();
            for op in ops {
                if let DocumentChangeOperation::Edit(text_doc_edit) = op {
                    if &text_doc_edit.text_document.uri == uri {
                        out.extend(text_doc_edit.edits.iter().map(|e| match e {
                            OneOf::Left(te) => te.clone(),
                            OneOf::Right(annotated) => annotated.text_edit.clone(),
                        }));
                    }
                }
            }
            return out;
        }
    };
    let mut out = Vec::new();
    for text_doc_edit in doc_edits {
        if &text_doc_edit.text_document.uri == uri {
            out.extend(text_doc_edit.edits.iter().map(|e| match e {
                OneOf::Left(te) => te.clone(),
                OneOf::Right(annotated) => annotated.text_edit.clone(),
            }));
        }
    }
    out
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
