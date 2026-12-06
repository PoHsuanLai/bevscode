//! Observers for the LSP editor commands: [`GotoDefinition`],
//! [`FindReferences`], [`FormatDocument`], [`RequestCodeActions`],
//! [`ApplyCodeAction`] and [`DismissCodeActions`].
//!
//! Each turns the command into a request routed to the editor's language
//! server; the answers come back through the response observers in
//! `lsp_ui::systems`.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{
    lsp_position_to_rope_char, rope_char_to_lsp_position, CharOffset, CodeActionOrCommand,
    LspCodeActionResolveResponse, LspDocument, LspDocumentOf, LspOutbound, LspRequest,
    LspRequestId, LspServerCapabilities,
};
use lsp_types::{FormattingOptions, Range};

use crate::input::commands::{
    ApplyCodeAction, DismissCodeActions, FindReferences, FormatDocument, GotoDefinition,
    RequestCodeActions,
};
use crate::lsp_ui::state::{CodeActionsLifecycle, LspCodeActionsPopup, LspDidChangeBatcher};
use crate::lsp_ui::systems::{execute_code_action, DiagnosticMarker};
use crate::lsp_ui::workspace_edit::WorkspaceEdits;
use crate::settings::{Indentation, Misc};
use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState, SelectionState};

/// What a request for an editor's document needs.
#[derive(QueryData)]
#[query_data(mutable)]
pub struct RequestTarget {
    entity: Entity,
    buffer: &'static InstancedText<RopeBuffer>,
    cursor: &'static CursorState,
    selection: &'static SelectionState,
    document: &'static mut LspDocument,
    batcher: Option<&'static mut LspDidChangeBatcher>,
    document_of: Option<&'static LspDocumentOf>,
    capabilities: &'static LspServerCapabilities,
    misc: &'static Misc,
}

impl RequestTargetItem<'_, '_> {
    /// Send `outbound` after the edits still in the change debounce.
    fn send(&mut self, requests: &mut MessageWriter<LspRequest>, outbound: LspOutbound) {
        if let Some(batcher) = self.batcher.as_mut() {
            batcher.flush_before_request(&mut self.document, self.buffer.rope());
        }
        requests.write(LspRequest::routed(self.entity, self.document_of, outbound));
    }

    /// The LSP position of `char_index`, or of the primary caret.
    fn position(&self, char_index: Option<usize>) -> lsp_types::Position {
        let rope = self.buffer.rope();
        let index = char_index
            .unwrap_or(self.cursor.position.0)
            .min(rope.len_chars());
        rope_char_to_lsp_position(
            rope,
            CharOffset(index),
            self.capabilities.position_encoding(),
        )
    }
}

/// Send `textDocument/definition` for a [`GotoDefinition`].
pub fn on_goto_definition(
    trigger: On<GotoDefinition>,
    mut editors: Query<RequestTarget, With<CodeEditor>>,
    mut requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    let Ok(mut target) = editors.get_mut(ev.entity) else {
        return;
    };
    if !target.capabilities.supports_definition() {
        return;
    }
    let outbound = LspOutbound::GotoDefinition {
        uri: target.document.uri.clone(),
        position: target.position(ev.char_index),
        id: LspRequestId::next(),
    };
    target.send(&mut requests, outbound);
}

/// Send `textDocument/references` for a [`FindReferences`].
pub fn on_find_references(
    trigger: On<FindReferences>,
    mut editors: Query<RequestTarget, With<CodeEditor>>,
    mut requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    let Ok(mut target) = editors.get_mut(ev.entity) else {
        return;
    };
    if !target.capabilities.supports_references() {
        return;
    }
    let outbound = LspOutbound::References {
        uri: target.document.uri.clone(),
        position: target.position(ev.char_index),
        id: LspRequestId::next(),
    };
    target.send(&mut requests, outbound);
}

/// Send `textDocument/formatting` for a [`FormatDocument`].
pub fn on_format_document(
    trigger: On<FormatDocument>,
    mut editors: Query<(RequestTarget, Option<&Indentation>), With<CodeEditor>>,
    mut requests: MessageWriter<LspRequest>,
) {
    let Ok((mut target, indentation)) = editors.get_mut(trigger.event().entity) else {
        return;
    };
    if target.misc.read_only || !target.capabilities.supports_formatting() {
        return;
    }
    let indentation = indentation.cloned().unwrap_or_default();
    let outbound = LspOutbound::Formatting {
        uri: target.document.uri.clone(),
        options: FormattingOptions {
            tab_size: indentation.tab_size,
            insert_spaces: indentation.insert_spaces,
            ..default()
        },
        id: LspRequestId::next(),
    };
    target.send(&mut requests, outbound);
}

fn overlaps(a: &Range, b: &Range) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// Send `textDocument/codeAction` for a [`RequestCodeActions`], for the
/// primary selection and the diagnostics overlapping it.
pub fn on_request_code_actions(
    trigger: On<RequestCodeActions>,
    mut editors: Query<RequestTarget, With<CodeEditor>>,
    mut popups: Query<(&mut LspCodeActionsPopup, &mut CodeActionsLifecycle)>,
    diagnostics: Query<&DiagnosticMarker>,
    mut requests: MessageWriter<LspRequest>,
) {
    let entity = trigger.event().entity;
    let Ok(mut target) = editors.get_mut(entity) else {
        return;
    };
    let Ok((mut popup, mut lifecycle)) = popups.get_mut(entity) else {
        return;
    };
    if target.misc.read_only || !target.capabilities.supports_code_actions() {
        return;
    }
    let (start, end) = target.selection.selections.primary().range();
    let range = Range {
        start: target.position(Some(start.0)),
        end: target.position(Some(end.0)),
    };
    let overlapping = diagnostics
        .iter()
        .filter(|d| d.editor == entity && d.uri == target.document.uri)
        .filter(|d| overlaps(&d.range, &range))
        .map(|d| d.diagnostic.clone())
        .collect();
    popup.dismiss();
    lifecycle.dismiss();
    popup.range = Some(range);
    popup.anchor = Some(target.cursor.position.0);
    let id = lifecycle.new_request();
    target.send(
        &mut requests,
        LspOutbound::CodeAction {
            uri: target.document.uri.clone(),
            range,
            diagnostics: overlapping,
            id,
        },
    );
}

/// A `codeAction/resolve` in flight for an applied action that came
/// without its edit.
#[derive(Component, Debug)]
pub struct PendingCodeActionResolve(pub LspRequestId);

/// Apply the action at [`ApplyCodeAction::index`], resolving it first when
/// it has neither an edit nor a command and the server can resolve.
#[allow(clippy::type_complexity)]
pub fn on_apply_code_action(
    trigger: On<ApplyCodeAction>,
    mut popups: Query<
        (
            &mut LspCodeActionsPopup,
            &mut CodeActionsLifecycle,
            &LspServerCapabilities,
            Option<&LspDocumentOf>,
        ),
        With<CodeEditor>,
    >,
    mut requests: MessageWriter<LspRequest>,
    mut edits: WorkspaceEdits,
    mut commands: Commands,
) {
    let ev = trigger.event();
    let Ok((mut popup, mut lifecycle, capabilities, document_of)) = popups.get_mut(ev.entity)
    else {
        return;
    };
    let Some(action) = popup.actions.get(ev.index).cloned() else {
        return;
    };
    popup.dismiss();
    lifecycle.dismiss();
    if let CodeActionOrCommand::Action(code_action) = &action {
        if code_action.edit.is_none()
            && code_action.command.is_none()
            && capabilities.supports_code_action_resolve()
        {
            let id = LspRequestId::next();
            commands
                .entity(ev.entity)
                .insert(PendingCodeActionResolve(id));
            requests.write(LspRequest::routed(
                ev.entity,
                document_of,
                LspOutbound::CodeActionResolve {
                    action: code_action.clone(),
                    id,
                },
            ));
            return;
        }
    }
    execute_code_action(
        ev.entity,
        document_of,
        &action,
        &mut requests,
        &mut edits,
        &mut commands,
    );
}

/// Apply a resolved code action, if it answers the pending resolve.
pub fn on_lsp_code_action_resolved(
    trigger: On<LspCodeActionResolveResponse>,
    pending: Query<(&PendingCodeActionResolve, Option<&LspDocumentOf>), With<CodeEditor>>,
    mut requests: MessageWriter<LspRequest>,
    mut edits: WorkspaceEdits,
    mut commands: Commands,
) {
    let ev = trigger.event();
    let Ok((resolve, document_of)) = pending.get(ev.entity) else {
        return;
    };
    if resolve.0 != ev.id {
        return;
    }
    commands
        .entity(ev.entity)
        .remove::<PendingCodeActionResolve>();
    execute_code_action(
        ev.entity,
        document_of,
        &CodeActionOrCommand::Action(ev.action.clone()),
        &mut requests,
        &mut edits,
        &mut commands,
    );
}

/// Close the code actions popup for a [`DismissCodeActions`].
pub fn on_dismiss_code_actions(
    trigger: On<DismissCodeActions>,
    mut popups: Query<(&mut LspCodeActionsPopup, &mut CodeActionsLifecycle)>,
) {
    if let Ok((mut popup, mut lifecycle)) = popups.get_mut(trigger.event().entity) {
        popup.dismiss();
        lifecycle.dismiss();
    }
}

type CodeActionsAnchorQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        Ref<'static, InstancedText<RopeBuffer>>,
        &'static mut LspCodeActionsPopup,
        &'static mut CodeActionsLifecycle,
    ),
    With<CodeEditor>,
>;

/// Close the code actions popup when its editor's caret leaves where it
/// was requested, or the editor's text changes.
pub fn dismiss_code_actions_on_move(mut editors: CodeActionsAnchorQuery) {
    for (cursor, buffer, mut popup, mut lifecycle) in &mut editors {
        let Some(anchor) = popup.anchor else {
            continue;
        };
        if cursor.position.0 != anchor || buffer.is_changed() {
            popup.dismiss();
            lifecycle.dismiss();
        }
    }
}

/// Move the caret of a same-file definition: `char` of the LSP `position`.
pub(crate) fn move_caret_to(
    buffer: &InstancedText<RopeBuffer>,
    capabilities: Option<&LspServerCapabilities>,
    position: lsp_types::Position,
    cursor: &mut CursorState,
    selection: &mut SelectionState,
) {
    let encoding =
        capabilities.map_or(bevy_lsp::PositionEncoding::Utf16, |c| c.position_encoding());
    let at = lsp_position_to_rope_char(buffer.rope(), position, encoding).get();
    cursor.position.0 = at;
    selection.selections = crate::types::SelectionCollection::with_cursor(at);
}
