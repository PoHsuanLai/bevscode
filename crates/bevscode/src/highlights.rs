//! Range highlights as a provider-agnostic model (design D15): background
//! bands behind ranges of text, like the other occurrences of the symbol
//! under the caret.
//!
//! Any provider fills an editor's [`RangeHighlights`]: the LSP adapter from
//! a server's document highlights, a tree-sitter same-identifier pass, a
//! search, or a host. Ranges are char offsets into the buffer when they
//! were set; a provider replaces them after an edit.

use std::ops::Range;

use bevy::prelude::*;
use bevy_instanced_text::{CornerRadii, DisplayLayout, RowRect, RowVertical, SourceByte};
use bevy_instanced_text_editor::RopeBuffer;

use crate::display_map::{set_row_layer, RowDecorations, RowLayer, RowPlacement};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

/// What a [`RangeHighlight`] marks, for styling (LSP's
/// `DocumentHighlightKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, Default, PartialEq, Hash)]
pub enum HighlightKind {
    /// A textual occurrence.
    #[default]
    Text,
    /// A read of the symbol.
    Read,
    /// A write to the symbol.
    Write,
}

/// One highlighted range.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Debug, Default, PartialEq)]
pub struct RangeHighlight {
    /// Char offsets into the buffer.
    pub range: Range<usize>,
    pub kind: HighlightKind,
}

/// An editor's range highlights. Replace the list to update them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Deref, DerefMut, Reflect)]
#[reflect(Component, Debug, Default, PartialEq)]
pub struct RangeHighlights(pub Vec<RangeHighlight>);

/// Background colours of range highlights by kind.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct RangeHighlightColors {
    /// For `Text` and `Read`.
    pub read: Color,
    pub write: Color,
}

impl Default for RangeHighlightColors {
    fn default() -> Self {
        Self {
            read: Color::srgba(0.5, 0.6, 0.8, 0.25),
            write: Color::srgba(0.8, 0.5, 0.3, 0.3),
        }
    }
}

impl RangeHighlightColors {
    /// The colour for `kind`.
    pub fn color(&self, kind: HighlightKind) -> Color {
        match kind {
            HighlightKind::Text | HighlightKind::Read => self.read,
            HighlightKind::Write => self.write,
        }
    }
}

/// One line's part of a highlight: bytes in the line, to its end when
/// `end` is `None`.
#[derive(Debug, PartialEq, Eq)]
struct LinePart {
    line: u32,
    start: usize,
    end: Option<usize>,
}

/// The per-line parts of the char range `range` (clamped to the text).
fn line_parts(rope: &ropey::Rope, range: &Range<usize>) -> Vec<LinePart> {
    let len = rope.len_chars();
    if range.start >= len || range.is_empty() {
        return Vec::new();
    }
    let end = range.end.min(len);
    let first = rope.char_to_line(range.start);
    let last = rope.char_to_line(end);
    let byte_in = |char: usize, line: usize| rope.char_to_byte(char) - rope.line_to_byte(line);
    (first..=last)
        .map(|line| LinePart {
            line: line as u32,
            start: if line == first {
                byte_in(range.start, line)
            } else {
                0
            },
            end: (line == last).then(|| byte_in(end, line)),
        })
        .collect()
}

type HighlightEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        &'static RangeHighlights,
        &'static RangeHighlightColors,
        &'static DisplayLayout,
        &'static mut RowDecorations,
    ),
    With<CodeEditor>,
>;

/// Draw each editor's highlights as bands under the text (its
/// `DocumentHighlights` row layer). Runs after layout.
pub(crate) fn draw_range_highlights(mut editors: HighlightEditors) {
    for (buffer, highlights, colors, layout, mut rows) in &mut editors {
        let rope = buffer.rope();
        let mut next = Vec::new();
        for highlight in highlights.iter() {
            let color = colors.color(highlight.kind);
            for part in line_parts(rope, &highlight.range) {
                let Some((display_row, start)) =
                    layout.buffer_to_display(part.line, SourceByte(part.start))
                else {
                    continue;
                };
                let Some(start_x) = layout.x_at_byte(display_row, start) else {
                    continue;
                };
                let end_x = match part.end {
                    None => layout
                        .find_line(display_row)
                        .and_then(|l| layout.x_at_byte(display_row, SourceByte(l.text.len()))),
                    Some(end) => layout.x_after_source_range(
                        display_row,
                        start,
                        SourceByte(end.saturating_sub(part.start) + start.0),
                    ),
                };
                let Some(end_x) = end_x.filter(|&x| x > start_x) else {
                    continue;
                };
                next.push(RowRect {
                    display_row,
                    horizontal: (start_x..end_x).into(),
                    vertical: RowVertical::GlyphBand,
                    color,
                    corners: CornerRadii::ZERO,
                });
            }
        }
        set_row_layer(
            &mut rows,
            RowPlacement::Under,
            RowLayer::DocumentHighlights,
            next,
        );
    }
}

/// Registers the model and draws it.
pub struct RangeHighlightsPlugin;

impl Plugin for RangeHighlightsPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<HighlightKind>()
            .register_type::<RangeHighlight>()
            .register_type::<RangeHighlights>()
            .register_type::<RangeHighlightColors>()
            .add_systems(
                PostUpdate,
                draw_range_highlights.in_set(crate::plugin::RenderingSet),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &str, range: Range<usize>) -> Vec<(u32, usize, Option<usize>)> {
        line_parts(&ropey::Rope::from_str(text), &range)
            .into_iter()
            .map(|p| (p.line, p.start, p.end))
            .collect()
    }

    #[test]
    fn a_range_on_one_line_is_one_part_in_bytes() {
        // `é` is two bytes: chars 4..5 (`b`) are bytes 5..6.
        assert_eq!(parts("éa  b\n", 4..5), [(0, 5, Some(6))]);
    }

    #[test]
    fn a_multi_line_range_runs_to_each_lines_end() {
        assert_eq!(
            parts("ab\ncd\nef\n", 1..7),
            [(0, 1, None), (1, 0, None), (2, 0, Some(1))]
        );
    }

    #[test]
    fn empty_and_out_of_range_highlights_have_no_parts() {
        assert!(parts("ab\n", 1..1).is_empty());
        assert!(parts("ab\n", 9..12).is_empty());
        assert_eq!(parts("ab", 1..99), [(0, 1, Some(2))]);
    }
}
