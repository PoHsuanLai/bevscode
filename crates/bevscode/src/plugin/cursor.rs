//! Cursor rendering and animation.

use crate::settings::{
    CursorLine, CursorSettings, EditorBufferView, EditorLayoutView, SelectionConfig,
};
use crate::text_view::{locate_in_layout, RowRect, RowVertical};
use crate::types::*;
use bevy::prelude::*;
use bevy_instanced_text::RowSpanX;
use bevy_instanced_text_editor::words::is_word_char;

type PushCursorOverlaysQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        EditorBufferView,
        EditorLayoutView,
        &'static SelectionState,
        Option<&'static bevy_instanced_text::ImePreedit>,
        &'static bevy_instanced_text_editor::CursorBlink,
        &'static mut crate::display_map::RowDecorations,
        Option<&'static bevy::text::TextCursorStyle>,
        Option<&'static bevy_instanced_text::TextCursorColor>,
        &'static CursorSettings,
    ),
    With<CodeEditor>,
>;

type CursorLineHighlightQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        EditorBufferView,
        EditorLayoutView,
        &'static SelectionState,
        &'static mut crate::display_map::RowDecorations,
        &'static CursorLine,
        &'static SelectionConfig,
        crate::settings::EditorColors,
    ),
    With<CodeEditor>,
>;

pub struct CursorPlugin;

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<EditorCursor>()
            .register_type::<crate::settings::CursorLine>()
            .register_type::<crate::settings::CursorSettings>()
            .register_type::<crate::settings::CursorStyle>()
            .register_type::<LastCaretPosition>();

        app.add_systems(Update, track_cursor_movement.in_set(super::ApplyStateSet));
        app.add_systems(PostUpdate, push_cursor_overlays.in_set(super::RenderingSet));
    }
}

/// Where the caret was when [`track_cursor_movement`] last ran.
#[derive(Component, Default, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct LastCaretPosition(Option<usize>);

/// Restart the caret blink when the cursor moves, else advance it.
pub(crate) fn track_cursor_movement(
    mut editor_query: Query<
        (
            &CursorState,
            &mut bevy_instanced_text_editor::CursorBlink,
            &CursorSettings,
            &mut LastCaretPosition,
        ),
        With<CodeEditor>,
    >,
    time: Res<Time>,
) {
    for (cursor, mut blink, settings, mut last) in editor_query.iter_mut() {
        let current_pos = cursor.position.0;
        if last.0 != Some(current_pos) {
            last.0 = Some(current_pos);
            blink.reset_on_move(settings);
        } else {
            blink.tick(time.delta(), settings);
        }
    }
}

pub(crate) fn push_cursor_overlays(
    mut editor_query: PushCursorOverlaysQuery,
    input_focus: Res<bevy::input_focus::InputFocus>,
) {
    for (
        entity,
        buf,
        layout_view,
        sel,
        preedit,
        blink,
        mut carets,
        cursor_style,
        cursor_color,
        cursor_settings,
    ) in editor_query.iter_mut()
    {
        let caret_color = bevy_instanced_text::caret_color(cursor_style, cursor_color);
        let focused = input_focus.get() == Some(entity);
        let visible = focused && blink.is_visible();

        let mut new_rects: Vec<RowRect> = Vec::new();
        if let (true, Some(layout)) = (visible, layout_view.layout) {
            let no_preedit = bevy_instanced_text::ImePreedit::default();
            let primary = sel.selections.primary().id();
            for selection in sel.selections.iter() {
                // An IME composition sits at the primary caret only.
                let preedit = match preedit {
                    Some(p) if selection.id() == primary => p,
                    _ => &no_preedit,
                };
                // `None`: folded away, off screen, or hidden by the IME.
                let Some((display_row, x_left)) = bevy_instanced_text::caret_position(
                    &**buf.buffer,
                    layout,
                    selection.head_offset(),
                    preedit,
                ) else {
                    continue;
                };
                new_rects.push(bevy_instanced_text_editor::caret_overlay(
                    display_row.0,
                    x_left,
                    cursor_settings,
                    caret_color,
                ));
            }
        }

        crate::display_map::set_row_layer(
            &mut carets,
            crate::display_map::RowPlacement::Over,
            crate::display_map::RowLayer::Carets,
            new_rects,
        );
    }
}

pub(crate) fn update_cursor_line_highlight(
    mut editor_query: CursorLineHighlightQuery,
    input_focus: Res<bevy::input_focus::InputFocus>,
) {
    for (entity, buf, layout_view, sel, mut rows, cursor_line, selection_cfg, colors) in
        editor_query.iter_mut()
    {
        if matches!(
            cursor_line.render_line_highlight,
            crate::settings::RenderLineHighlight::None
        ) {
            set_current_line(&mut rows, Vec::new(), Vec::new());
            continue;
        }
        if cursor_line.only_when_focus && input_focus.get() != Some(entity) {
            set_current_line(&mut rows, Vec::new(), Vec::new());
            continue;
        }
        let show_band = matches!(
            cursor_line.render_line_highlight,
            crate::settings::RenderLineHighlight::Line | crate::settings::RenderLineHighlight::All
        );
        let show_border = matches!(
            cursor_line.render_line_highlight,
            crate::settings::RenderLineHighlight::All
        );

        let Some(layout) = layout_view.layout else {
            set_current_line(&mut rows, Vec::new(), Vec::new());
            continue;
        };
        let border_thickness = cursor_line.border_thickness;
        let border_color = cursor_line.border_color;
        let word_highlight_color = cursor_line.word_highlight_color;
        let inv = layout_view.computed.inverse_scale_factor();
        let text_area_left = layout_view.computed.content_inset().min_inset.x * inv;
        let viewport_width = layout_view.computed.size().x * inv;
        let band_x_left = -text_area_left;
        let band_x_right = viewport_width - text_area_left;

        let band_color = colors.palette().line_highlight;
        let mut band: Vec<RowRect> = Vec::new();
        let mut new_rects: Vec<RowRect> = Vec::new();
        for selection in sel.selections.iter() {
            let cursor_pos = selection.head_offset().0.min(buf.buffer.len_chars());
            let line_index = buf.buffer.char_to_line(cursor_pos);

            let line_start = buf.buffer.line_to_char(line_index);
            let col_in_line = cursor_pos - line_start;
            let line_for_byte = buf.buffer.line(line_index);
            let col_clamped = col_in_line.min(line_for_byte.len_chars());
            let cursor_byte = line_for_byte.slice(..col_clamped).len_bytes();
            // Folded away or off screen: nothing to draw.
            let Some((display_row, _)) = locate_in_layout(layout, line_index, cursor_byte) else {
                continue;
            };

            // Every display row of the caret's line (a wrapped line has
            // several), once however many carets share it, and none under a
            // selection (which shows the extent instead), like VS Code. It
            // starts at the text area, not over the gutter.
            if show_band && !selection.has_selection() {
                for row in layout
                    .lines
                    .iter()
                    .filter(|r| r.buffer_row.0 == line_index as u32)
                {
                    if !band.iter().any(|r| r.display_row == row.display_row) {
                        band.push(RowRect {
                            display_row: row.display_row,
                            horizontal: (0.0..band_x_right).into(),
                            vertical: RowVertical::FullRow,
                            color: band_color,
                            corners: bevy_instanced_text::CornerRadii::ZERO,
                        });
                    }
                }
            }
            if show_border {
                new_rects.push(RowRect {
                    display_row,
                    horizontal: (band_x_left..band_x_right).into(),
                    vertical: RowVertical::TopBand {
                        thickness: border_thickness,
                    },
                    color: border_color,
                    corners: bevy_instanced_text::CornerRadii::ZERO,
                });
                new_rects.push(RowRect {
                    display_row,
                    horizontal: (band_x_left..band_x_right).into(),
                    vertical: RowVertical::BottomBand {
                        thickness: border_thickness,
                    },
                    color: border_color,
                    corners: bevy_instanced_text::CornerRadii::ZERO,
                });
            }

            let occurrences_off = matches!(
                selection_cfg.occurrences_highlight,
                crate::settings::OccurrencesHighlight::Off
            );
            if !cursor_line.highlight_word || occurrences_off {
                continue;
            }

            let col = cursor_pos - line_start;
            let line = buf.buffer.line(line_index);
            let line_chars: Vec<char> = line.chars().collect();
            let sep = selection_cfg.word_separators.as_str();
            let on_word = if col < line_chars.len() && is_word_char(line_chars[col], sep) {
                true
            } else {
                col > 0 && col <= line_chars.len() && is_word_char(line_chars[col - 1], sep)
            };
            let (word_start, word_end) = if on_word {
                let start_col = if col < line_chars.len() && is_word_char(line_chars[col], sep) {
                    col
                } else {
                    col - 1
                };
                let mut ws = start_col;
                while ws > 0 && is_word_char(line_chars[ws - 1], sep) {
                    ws -= 1;
                }
                let mut we = start_col;
                while we < line_chars.len() && is_word_char(line_chars[we], sep) {
                    we += 1;
                }
                (ws, we)
            } else {
                (col, col)
            };

            if word_end > word_start {
                let ws_clamped = word_start.min(line_for_byte.len_chars());
                let we_clamped = word_end.min(line_for_byte.len_chars());
                let ws_byte = line_for_byte.slice(..ws_clamped).len_bytes();
                let we_byte = line_for_byte.slice(..we_clamped).len_bytes();
                let (Some((start_row, start_byte)), Some((end_row, end_byte))) = (
                    locate_in_layout(layout, line_index, ws_byte),
                    locate_in_layout(layout, line_index, we_byte),
                ) else {
                    continue;
                };
                let Some(xl) = layout.x_at_byte(start_row, start_byte) else {
                    continue;
                };
                if start_row == end_row {
                    // Right edge stops at the source glyphs' trailing
                    // edge so an inlay anchored at `end_byte` isn't
                    // engulfed by the word-highlight rectangle.
                    let xr = layout
                        .x_after_source_range(end_row, start_byte, end_byte)
                        .unwrap_or(xl);
                    new_rects.push(RowRect {
                        display_row: start_row,
                        horizontal: (xl..xr).into(),
                        vertical: RowVertical::GlyphBand,
                        color: word_highlight_color,
                        corners: bevy_instanced_text::CornerRadii::ZERO,
                    });
                } else {
                    new_rects.push(RowRect {
                        display_row: start_row,
                        horizontal: RowSpanX::to_line_end(xl),
                        vertical: RowVertical::GlyphBand,
                        color: word_highlight_color,
                        corners: bevy_instanced_text::CornerRadii::ZERO,
                    });
                }
            }
        }

        set_current_line(&mut rows, band, new_rects);
    }
}

/// The current line's band (behind the text) and its border and word
/// highlight (over it): the two halves of [`RowLayer::CurrentLine`](crate::display_map::RowLayer).
fn set_current_line(
    rows: &mut Mut<crate::display_map::RowDecorations>,
    band: Vec<RowRect>,
    over: Vec<RowRect>,
) {
    use crate::display_map::{set_row_layer, RowLayer, RowPlacement};
    set_row_layer(rows, RowPlacement::Under, RowLayer::CurrentLine, band);
    set_row_layer(rows, RowPlacement::Over, RowLayer::CurrentLine, over);
}
