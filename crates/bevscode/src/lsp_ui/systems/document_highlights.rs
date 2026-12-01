//! Document highlights: drain responses and request highlights on cursor settle.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::state::LspDocumentHighlights;
use bevy_lsp::{
    CharOffset, LspDocument, LspDocumentHighlightsResponse, LspDocumentOf, LspOutbound, LspRequest,
    LspRequestId, LspServerCapabilities,
};

type RequestDocumentHighlightsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static LspServerCapabilities,
        &'static CursorState,
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspDocument>,
        &'static mut LspDocumentHighlights,
        &'static crate::settings::LspConfig,
        Option<&'static LspDocumentOf>,
    ),
    With<CodeEditor>,
>;

pub fn on_lsp_document_highlights(
    trigger: On<LspDocumentHighlightsResponse>,
    mut q: Query<&mut LspDocumentHighlights, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(mut highlight_state) = q.get_mut(ev.entity) else {
        return;
    };
    let LspDocumentHighlights::InFlight {
        cursor_pos,
        request_id,
    } = *highlight_state
    else {
        return;
    };
    if request_id != ev.id {
        return;
    }
    trace!(
        "[LSP] DocumentHighlights(id={}): {} highlight(s)",
        ev.id,
        ev.highlights.len()
    );
    *highlight_state = LspDocumentHighlights::Visible {
        cursor_pos,
        highlights: ev.highlights.clone(),
    };
}

/// Fire `textDocument/documentHighlight` when the cursor settles on a new position.
pub fn request_document_highlights(
    time: Res<Time>,
    mut query: RequestDocumentHighlightsQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((
        entity,
        capabilities,
        cursor_state,
        buffer,
        lsp_document,
        mut highlight_state,
        settings,
        document_of,
    )) = query.get_mut(focused)
    else {
        return;
    };
    if !capabilities.supports_document_highlight() {
        return;
    }

    let Some(lsp_document) = lsp_document else {
        return;
    };

    let cursor_pos = CharOffset(cursor_state.cursor_pos);

    if highlight_state.cursor_position() == Some(cursor_pos) {
        let LspDocumentHighlights::Debouncing { timer, .. } = &mut *highlight_state else {
            return;
        };
        timer.tick(time.delta());
        if !timer.is_finished() {
            return;
        }
        let id = LspRequestId::next();
        *highlight_state = LspDocumentHighlights::InFlight {
            cursor_pos,
            request_id: id,
        };
        let position = bevy_lsp::rope_char_to_lsp_position(
            buffer.rope(),
            cursor_pos,
            capabilities.position_encoding(),
        );
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::DocumentHighlight {
                uri: lsp_document.uri.clone(),
                position,
                id,
            },
        ));
        return;
    }

    *highlight_state = LspDocumentHighlights::Debouncing {
        cursor_pos,
        timer: Timer::new(
            std::time::Duration::from_millis(settings.highlight_delay_ms),
            TimerMode::Once,
        ),
    };
}
