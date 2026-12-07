//! Wavy underlines for diagnostics: each editor's [`Diagnostics`] become its
//! [`DecorationLayer::Diagnostics`] spans, a squiggle tinted by
//! [`DiagnosticColors`] per severity, drawn by the text view
//! (`TextDecoration::SQUIGGLE`).

use std::ops::Range;

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::diagnostics::{DiagnosticColors, Diagnostics};
use crate::display_map::{
    set_layer_spans, DecorationLayer, DecorationSpan, LineDecorations, SpanStyle,
};
use crate::settings::{RenderSettings, RenderValidationDecorations};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

type DiagnosticEditors<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, Diagnostics>,
        Ref<'static, DiagnosticColors>,
        Ref<'static, RenderSettings>,
        Ref<'static, crate::settings::Misc>,
        &'static mut LineDecorations,
    ),
    With<CodeEditor>,
>;

/// Whether diagnostics are drawn, per `render_validation_decorations`.
pub(crate) fn diagnostics_shown(render: &RenderSettings, misc: &crate::settings::Misc) -> bool {
    match render.render_validation_decorations {
        RenderValidationDecorations::Off => false,
        RenderValidationDecorations::On => true,
        RenderValidationDecorations::Editable => !misc.read_only,
    }
}

/// Rebuild an editor's diagnostic spans when its diagnostics, text, colours
/// or settings changed.
pub(crate) fn update_diagnostic_underlines(mut editors: DiagnosticEditors) {
    for (buffer, diagnostics, colors, render, misc, mut decorations) in &mut editors {
        if !diagnostics.is_changed()
            && !buffer.is_changed()
            && !colors.is_changed()
            && !render.is_changed()
            && !misc.is_changed()
        {
            continue;
        }
        let mut spans = Vec::new();
        if diagnostics_shown(&render, &misc) {
            let rope = buffer.rope();
            for d in diagnostics.iter() {
                let style = SpanStyle::squiggle(colors.of(d.severity));
                push_diagnostic_spans(&mut spans, rope, d.range.clone(), style);
            }
        }
        set_layer_spans(&mut decorations, DecorationLayer::Diagnostics, spans);
    }
}

/// The spans covering the char range `range`, one per line. An empty range
/// (e.g. rust-analyzer's `expected an item` at 0..0) is widened to the
/// line's non-whitespace text so it can be seen, like VS Code.
fn push_diagnostic_spans(
    out: &mut Vec<DecorationSpan>,
    rope: &ropey::Rope,
    range: Range<usize>,
    style: SpanStyle,
) {
    let len = rope.len_chars();
    if range.start > len {
        return;
    }
    let start = range.start.min(len);
    let end = range.end.clamp(start, len);
    let content = |line: usize| -> String {
        let text = rope.line(line).to_string();
        text.trim_end_matches(['\n', '\r']).to_string()
    };
    let start_line = rope.char_to_line(start);
    if start == end {
        let content = content(start_line);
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
            line: start_line as u32,
            bytes,
            style,
        });
        return;
    }
    let end_line = rope.char_to_line(end);
    let byte_in_line = |char: usize, line: usize| rope.char_to_byte(char) - rope.line_to_byte(line);
    for line in start_line..=end_line {
        let from = if line == start_line {
            byte_in_line(start, line)
        } else {
            0
        };
        let to = if line == end_line {
            byte_in_line(end, line)
        } else {
            content(line).len()
        };
        let to = to.min(content(line).len());
        if from < to {
            out.push(DecorationSpan {
                line: line as u32,
                bytes: from..to,
                style: style.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spans for the range from (line, char) to (line, char).
    fn spans(text: &str, from: (usize, usize), to: (usize, usize)) -> Vec<(u32, Range<usize>)> {
        let rope = ropey::Rope::from_str(text);
        let at = |(line, char): (usize, usize)| rope.line_to_char(line) + char;
        let mut out = Vec::new();
        push_diagnostic_spans(&mut out, &rope, at(from)..at(to), SpanStyle::default());
        out.into_iter().map(|s| (s.line, s.bytes)).collect()
    }

    #[test]
    fn a_range_on_one_line_is_one_span() {
        assert_eq!(spans("let x = 1;\n", (0, 4), (0, 5)), [(0, 4..5)]);
    }

    #[test]
    fn a_multi_line_range_spans_each_line_to_its_end() {
        assert_eq!(
            spans("fn a() {\n  b\n}\n", (0, 3), (2, 1)),
            [(0, 3..8), (1, 0..3), (2, 0..1)]
        );
    }

    #[test]
    fn a_range_ending_at_a_line_start_stops_at_the_line_before() {
        assert_eq!(spans("ab\ncd\n", (0, 1), (1, 0)), [(0, 1..2)]);
    }

    #[test]
    fn ranges_are_chars_not_bytes() {
        // `é` is two bytes: char 3 (`x`) is bytes 5..6.
        assert_eq!(spans("éé x\n", (0, 3), (0, 4)), [(0, 5..6)]);
    }

    #[test]
    fn a_zero_width_range_covers_the_lines_text() {
        assert_eq!(spans("  bad\n", (0, 0), (0, 0)), [(0, 2..5)]);
        assert_eq!(spans("  bad  \r\n", (0, 0), (0, 0)), [(0, 2..5)]);
    }

    #[test]
    fn a_zero_width_range_on_a_blank_line_never_covers_the_newline() {
        assert_eq!(spans("   \n", (0, 0), (0, 0)), [(0, 0..3)]);
        assert_eq!(spans("\nx\n", (0, 0), (0, 0)), []);
    }

    #[test]
    fn a_range_past_the_end_is_clamped() {
        let rope = ropey::Rope::from_str("ab");
        let mut out = Vec::new();
        push_diagnostic_spans(&mut out, &rope, 1..99, SpanStyle::default());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].bytes, 1..2);
    }
}
