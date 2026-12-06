//! Wavy underlines for LSP diagnostics: each editor's `DiagnosticMarker`s
//! become its [`DecorationLayer::Diagnostics`] spans, a squiggle tinted by
//! [`DiagnosticColors`] per severity, drawn by the text view
//! (`TextDecoration::SQUIGGLE`).

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::DiagnosticSeverity;

use crate::display_map::{
    set_layer_spans, DecorationLayer, DecorationSpan, LineDecorations, SpanStyle,
};
use crate::lsp_ui::systems::DiagnosticMarker;
use crate::settings::{DiagnosticColors, RenderSettings, RenderValidationDecorations};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

type DiagnosticEditors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, InstancedText<RopeBuffer>>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
        Ref<'static, DiagnosticColors>,
        Ref<'static, RenderSettings>,
        Ref<'static, crate::settings::Misc>,
        &'static mut LineDecorations,
    ),
    With<CodeEditor>,
>;

/// Rebuild an editor's diagnostic spans when its diagnostics, text, colours
/// or settings changed.
pub(crate) fn update_diagnostic_underlines(
    diagnostics: Query<Ref<DiagnosticMarker>>,
    mut removed: RemovedComponents<DiagnosticMarker>,
    mut editors: DiagnosticEditors,
) {
    let markers_changed = removed.read().count() > 0 || diagnostics.iter().any(|d| d.is_changed());
    for (editor, buffer, caps, colors, render, misc, mut decorations) in &mut editors {
        if !markers_changed
            && !buffer.is_changed()
            && !colors.is_changed()
            && !render.is_changed()
            && !misc.is_changed()
        {
            continue;
        }
        let shown = match render.render_validation_decorations {
            RenderValidationDecorations::Off => false,
            RenderValidationDecorations::On => true,
            RenderValidationDecorations::Editable => !misc.read_only,
        };
        let mut spans = Vec::new();
        if shown {
            let rope = buffer.rope();
            for d in diagnostics.iter().filter(|d| d.editor == editor) {
                let style = SpanStyle::squiggle(color_for(d.severity, &colors));
                push_diagnostic_spans(&mut spans, rope, caps, &d.range, style);
            }
        }
        set_layer_spans(&mut decorations, DecorationLayer::Diagnostics, spans);
    }
}

/// The spans covering `range`, one per line. A zero-width range (e.g.
/// rust-analyzer's `expected an item` at 0..0) is widened to the line's
/// non-whitespace text so it can be seen, like VS Code.
fn push_diagnostic_spans(
    out: &mut Vec<DecorationSpan>,
    rope: &ropey::Rope,
    caps: Option<&bevy_lsp::LspServerCapabilities>,
    range: &lsp_types::Range,
    style: SpanStyle,
) {
    let line_count = rope.len_lines() as u32;
    let to_byte = |position: lsp_types::Position| -> usize {
        match caps {
            Some(caps) => {
                bevy_lsp::lsp_position_to_rope_byte(rope, position, caps.position_encoding()).get()
            }
            None => {
                let line = rope.line(position.line as usize);
                let char = (position.character as usize).min(line.len_chars());
                rope.line_to_byte(position.line as usize) + line.slice(..char).len_bytes()
            }
        }
    };
    let content_end = |line: u32| -> usize {
        let text = rope.line(line as usize);
        let trimmed = text.to_string();
        trimmed.trim_end_matches(['\n', '\r']).len()
    };
    let start_line = range.start.line;
    if start_line >= line_count {
        return;
    }
    let end_line = range.end.line.min(line_count - 1);
    if (range.start.line, range.start.character) >= (range.end.line, range.end.character) {
        let text = rope.line(start_line as usize).to_string();
        let content = text.trim_end_matches(['\n', '\r']);
        let first = content.len() - content.trim_start().len();
        let last = content.trim_end().len();
        // Its text, else its whitespace; an empty line has nothing to draw
        // under (the line terminator isn't drawn).
        let bytes = if first < last {
            first..last
        } else if !content.is_empty() {
            0..content.len()
        } else {
            return;
        };
        out.push(DecorationSpan {
            line: start_line,
            bytes,
            style,
        });
        return;
    }
    for line in start_line..=end_line {
        let line_start = rope.line_to_byte(line as usize);
        let start = if line == start_line {
            to_byte(range.start).saturating_sub(line_start)
        } else {
            0
        };
        let end = if line == range.end.line {
            to_byte(range.end).saturating_sub(line_start)
        } else {
            content_end(line)
        };
        if start < end {
            out.push(DecorationSpan {
                line,
                bytes: start..end,
                style: style.clone(),
            });
        }
    }
}

fn color_for(severity: DiagnosticSeverity, colors: &DiagnosticColors) -> Color {
    match severity {
        DiagnosticSeverity::ERROR => colors.error,
        DiagnosticSeverity::WARNING => colors.warning,
        DiagnosticSeverity::INFORMATION => colors.info,
        _ => colors.hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{Position, Range};

    fn spans(text: &str, range: Range) -> Vec<(u32, std::ops::Range<usize>)> {
        let rope = ropey::Rope::from_str(text);
        let mut out = Vec::new();
        push_diagnostic_spans(&mut out, &rope, None, &range, SpanStyle::default());
        out.into_iter().map(|s| (s.line, s.bytes)).collect()
    }

    fn range(sl: u32, sc: u32, el: u32, ec: u32) -> Range {
        Range::new(Position::new(sl, sc), Position::new(el, ec))
    }

    #[test]
    fn a_range_on_one_line_is_one_span() {
        assert_eq!(spans("let x = 1;\n", range(0, 4, 0, 5)), [(0, 4..5)]);
    }

    #[test]
    fn a_multi_line_range_spans_each_line_to_its_end() {
        assert_eq!(
            spans("fn a() {\n  b\n}\n", range(0, 3, 2, 1)),
            [(0, 3..8), (1, 0..3), (2, 0..1)]
        );
    }

    #[test]
    fn a_zero_width_range_covers_the_lines_text() {
        assert_eq!(spans("  bad\n", range(0, 0, 0, 0)), [(0, 2..5)]);
        assert_eq!(spans("  bad  \r\n", range(0, 0, 0, 0)), [(0, 2..5)]);
    }

    #[test]
    fn a_zero_width_range_on_a_blank_line_never_covers_the_newline() {
        assert_eq!(spans("   \n", range(0, 0, 0, 0)), [(0, 0..3)]);
        assert_eq!(spans("\nx\n", range(0, 0, 0, 0)), []);
    }
}
