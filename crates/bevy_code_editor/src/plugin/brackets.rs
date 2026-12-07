#![allow(dead_code)]

use crate::settings::*;
use crate::text_view::locate_in_layout;
use crate::text_view::{DisplayLayout, InstancedText};
use crate::types::*;
use bevy::prelude::*;
use bevy_instanced_text::{CornerRadii, RowRect, RowVertical};
use bevy_instanced_text_editor::RopeBuffer;

type BracketMatchQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        &'static InstancedText<RopeBuffer>,
        &'static mut BracketMatchState,
        &'static BracketConfig,
        &'static AutoEdit,
    ),
    (
        With<CodeEditor>,
        Or<(Changed<CursorState>, Changed<InstancedText<RopeBuffer>>)>,
    ),
>;

type BracketHighlightQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        &'static BracketMatchState,
        Option<&'static DisplayLayout>,
        crate::settings::EditorColors,
        &'static BracketConfig,
        &'static mut crate::display_map::RowDecorations,
    ),
    With<CodeEditor>,
>;

pub struct BracketPlugin;

impl Plugin for BracketPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<BracketMatch>()
            .register_type::<BracketMatchHighlight>()
            .register_type::<BracketMatchState>()
            .register_type::<BracketConfig>()
            .register_type::<BracketHighlightStyle>();
        app.add_systems(Update, update_bracket_match.in_set(super::ApplyStateSet));
        app.add_systems(
            PostUpdate,
            update_bracket_highlight
                .after(super::ui_elements::update_indent_guides)
                .in_set(super::RenderingSet),
        );
        app.add_systems(
            PostUpdate,
            update_bracket_underline.in_set(crate::display_map::DecorationSystems),
        );
    }
}

pub(crate) fn find_matching_bracket(
    rope: &ropey::Rope,
    pos: usize,
    bracket_pairs: &[(char, char)],
) -> Option<BracketMatch> {
    if pos >= rope.len_chars() {
        return None;
    }

    let char_at_cursor = rope.char(pos);

    for &(open, close) in bracket_pairs {
        if char_at_cursor == open {
            if let Some(match_pos) = find_closing_bracket(rope, pos, open, close) {
                return Some(BracketMatch {
                    cursor_bracket_pos: pos,
                    matching_bracket_pos: match_pos,
                });
            }
        } else if char_at_cursor == close {
            if let Some(match_pos) = find_opening_bracket(rope, pos, open, close) {
                return Some(BracketMatch {
                    cursor_bracket_pos: pos,
                    matching_bracket_pos: match_pos,
                });
            }
        }
    }

    if pos > 0 {
        let char_before = rope.char(pos - 1);
        for &(open, close) in bracket_pairs {
            if char_before == open {
                if let Some(match_pos) = find_closing_bracket(rope, pos - 1, open, close) {
                    return Some(BracketMatch {
                        cursor_bracket_pos: pos - 1,
                        matching_bracket_pos: match_pos,
                    });
                }
            } else if char_before == close {
                if let Some(match_pos) = find_opening_bracket(rope, pos - 1, open, close) {
                    return Some(BracketMatch {
                        cursor_bracket_pos: pos - 1,
                        matching_bracket_pos: match_pos,
                    });
                }
            }
        }
    }

    None
}

pub(crate) fn find_closing_bracket(
    rope: &ropey::Rope,
    start_pos: usize,
    open: char,
    close: char,
) -> Option<usize> {
    let mut depth = 1;
    let mut pos = start_pos + 1;
    let len = rope.len_chars();

    while pos < len && depth > 0 {
        let c = rope.char(pos);
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(pos);
            }
        }
        pos += 1;
    }

    None
}

pub(crate) fn find_opening_bracket(
    rope: &ropey::Rope,
    start_pos: usize,
    open: char,
    close: char,
) -> Option<usize> {
    let mut depth = 1;
    let mut pos = start_pos;

    while pos > 0 && depth > 0 {
        pos -= 1;
        let c = rope.char(pos);
        if c == close {
            depth += 1;
        } else if c == open {
            depth -= 1;
            if depth == 0 {
                return Some(pos);
            }
        }
    }

    None
}

pub(crate) fn update_bracket_match(mut editor_query: BracketMatchQuery) {
    for (cursor, buffer, mut bracket_state, brackets, auto_edit) in editor_query.iter_mut() {
        if matches!(brackets.match_brackets, MatchBrackets::Never) {
            bracket_state.current_match = None;
            continue;
        }

        let cursor_pos = cursor.position.0.min(buffer.len_chars());
        bracket_state.current_match =
            find_matching_bracket(buffer.rope(), cursor_pos, &auto_edit.pairs);
    }
}

pub(crate) fn update_bracket_highlight(mut editor_query: BracketHighlightQuery) {
    const BORDER: f32 = 2.0;

    for (buffer, bracket_state, layout, theme, brackets, mut bracket_rects) in
        editor_query.iter_mut()
    {
        let theme = theme.palette();
        let (Some(bracket_match), Some(layout)) = (&bracket_state.current_match, layout) else {
            crate::display_map::set_row_layer(
                &mut bracket_rects,
                crate::display_map::RowPlacement::Over,
                crate::display_map::RowLayer::BracketBox,
                Vec::new(),
            );
            continue;
        };

        if !matches!(
            brackets.style,
            BracketHighlightStyle::Box | BracketHighlightStyle::Both
        ) {
            crate::display_map::set_row_layer(
                &mut bracket_rects,
                crate::display_map::RowPlacement::Over,
                crate::display_map::RowLayer::BracketBox,
                Vec::new(),
            );
            continue;
        }
        let char_width = layout.char_width;

        let mut new_rects: Vec<RowRect> = Vec::new();
        for &bracket_pos in &[
            bracket_match.cursor_bracket_pos,
            bracket_match.matching_bracket_pos,
        ] {
            if bracket_pos >= buffer.len_chars() {
                continue;
            }
            let line_idx = buffer.char_to_line(bracket_pos);

            let line_start = buffer.line_to_char(line_idx);
            let col_idx = bracket_pos - line_start;
            let line = buffer.line(line_idx);
            let col_clamped = col_idx.min(line.len_chars());
            let next_col = (col_idx + 1).min(line.len_chars());
            let start_byte = line.slice(..col_clamped).len_bytes();
            let end_byte = line.slice(..next_col).len_bytes();

            // Folded away or off screen: nothing to draw.
            let Some((start_row, start_byte_in_row)) =
                locate_in_layout(layout, line_idx, start_byte)
            else {
                continue;
            };
            let (end_row, end_byte_in_row) = locate_in_layout(layout, line_idx, end_byte)
                .unwrap_or((start_row, start_byte_in_row));

            let Some(glyph_x) = layout.x_at_byte(start_row, start_byte_in_row) else {
                continue;
            };
            // Use `x_after_source_range` for the right edge: when the
            // bracket is the last source byte before an inlay hint (e.g.
            // `(` with a parameter hint anchored right after it), the
            // naive `x_at_byte(end_byte_in_row)` jumps past the virtual
            // span and the highlight box engulfs the inlay. The dedicated
            // helper stops at the source glyph's trailing edge.
            let glyph_width = if start_row == end_row {
                layout
                    .x_after_source_range(start_row, start_byte_in_row, end_byte_in_row)
                    .map_or(char_width, |e| (e - glyph_x).max(0.0))
            } else {
                char_width
            };

            let x0 = glyph_x;
            let x1 = glyph_x + glyph_width;
            let color = theme.bracket_match;

            new_rects.push(RowRect {
                display_row: start_row,
                horizontal: (x0..x1).into(),
                vertical: RowVertical::TopBand { thickness: BORDER },
                color,
                corners: CornerRadii::ZERO,
            });
            new_rects.push(RowRect {
                display_row: start_row,
                horizontal: (x0..x1).into(),
                vertical: RowVertical::BottomBand { thickness: BORDER },
                color,
                corners: CornerRadii::ZERO,
            });
            new_rects.push(RowRect {
                display_row: start_row,
                horizontal: (x0..x0 + BORDER).into(),
                vertical: RowVertical::GlyphBand,
                color,
                corners: CornerRadii::ZERO,
            });
            new_rects.push(RowRect {
                display_row: start_row,
                horizontal: (x1 - BORDER..x1).into(),
                vertical: RowVertical::GlyphBand,
                color,
                corners: CornerRadii::ZERO,
            });
        }

        crate::display_map::set_row_layer(
            &mut bracket_rects,
            crate::display_map::RowPlacement::Over,
            crate::display_map::RowLayer::BracketBox,
            new_rects,
        );
    }
}

type BracketUnderlineQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, BracketMatchState>,
        Ref<'static, BracketConfig>,
        EditorColors,
        &'static mut crate::display_map::LineDecorations,
    ),
    With<CodeEditor>,
>;

/// The underline under the matched bracket pair
/// ([`BracketHighlightStyle::Underline`] or `Both`), a span in the editor's
/// [`DecorationLayer::BracketMatch`](crate::display_map::DecorationLayer)
/// layer.
pub(crate) fn update_bracket_underline(mut editors: BracketUnderlineQuery) {
    use crate::display_map::{set_layer_spans, DecorationLayer, DecorationSpan, SpanStyle};
    for (buffer, state, config, colors, mut decorations) in &mut editors {
        if !buffer.is_changed() && !state.is_changed() && !config.is_changed() && !colors.changed()
        {
            continue;
        }
        let mut spans = Vec::new();
        let underline = matches!(
            config.style,
            BracketHighlightStyle::Underline | BracketHighlightStyle::Both
        );
        if let (true, Some(found)) = (underline, &state.current_match) {
            let style = SpanStyle::underline(colors.palette().bracket_match);
            for pos in [found.cursor_bracket_pos, found.matching_bracket_pos] {
                if pos >= buffer.len_chars() {
                    continue;
                }
                let line = buffer.char_to_line(pos);
                let line_start = buffer.line_to_char(line);
                let text = buffer.line(line);
                let col = (pos - line_start).min(text.len_chars());
                let start = text.slice(..col).len_bytes();
                let end = text.slice(..(col + 1).min(text.len_chars())).len_bytes();
                spans.push(DecorationSpan {
                    line: line as u32,
                    bytes: start..end,
                    style: style.clone(),
                });
            }
        }
        set_layer_spans(&mut decorations, DecorationLayer::BracketMatch, spans);
    }
}

#[cfg(test)]
mod underline_tests {
    use super::*;
    use crate::display_map::{DecorationLayer, LineDecorations};
    use crate::types::BracketMatch;

    #[test]
    fn the_underline_covers_each_bracket_after_multi_byte_text() {
        let mut app = App::new();
        app.add_systems(Update, update_bracket_underline);
        // `é` is two bytes: the `(` is char 3, byte 4.
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("fé (x)\n")),
                BracketConfig {
                    style: BracketHighlightStyle::Underline,
                    ..default()
                },
                BracketMatchState {
                    current_match: Some(BracketMatch {
                        cursor_bracket_pos: 3,
                        matching_bracket_pos: 5,
                    }),
                },
            ))
            .id();
        app.update();
        let decorations = app.world().get::<LineDecorations>(editor).unwrap();
        let bytes: Vec<_> = decorations
            .spans(DecorationLayer::BracketMatch)
            .iter()
            .map(|span| (span.line, span.bytes.clone()))
            .collect();
        assert_eq!(bytes, [(0, 4..5), (0, 6..7)]);

        // The box style has no underline.
        app.world_mut()
            .get_mut::<BracketConfig>(editor)
            .unwrap()
            .style = BracketHighlightStyle::Box;
        app.update();
        let decorations = app.world().get::<LineDecorations>(editor).unwrap();
        assert!(decorations.spans(DecorationLayer::BracketMatch).is_empty());
    }
}
