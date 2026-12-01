use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{
    rope_char_to_lsp_position, LspDocument, LspMessage, LspRequest, ServerCapabilities,
};

use crate::settings::{LspConfig, Suggest};
use crate::text_view::InstancedText;
use crate::types::events::{
    CompletionRequested, HoverRequested, RenameRequested, SignatureHelpRequested,
};
use crate::types::CodeEditor;

use super::super::state::{
    CompletionLifecycle, HoverLifecycle, LspDebounceTimers, LspRenamePopup, LspSignatureHelpPopup,
    PendingLspRequest, RenameLifecycle, SignatureLifecycle,
};

type DebounceRequestQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspDocument>,
        &'static ServerCapabilities,
        &'static mut LspDebounceTimers,
        &'static LspConfig,
    ),
    With<CodeEditor>,
>;

type RenameRequestQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspDocument>,
        &'static ServerCapabilities,
        &'static mut LspRenamePopup,
        &'static mut RenameLifecycle,
        Option<&'static super::super::session::LspSession>,
    ),
    With<CodeEditor>,
>;

type SignatureHelpRequestQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspDocument>,
        &'static ServerCapabilities,
        &'static mut LspSignatureHelpPopup,
        &'static mut SignatureLifecycle,
        Option<&'static Suggest>,
        Option<&'static super::super::session::LspSession>,
    ),
    With<CodeEditor>,
>;

type DebounceTickQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut LspDebounceTimers,
        &'static mut CompletionLifecycle,
        &'static mut HoverLifecycle,
        Option<&'static super::super::session::LspSession>,
    ),
    With<CodeEditor>,
>;

pub fn listen_completion_requests(
    mut events: MessageReader<CompletionRequested>,
    mut query: DebounceRequestQuery,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((buffer, lsp_document, caps, mut debounce, settings)) = query.get_mut(focused) else {
        return;
    };
    let Some(lsp_document) = lsp_document else {
        return;
    };
    let enc = caps.position_encoding();
    for event in events.read() {
        debounce.pending_completion = Some(PendingLspRequest {
            uri: lsp_document.uri.clone(),
            position: rope_char_to_lsp_position(buffer.rope(), event.cursor_char, enc),
        });
        debounce
            .completion_timer
            .set_duration(std::time::Duration::from_millis(
                settings.completion.delay_ms,
            ));
        debounce.completion_timer.reset();
    }
}

pub fn listen_hover_requests(
    mut events: MessageReader<HoverRequested>,
    mut query: DebounceRequestQuery,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((buffer, lsp_document, caps, mut debounce, settings)) = query.get_mut(focused) else {
        return;
    };
    let Some(lsp_document) = lsp_document else {
        return;
    };
    let enc = caps.position_encoding();
    for event in events.read() {
        debounce.pending_hover = Some(PendingLspRequest {
            uri: lsp_document.uri.clone(),
            position: rope_char_to_lsp_position(buffer.rope(), event.cursor_char, enc),
        });
        debounce
            .hover_timer
            .set_duration(std::time::Duration::from_millis(settings.hover.delay_ms));
        debounce.hover_timer.reset();
    }
}

pub fn listen_rename_requests(
    mut events: MessageReader<RenameRequested>,
    mut query: RenameRequestQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((entity, buffer, lsp_document, caps, mut rename_state, mut rename_lifecycle, session)) =
        query.get_mut(focused)
    else {
        return;
    };
    let Some(lsp_document) = lsp_document else {
        return;
    };
    let enc = caps.position_encoding();
    for event in events.read() {
        let position = rope_char_to_lsp_position(buffer.rope(), event.cursor_char, enc);
        rename_state.start_prepare(position);
        let id = rename_lifecycle.new_request();
        lsp_requests.write(super::super::session::lsp_request(
            entity,
            session,
            LspMessage::PrepareRename {
                uri: lsp_document.uri.clone(),
                position,
                id,
            },
        ));
    }
}

pub fn listen_signature_help_requests(
    mut events: MessageReader<SignatureHelpRequested>,
    mut query: SignatureHelpRequestQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((
        entity,
        buffer,
        lsp_document,
        caps,
        mut signature_state,
        mut signature_lifecycle,
        suggest,
        session,
    )) = query.get_mut(focused)
    else {
        return;
    };
    let Some(lsp_document) = lsp_document else {
        return;
    };
    if suggest.is_some_and(|s| !s.parameter_hints.enabled) {
        let _ = events.read().count();
        return;
    }
    let enc = caps.position_encoding();
    for event in events.read() {
        signature_state.dismiss();
        signature_lifecycle.dismiss();
        let id = signature_lifecycle.new_request();
        lsp_requests.write(super::super::session::lsp_request(
            entity,
            session,
            LspMessage::SignatureHelp {
                uri: lsp_document.uri.clone(),
                position: rope_char_to_lsp_position(buffer.rope(), event.cursor_char, enc),
                id,
            },
        ));
    }
}

/// Tick the [`LspDebounceTimers`] (completion + hover) and fire the
/// pending LSP requests when they expire. Document highlights and code
/// actions tick their own component-local timers — see
/// [`super::super::systems::request_document_highlights`] and the popup-side
/// arming in `LspCodeActionsPopup`.
pub fn tick_lsp_debounce_timers(
    time: Res<Time>,
    mut query: DebounceTickQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((entity, mut debounce, mut completion_lifecycle, mut hover_lifecycle, session)) =
        query.get_mut(focused)
    else {
        return;
    };

    if debounce.pending_completion.is_some() {
        debounce.completion_timer.tick(time.delta());
        if debounce.completion_timer.just_finished() {
            if let Some(req) = debounce.pending_completion.take() {
                let id = completion_lifecycle.new_request();
                lsp_requests.write(super::super::session::lsp_request(
                    entity,
                    session,
                    LspMessage::Completion {
                        uri: req.uri,
                        position: req.position,
                        id,
                    },
                ));
            }
        }
    }

    if debounce.pending_hover.is_some() {
        debounce.hover_timer.tick(time.delta());
        if debounce.hover_timer.just_finished() {
            if let Some(req) = debounce.pending_hover.take() {
                let id = hover_lifecycle.new_request();
                lsp_requests.write(super::super::session::lsp_request(
                    entity,
                    session,
                    LspMessage::Hover {
                        uri: req.uri,
                        position: req.position,
                        id,
                    },
                ));
            }
        }
    }
}
