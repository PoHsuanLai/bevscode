use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{
    rope_char_to_lsp_position, CharOffset, LspDocument, LspDocumentOf, LspOutbound, LspRequest,
    LspServerCapabilities,
};

use crate::input::commands::{RequestHover, RequestSignatureHelp};
use crate::settings::{LspConfig, Suggest};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::state::{
    CompletionLifecycle, HoverLifecycle, LspDebounceTimers, LspSignatureHelpPopup,
    PendingLspRequest, SignatureLifecycle,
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

/// Arm the hover debounce for a [`RequestHover`].
pub fn on_request_hover(trigger: On<RequestHover>, mut query: DebounceRequestQuery) {
    let ev = trigger.event();
    let Ok((buffer, Some(lsp_document), caps, mut debounce, settings)) = query.get_mut(ev.entity)
    else {
        return;
    };
    debounce.arm_hover(
        settings.hover.delay_ms,
        PendingLspRequest {
            uri: lsp_document.uri.clone(),
            position: rope_char_to_lsp_position(
                buffer.rope(),
                CharOffset(ev.char_index),
                caps.position_encoding(),
            ),
        },
    );
}

/// Send `textDocument/signatureHelp` for a [`RequestSignatureHelp`].
pub fn on_request_signature_help(
    trigger: On<RequestSignatureHelp>,
    mut query: SignatureHelpRequestQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    let Ok((
        entity,
        buffer,
        Some(lsp_document),
        caps,
        mut signature_state,
        mut signature_lifecycle,
        suggest,
        doc_of,
    )) = query.get_mut(ev.entity)
    else {
        return;
    };
    if suggest.is_some_and(|s| !s.parameter_hints.enabled) {
        return;
    }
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
                CharOffset(ev.char_index),
                caps.position_encoding(),
            ),
            id,
        },
    ));
}

/// Tick armed [`LspDebounceTimers`] across all editors and fire expired requests.
pub fn tick_lsp_debounce_timers(
    time: Res<Time>,
    mut query: DebounceTickQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let dt = time.delta();
    for (entity, mut debounce, mut completion_lifecycle, mut hover_lifecycle, doc_of) in &mut query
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
