//! Inlay hints: drain responses and request hints for the visible range.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};
use bevy_instanced_text::DisplayLayout;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::state::LspInlayHints;
use bevy_lsp::{
    LspDocument, LspDocumentOf, LspInlayHintsResponse, LspOutbound, LspRequest, LspRequestId,
    LspServerCapabilities,
};

type RequestInlayHintsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static LspServerCapabilities,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, ScrollPosition>,
        Ref<'static, ComputedNode>,
        Option<&'static LspDocument>,
        &'static mut LspInlayHints,
        Option<Ref<'static, DisplayLayout>>,
        Option<&'static crate::settings::Suggest>,
        Option<&'static LspDocumentOf>,
    ),
    With<CodeEditor>,
>;

pub fn on_lsp_inlay_hints(
    trigger: On<LspInlayHintsResponse>,
    mut q: Query<&mut LspInlayHints, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(mut hint_state) = q.get_mut(ev.entity) else {
        return;
    };
    #[cfg(debug_assertions)]
    debug!("[LSP] InlayHints(id={}): {} hint(s)", ev.id, ev.hints.len());
    hint_state.finish_request(ev.id, ev.hints.clone());
}

/// Request inlay hints for the visible viewport range of the focused editor.
pub fn request_inlay_hints(
    mut query: RequestInlayHintsQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    lsp_ready: crate::lsp_ui::session::LspReady,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((
        entity,
        capabilities,
        buffer,
        scroll,
        computed,
        lsp_document,
        mut hint_state,
        layout,
        suggest,
        document_of,
    )) = query.get_mut(focused)
    else {
        return;
    };
    let Some(layout) = layout else {
        return;
    };
    if !lsp_ready.is_ready(entity) || !capabilities.supports_inlay_hints() {
        return;
    }
    if let Some(s) = suggest {
        use crate::settings::InlayHintsEnabled;
        if matches!(
            s.inlay_hints.enabled,
            InlayHintsEnabled::Off | InlayHintsEnabled::OnUnlessPressed
        ) {
            return;
        }
    }

    if !hint_state.needs_refresh
        && !buffer.is_changed()
        && !scroll.is_changed()
        && !computed.is_changed()
        && !layout.is_changed()
    {
        return;
    }

    if buffer.is_changed() {
        hint_state.invalidate();
    }

    let Some(lsp_document) = lsp_document else {
        return;
    };

    // The buffer lines the layout holds (fold- and wrap-aware), plus some
    // slack below so a short scroll doesn't need a new request.
    const SLACK_LINES: u32 = 10;
    let (Some(first), Some(last)) = (layout.lines.first(), layout.lines.last()) else {
        return;
    };
    let visible_start_line = first.buffer_row.0;
    let visible_end_line = (last.buffer_row.0 + 1 + SLACK_LINES).min(buffer.len_lines() as u32);

    let range = Range {
        start: Position {
            line: visible_start_line,
            character: 0,
        },
        end: Position {
            line: visible_end_line,
            character: 0,
        },
    };

    if hint_state.covers_range(&range) && !hint_state.needs_refresh {
        return;
    }

    let id = LspRequestId::next();
    hint_state.mark_in_flight(range, id);
    lsp_requests.write(LspRequest::routed(
        entity,
        document_of,
        LspOutbound::InlayHint {
            uri: lsp_document.uri.clone(),
            range,
            id,
        },
    ));
}
