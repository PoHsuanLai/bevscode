//! Rename: prepare/rename responses, request helpers, and workspace-edit event.

use bevy::prelude::*;
use lsp_types::*;

use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::lsp_position_to_rope_char;

use super::super::state::{LspRenamePopup, RenameLifecycle};
use crate::lsp_ui::workspace_edit::{is_empty, WorkspaceEditRequested, WorkspaceEdits};
use bevy_lsp::{
    LspDocumentOf, LspOutbound, LspPrepareRenameResponse, LspRenameResponse, LspRequest,
    LspRequestId, LspServerCapabilities, PrepareRenameOutcome,
};

type PrepareRenameItem = (
    &'static mut LspRenamePopup,
    &'static mut RenameLifecycle,
    Option<&'static InstancedText<RopeBuffer>>,
    Option<&'static LspServerCapabilities>,
);

/// Open the rename field on the server's answer, with the symbol's name in
/// it: the server's placeholder, or else the text in its range.
pub fn on_lsp_prepare_rename(
    trigger: On<LspPrepareRenameResponse>,
    mut q: Query<PrepareRenameItem, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((mut rename_state, mut rename_lifecycle, buffer, caps)) = q.get_mut(ev.entity) else {
        return;
    };
    if !rename_lifecycle.accept_response(ev.id) {
        return;
    }
    trace!("[LSP] PrepareRename(id={}): {:?}", ev.id, ev.outcome);
    match &ev.outcome {
        PrepareRenameOutcome::Range(range) => {
            let name = buffer
                .zip(caps)
                .map(|(buffer, caps)| text_in(buffer.rope(), caps, range))
                .unwrap_or_default();
            rename_state.enter_editing(*range, name);
        }
        PrepareRenameOutcome::RangeWithPlaceholder { range, placeholder } => {
            rename_state.enter_editing(*range, placeholder.clone());
        }
        PrepareRenameOutcome::CannotRename | PrepareRenameOutcome::DefaultBehavior => {
            rename_state.dismiss();
            rename_lifecycle.dismiss();
        }
    }
}

/// The text of `range`, or nothing when it isn't one line of the text (a
/// name is).
fn text_in(rope: &ropey::Rope, caps: &LspServerCapabilities, range: &lsp_types::Range) -> String {
    let enc = caps.position_encoding();
    let start = lsp_position_to_rope_char(rope, range.start, enc).0;
    let end = lsp_position_to_rope_char(rope, range.end, enc).0;
    if start > end || range.start.line != range.end.line {
        return String::new();
    }
    rope.slice(start..end).to_string()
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
