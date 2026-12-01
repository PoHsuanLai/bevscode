//! LSP-related handlers -- RequestCompletion, RenameSymbol.
//!
//! Goto-definition is mouse-driven (`input::mouse::on_ctrl_click_goto_definition`);
//! there is no keyboard handler.

use crate::input::action_events::*;
use crate::input::actions::request_completion;
use crate::types::*;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

type CompletionLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspServiceRef>,
        &'static mut crate::lsp_ui::completion::LspCompletionPopup,
        &'static mut crate::lsp_ui::state::CompletionLifecycle,
    ),
    With<CodeEditor>,
>;

type RenameLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspServiceRef>,
        &'static bevy_lsp::ServerCapabilities,
        &'static mut crate::lsp_ui::state::LspRenamePopup,
    ),
    With<CodeEditor>,
>;

pub fn handle_request_completion(
    mut events: MessageReader<RequestCompletionRequested>,
    input_focus: Res<InputFocus>,
    editor_query: Query<
        (&CursorState, &crate::text_view::InstancedText<RopeBuffer>),
        With<CodeEditor>,
    >,
    mut lsp_query: CompletionLspQuery,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
) {
    if events.read().next().is_none() {
        return;
    }
    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((cursor, buffer)) = editor_query.get(entity) else {
        return;
    };
    let Ok((lsp_document, service_ref, mut completion_state, mut completion_lifecycle)) =
        lsp_query.get_mut(entity)
    else {
        return;
    };
    request_completion(
        entity,
        service_ref,
        cursor,
        buffer.rope(),
        &mut completion_state,
        &mut completion_lifecycle,
        lsp_document,
        &mut lsp_requests,
    );
}

pub fn handle_rename_symbol(
    mut events: MessageReader<RenameSymbolRequested>,
    input_focus: Res<InputFocus>,
    editor_query: Query<
        (&CursorState, &crate::text_view::InstancedText<RopeBuffer>),
        With<CodeEditor>,
    >,
    mut lsp_query: RenameLspQuery,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
) {
    if events.read().next().is_none() {
        return;
    }
    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((cursor, buffer)) = editor_query.get(entity) else {
        return;
    };
    let Ok((lsp_document, service_ref, capabilities, mut rename_state)) = lsp_query.get_mut(entity)
    else {
        return;
    };
    if !capabilities.supports_rename() {
        return;
    }
    let Some(doc) = lsp_document else {
        return;
    };
    let position = bevy_lsp::rope_char_to_lsp_position(
        buffer.rope(),
        cursor.cursor_pos,
        capabilities.position_encoding(),
    );
    rename_state.start_prepare(position);
    crate::lsp_ui::systems::request_prepare_rename(
        entity,
        service_ref,
        capabilities,
        &doc.uri,
        position,
        &mut lsp_requests,
    );
}
