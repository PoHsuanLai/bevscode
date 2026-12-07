//! Inlay hints: drain responses and request hints for the visible range.

use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};
use bevy_instanced_text::DisplayLayout;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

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

/// The range from the start of line `start` to the start of line `end`,
/// or to the end of the text when that's past the last line. Each end is
/// a position in the text: one past it (the line after a trailing newline)
/// is an error to the server, which then answers nothing.
fn hint_range(
    rope: &ropey::Rope,
    start: usize,
    end: usize,
    encoding: bevy_lsp::PositionEncoding,
) -> Range {
    let at_line = |line: usize| {
        let char = if line < rope.len_lines() {
            rope.line_to_char(line)
        } else {
            rope.len_chars()
        };
        bevy_lsp::rope_char_to_lsp_position(rope, bevy_lsp::CharOffset(char), encoding)
    };
    Range {
        start: at_line(start),
        end: at_line(end),
    }
}

/// Request inlay hints for the visible viewport range of the focused editor.
pub fn request_inlay_hints(
    mut query: RequestInlayHintsQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
    lsp_ready: crate::lsp_ui::session::LspReady,
    time: Res<Time>,
) {
    for (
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
    ) in &mut query
    {
        let Some(layout) = layout else {
            continue;
        };
        if !lsp_ready.is_ready(entity) || !capabilities.supports_inlay_hints() {
            continue;
        }
        if let Some(s) = suggest {
            use crate::settings::InlayHintsEnabled;
            if matches!(
                s.inlay_hints.enabled,
                InlayHintsEnabled::Off | InlayHintsEnabled::OnUnlessPressed
            ) {
                continue;
            }
        }

        if let Some(retry) = hint_state.retry.as_mut() {
            if retry.tick(time.delta()).is_finished() {
                hint_state.retry = None;
                hint_state.needs_refresh = true;
            }
        }
        if !hint_state.needs_refresh
            && !buffer.is_changed()
            && !scroll.is_changed()
            && !computed.is_changed()
            && !layout.is_changed()
        {
            continue;
        }

        if buffer.is_changed() {
            hint_state.invalidate();
        }

        let Some(lsp_document) = lsp_document else {
            continue;
        };

        // The buffer lines the layout holds (fold- and wrap-aware), plus some
        // slack below so a short scroll doesn't need a new request.
        const SLACK_LINES: usize = 10;
        let (Some(first), Some(last)) = (layout.lines.first(), layout.lines.last()) else {
            continue;
        };
        let range = hint_range(
            buffer.rope(),
            first.buffer_row.0 as usize,
            last.buffer_row.0 as usize + 1 + SLACK_LINES,
            capabilities.position_encoding(),
        );

        if hint_state.covers_range(&range) && !hint_state.needs_refresh {
            continue;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Past the last line, the range ends where the text does: the line
    /// after a trailing newline isn't a position the server takes.
    #[test]
    fn the_hint_range_stays_in_the_text() {
        let rope = ropey::Rope::from_str("a\nbc\n");
        let enc = bevy_lsp::PositionEncoding::Utf16;
        let range = hint_range(&rope, 0, 13, enc);
        assert_eq!(range.start, Position::new(0, 0));
        assert_eq!(range.end, Position::new(2, 0));
        let unterminated = ropey::Rope::from_str("a\nbc");
        assert_eq!(
            hint_range(&unterminated, 1, 9, enc).end,
            Position::new(1, 2)
        );
        assert_eq!(hint_range(&rope, 0, 1, enc).end, Position::new(1, 0));
    }

    /// A refused request isn't sent again on the next frame (it was, every
    /// frame), only when something changes.
    #[test]
    fn a_refused_request_waits_for_a_change() {
        let mut hints = LspInlayHints::default();
        let id = LspRequestId::next();
        hints.mark_in_flight(Range::default(), id);
        hints.fail_request(id);
        assert!(!hints.needs_refresh);
        assert!(hints.hints().is_empty());
        // Asked again later, when nothing changed meanwhile.
        assert!(hints.retry.is_some());
    }
}
