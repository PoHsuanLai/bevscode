use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{
    rope_char_to_lsp_position, CharOffset, LspDocument, LspDocumentOf, LspOutbound, LspRequest,
    LspServerCapabilities,
};

use crate::commands::{RequestHover, RequestSignatureHelp};
use crate::settings::{LspConfig, Suggest};
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::{CodeEditor, CursorState};

use super::super::state::{
    HoverLifecycle, LspDebounceTimers, LspDidChangeBatcher, LspSignatureHelpPopup,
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
        Option<&'static mut LspDocument>,
        &'static LspServerCapabilities,
        &'static mut LspSignatureHelpPopup,
        &'static mut SignatureLifecycle,
        Option<&'static Suggest>,
        Option<&'static LspDocumentOf>,
        Option<&'static mut LspDidChangeBatcher>,
    ),
    With<CodeEditor>,
>;

type DebounceTickQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut LspDebounceTimers,
        &'static mut HoverLifecycle,
        Option<&'static LspDocumentOf>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Option<(&'static mut LspDocument, &'static mut LspDidChangeBatcher)>,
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
    // Past the end of a line, hover the line's last char.
    let rope = buffer.rope();
    let char_index = ev.char_index.min(rope.len_chars());
    let line = rope.char_to_line(char_index);
    let line_start = rope.line_to_char(line);
    let text = rope.line(line);
    let mut content = text.len_chars();
    while content > 0 && matches!(text.char(content - 1), '\n' | '\r') {
        content -= 1;
    }
    let last = content.saturating_sub(1);
    let clamped = line_start + (char_index - line_start).min(last);
    debounce.arm_hover(
        settings.hover.delay_ms,
        PendingLspRequest {
            uri: lsp_document.uri.clone(),
            position: rope_char_to_lsp_position(
                rope,
                CharOffset(clamped),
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
        Some(mut lsp_document),
        caps,
        mut signature_state,
        mut signature_lifecycle,
        suggest,
        doc_of,
        batcher,
    )) = query.get_mut(ev.entity)
    else {
        return;
    };
    if !caps.supports_signature_help() || suggest.is_some_and(|s| !s.parameter_hints.enabled) {
        return;
    }
    // A request while open (typing inside the call) keeps what is shown
    // until the answer replaces it.
    if signature_state.anchor.is_none() {
        signature_lifecycle.dismiss();
        signature_state.anchor = Some(ev.char_index);
    }
    if let Some(mut batcher) = batcher {
        batcher.flush_before_request(
            entity,
            &mut lsp_document,
            doc_of,
            buffer.rope(),
            &mut lsp_requests,
        );
    }
    signature_state.requested_at = Some(buffer.revision());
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
    for (entity, mut debounce, mut hover_lifecycle, doc_of, buffer, sync) in &mut query {
        // The armed position is for the text before the edit.
        if buffer.is_changed() && debounce.hover.is_some() {
            debounce.hover = None;
            continue;
        }
        if let Some(debounced) = debounce.hover.as_mut() {
            debounced.timer.tick(dt);
            if debounced.timer.is_finished() {
                let req = debounce.hover.take().expect("just ticked").request;
                if let Some((mut document, mut batcher)) = sync {
                    batcher.flush_before_request(
                        entity,
                        &mut document,
                        doc_of,
                        buffer.rope(),
                        &mut lsp_requests,
                    );
                }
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

type FollowSignatureQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static CursorState,
        &'static InstancedText<RopeBuffer>,
        &'static mut LspSignatureHelpPopup,
        &'static mut SignatureLifecycle,
    ),
    With<CodeEditor>,
>;

/// Keep open signature help in step with the caret: close it when the
/// caret leaves the line it opened on or goes before where it opened, and
/// ask again when the text changed since the last request, so the active
/// parameter follows the typing. One request at a time: typing while one
/// is in flight asks once more after its answer.
pub fn follow_signature_help(mut editors: FollowSignatureQuery, mut commands: Commands) {
    for (entity, cursor, buffer, mut popup, mut lifecycle) in &mut editors {
        let Some(anchor) = popup.anchor else {
            continue;
        };
        let rope = buffer.rope();
        let caret = cursor.position.0.min(rope.len_chars());
        let anchor_line = rope.char_to_line(anchor.min(rope.len_chars()));
        if caret < anchor || rope.char_to_line(caret) != anchor_line {
            popup.dismiss();
            lifecycle.dismiss();
        } else if popup.requested_at != Some(buffer.revision()) && !lifecycle.in_flight() {
            commands.trigger(RequestSignatureHelp {
                entity,
                char_index: caret,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::TextDocumentContentChangeEvent;

    /// Signature help is asked for after typing, in `PostUpdate`, past
    /// bevy_lsp's flush of the document's changes: the edits waiting in the
    /// debounce go out first, or the server answers for the text without
    /// them (it did, with nothing, after `distance(`).
    #[test]
    fn signature_help_follows_the_edits_waiting_to_go_out() {
        let mut app = App::new();
        app.add_message::<LspRequest>()
            .add_observer(on_request_signature_help);
        let mut caps = LspServerCapabilities::new();
        caps.set(lsp_types::ServerCapabilities {
            signature_help_provider: Some(Default::default()),
            ..default()
        });
        let mut batcher = LspDidChangeBatcher::default();
        batcher.queue_incremental(
            1000,
            TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: "f(".into(),
            },
        );
        let uri = lsp_types::Url::parse("file:///a.rs").unwrap();
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("f(")),
                LspDocument::new(uri, "rust"),
                caps,
                LspSignatureHelpPopup::default(),
                SignatureLifecycle::default(),
                batcher,
            ))
            .id();
        app.world_mut().trigger(RequestSignatureHelp {
            entity: editor,
            char_index: 2,
        });
        let sent: Vec<&'static str> = app
            .world_mut()
            .resource_mut::<Messages<LspRequest>>()
            .drain()
            .map(|r| match r.payload {
                LspOutbound::DidChange { .. } => "didChange",
                LspOutbound::SignatureHelp { .. } => "signatureHelp",
                _ => "other",
            })
            .collect();
        assert_eq!(sent, ["didChange", "signatureHelp"]);
    }
}
