use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{
    rope_char_to_lsp_position, CharOffset, LspDocument, LspDocumentOf, LspOutbound, LspRequest,
    LspServerCapabilities,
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
        &'static LspServerCapabilities,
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
        &'static LspServerCapabilities,
        &'static mut LspRenamePopup,
        &'static mut RenameLifecycle,
        Option<&'static LspDocumentOf>,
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
        &'static LspServerCapabilities,
        &'static mut LspSignatureHelpPopup,
        &'static mut SignatureLifecycle,
        Option<&'static Suggest>,
        Option<&'static LspDocumentOf>,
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
        Option<&'static LspDocumentOf>,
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
        debounce.arm_completion(
            settings.completion.delay_ms,
            PendingLspRequest {
                uri: lsp_document.uri.clone(),
                position: rope_char_to_lsp_position(
                    buffer.rope(),
                    CharOffset(event.cursor_char),
                    enc,
                ),
            },
        );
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
        debounce.arm_hover(
            settings.hover.delay_ms,
            PendingLspRequest {
                uri: lsp_document.uri.clone(),
                position: rope_char_to_lsp_position(
                    buffer.rope(),
                    CharOffset(event.cursor_char),
                    enc,
                ),
            },
        );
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
    let Ok((entity, buffer, lsp_document, caps, mut rename_state, mut rename_lifecycle, doc_of)) =
        query.get_mut(focused)
    else {
        return;
    };
    let Some(lsp_document) = lsp_document else {
        return;
    };
    let enc = caps.position_encoding();
    for event in events.read() {
        let position = rope_char_to_lsp_position(buffer.rope(), CharOffset(event.cursor_char), enc);
        rename_state.start_prepare(position);
        let id = rename_lifecycle.new_request();
        lsp_requests.write(LspRequest::routed(
            entity,
            doc_of,
            LspOutbound::PrepareRename {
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
        doc_of,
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
        lsp_requests.write(LspRequest::routed(
            entity,
            doc_of,
            LspOutbound::SignatureHelp {
                uri: lsp_document.uri.clone(),
                position: rope_char_to_lsp_position(
                    buffer.rope(),
                    CharOffset(event.cursor_char),
                    enc,
                ),
                id,
            },
        ));
    }
}

/// Tick armed [`LspDebounceTimers`] across all editors and fire expired requests.
pub fn tick_lsp_debounce_timers(
    time: Res<Time>,
    mut query: DebounceTickQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let dt = time.delta();
    for (entity, mut debounce, mut completion_lifecycle, mut hover_lifecycle, doc_of) in
        &mut query
    {
        if let Some(debounced) = debounce.completion.as_mut() {
            debounced.timer.tick(dt);
            if debounced.timer.is_finished() {
                let req = debounce.completion.take().expect("just ticked").request;
                let id = completion_lifecycle.new_request();
                lsp_requests.write(LspRequest::routed(
                    entity,
                    doc_of,
                    LspOutbound::Completion {
                        uri: req.uri,
                        position: req.position,
                        id,
                    },
                ));
            }
        }

        if let Some(debounced) = debounce.hover.as_mut() {
            debounced.timer.tick(dt);
            if debounced.timer.is_finished() {
                let req = debounce.hover.take().expect("just ticked").request;
                let id = hover_lifecycle.new_request();
                lsp_requests.write(LspRequest::routed(
                    entity,
                    doc_of,
                    LspOutbound::Hover {
                        uri: req.uri,
                        position: req.position,
                        id,
                    },
                ));
            }
        }
    }
}
