//! UI elements: selection, indent guides

use crate::settings::*;
use crate::text_view::{DisplayLayout, InstancedText, RowRect, RowVertical};
use crate::types::*;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};
use bevy_instanced_text::{visible_buffer_range, HiddenLines, MonoCellWidth, TextWrap};
use bevy_instanced_text::{DisplayRow, SourceByte};
use bevy_instanced_text_editor::RopeBuffer;

/// Width in columns of `line`'s leading whitespace, tabs counted as
/// `tab_size`.
fn leading_indent_cols(line: ropey::RopeSlice<'_>, tab_size: usize) -> usize {
    let mut cols = 0;
    for c in line.chars() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += tab_size,
            _ => break,
        }
    }
    cols
}

type AutoScrollQuery<'w, 's> =
    Query<'w, 's, (EditorRenderView, ScrollTargetView), With<CodeEditor>>;

type SelectionHighlightQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        EditorRenderView,
        &'static SelectionState,
        &'static mut crate::display_map::RowDecorations,
        Option<&'static HiddenLines>,
        Option<&'static TextWrap>,
        Option<&'static bevy::text::TextCursorStyle>,
        Option<&'static bevy_instanced_text::TextSelectionColor>,
        &'static SelectionConfig,
    ),
    With<CodeEditor>,
>;

type SelectionDirtyEditorsQuery<'w, 's> = Query<
    'w,
    's,
    Entity,
    (
        With<CodeEditor>,
        Or<(
            Changed<SelectionState>,
            Changed<ScrollPosition>,
            Changed<ComputedNode>,
            Changed<InstancedText<RopeBuffer>>,
            Changed<FoldState>,
            Changed<DisplayLayout>,
            Changed<MonoCellWidth>,
            Changed<bevy_instanced_text::TextSelectionColor>,
            Changed<bevy::text::TextCursorStyle>,
        )>,
    ),
>;

type WhitespaceMarkersQuery<'w, 's> = Query<
    'w,
    's,
    (
        EditorRenderView,
        Option<&'static HiddenLines>,
        Option<&'static TextWrap>,
        crate::settings::EditorColors,
        &'static RenderSettings,
        &'static SelectionState,
        &'static Indentation,
        &'static mut crate::display_map::RowDecorations,
    ),
    With<CodeEditor>,
>;

/// Push selection rectangles for all cursors.
///
/// Selections render as paint-time underlay rects (below the text),
/// not as separate `Sprite` entities, so the engine's renderer paints them
/// in the same draw call as the glyphs.
///
/// Visible-window clipped: a selection covering the entire 150k-line buffer
/// only emits rects for the ~50 lines actually on screen. The selection
/// itself still spans the whole buffer (kept by `SelectionState`); we just
/// don't paint rects we can't see. Without this clip, Cmd+A on a big file
/// allocates 150k `RowRect`s every frame and hangs the editor for
/// seconds.
///
/// Change-detection gated: idle frames do nothing.
pub(crate) fn update_selection_highlight(
    mut editor_query: SelectionHighlightQuery,
    dirty_editors: SelectionDirtyEditorsQuery,
    input_focus: Res<bevy::input_focus::InputFocus>,
) {
    // With Bevy's `TextCursorStyle` the selection colour follows focus.
    let focus_changed = input_focus.is_changed();
    let dirty: std::collections::HashSet<Entity> = dirty_editors.iter().collect();
    if dirty.is_empty() && !focus_changed {
        return;
    }

    for (
        editor_entity,
        rv,
        sel,
        mut rows,
        hidden,
        wrap,
        cursor_style,
        selection_color,
        selection_cfg,
    ) in editor_query.iter_mut()
    {
        if !dirty.contains(&editor_entity) && !(focus_changed && cursor_style.is_some()) {
            continue;
        }
        let selection_color = bevy_instanced_text::selection_color(
            cursor_style,
            selection_color,
            input_focus.get() == Some(editor_entity),
        );
        let mut new_rects = Vec::new();

        let m = rv.metrics();
        let Some(layout) = rv.layout else {
            crate::display_map::set_row_layer(
                &mut rows,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::Selection,
                new_rects,
            );
            continue;
        };

        // Visible buffer-line window. Selections are clipped to this band so
        // a multi-thousand-line selection doesn't allocate per-line rects for
        // off-viewport rows.
        let wrap_cfg = wrap.copied().unwrap_or_default();
        let visible = visible_buffer_range(
            &**rv.buffer,
            bevy_instanced_text::ViewportScroll {
                scroll_y: rv.scroll.y,
                viewport_height: m.viewport_height,
                text_area_top: m.text_area_top,
                line_height: m.line_height,
                char_width: m.char_width,
            },
            wrap_cfg,
            hidden,
        );
        if visible.start >= visible.end {
            crate::display_map::set_row_layer(
                &mut rows,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::Selection,
                new_rects,
            );
            continue;
        }

        // Collect (start_char, end_char) for every active selection range. The
        // SelectionCollection is the single source of truth — emit one rect-set
        // per non-empty selection.
        let selections: Vec<(usize, usize)> = sel
            .selections
            .iter()
            .filter(|s| s.has_selection())
            .map(|s| (s.start().0, s.end().0))
            .collect();

        for (start, end) in selections {
            let sel_start_line = rv.buffer.char_to_line(start);
            let sel_end_line = rv.buffer.char_to_line(end);

            // Iterate only the part of the selection that overlaps the
            // visible window. Off-viewport portions still exist in
            // `SelectionState` — we just don't emit rects for them.
            let iter_start = sel_start_line.max(visible.start);
            let iter_end = sel_end_line.min(visible.end.saturating_sub(1));
            if iter_start > iter_end {
                continue;
            }

            for line_idx in iter_start..=iter_end {
                let line_start_char = rv.buffer.line_to_char(line_idx);
                let line = rv.buffer.line(line_idx);
                let line_chars = line.len_chars();

                let sel_start_col = if line_idx == sel_start_line {
                    start - line_start_char
                } else {
                    0
                };
                let sel_end_col = if line_idx == sel_end_line {
                    end - line_start_char
                } else {
                    line_chars
                };
                if sel_start_col >= sel_end_col {
                    continue;
                }

                let s_byte = line.slice(..sel_start_col.min(line_chars)).len_bytes();
                let e_byte = line.slice(..sel_end_col.min(line_chars)).len_bytes();

                push_selection_for_buffer_range(
                    SelSpan {
                        s_byte,
                        e_byte,
                        sel_start_col,
                        sel_end_col,
                        is_last_buffer_line: line_idx == sel_end_line,
                    },
                    &RowMap { layout, line_idx },
                    m.char_width,
                    selection_color,
                    selection_cfg.rounded_selection,
                    &mut new_rects,
                );
            }
        }
        crate::display_map::set_row_layer(
            &mut rows,
            crate::display_map::RowPlacement::Under,
            crate::display_map::RowLayer::Selection,
            new_rects,
        );
    }
}

/// One buffer line's slice of a selection: the byte range, the matching
/// char range (used as a fallback when shaping is unavailable), and a flag
/// marking whether this line is the *last* line of the multi-line selection
/// (the only line that must end at the actual end-x rather than extending to
/// the row's right edge).
struct SelSpan {
    s_byte: usize,
    e_byte: usize,
    sel_start_col: usize,
    sel_end_col: usize,
    is_last_buffer_line: bool,
}

/// Read-only context for mapping `(buffer_row, byte)` → `(display_row, byte_in_row)`.
struct RowMap<'a> {
    layout: &'a DisplayLayout,
    line_idx: usize,
}

impl RowMap<'_> {
    /// Resolve `(display_row, byte_in_row)` for a byte offset within the
    /// buffer line. A byte on a row above the layout window snaps to the
    /// start of the line's first laid-out row, so a wrapped line that is
    /// only partly on screen still gets its visible rows; `None` when none
    /// of the line is laid out (off screen or folded away).
    fn locate(&self, byte_in_line: usize) -> Option<(DisplayRow, SourceByte)> {
        crate::text_view::locate_in_layout(self.layout, self.line_idx, byte_in_line).or_else(|| {
            self.layout
                .lines
                .iter()
                .find(|r| r.buffer_row.as_usize() == self.line_idx)
                .filter(|r| r.buffer_byte_offset.0 > byte_in_line)
                .map(|r| (r.display_row, SourceByte::ZERO))
        })
    }
}

/// Push selection rects for one buffer line's slice. With wrap on, the slice
/// may span multiple display rows; emit one rect per row, extending non-final
/// rows to the row's right edge so the selection band looks continuous.
///
/// The `char_width` fallbacks only apply to rows the layout holds but has
/// not shaped.
fn push_selection_for_buffer_range(
    span: SelSpan,
    rows: &RowMap<'_>,
    char_width: f32,
    color: Color,
    rounded: bool,
    out: &mut Vec<RowRect>,
) {
    let (Some((start_row, start_byte_in_row)), Some((end_row, end_byte_in_row))) =
        (rows.locate(span.s_byte), rows.locate(span.e_byte))
    else {
        return;
    };
    let layout = rows.layout;

    let start_x = layout
        .x_at_byte(start_row, start_byte_in_row)
        .unwrap_or(span.sel_start_col as f32 * char_width);
    // Right edge uses `x_after_source_range` (when start and end are on
    // the same row): if a virtual span — an inlay hint, autosuggest ghost
    // text — is anchored at `end_byte`, `x_at_byte(end_byte)` would jump
    // past it and the selection would visually engulf the virtual
    // decoration. Same-row branch only; multi-row selections fall back to
    // the row-end helper below.
    let end_x_resolved = if start_row == end_row {
        layout.x_after_source_range(end_row, start_byte_in_row, end_byte_in_row)
    } else {
        layout.x_at_byte(end_row, end_byte_in_row)
    }
    .unwrap_or(span.sel_end_col as f32 * char_width);
    // Width fallback for unshaped rows: use the selection extent in chars.
    let end_chars_fallback = span.sel_end_col as f32 * char_width;
    let row_end_or_chars = |row: DisplayRow| -> f32 {
        crate::text_view::row_text_end(layout, row).unwrap_or(end_chars_fallback)
    };
    // Non-final-line rows extend to the row's text-end so the selection
    // hugs the actual text instead of filling the row to the viewport edge.
    let trailing_x = if span.is_last_buffer_line {
        end_x_resolved
    } else {
        row_end_or_chars(end_row)
    };

    let corners = if rounded {
        bevy_instanced_text::CornerRadii::uniform(2.0)
    } else {
        bevy_instanced_text::CornerRadii::ZERO
    };

    if start_row == end_row {
        out.push(selection_rect(
            start_row,
            start_x..trailing_x,
            color,
            corners,
        ));
        return;
    }

    let start_row_end = row_end_or_chars(start_row).max(start_x + char_width);
    out.push(selection_rect(
        start_row,
        start_x..start_row_end,
        color,
        corners,
    ));
    for r in (start_row.0 + 1)..end_row.0 {
        let r = DisplayRow(r);
        let r_end = row_end_or_chars(r).max(char_width);
        out.push(selection_rect(r, 0.0..r_end, color, corners));
    }
    out.push(selection_rect(end_row, 0.0..trailing_x, color, corners));
}

fn selection_rect(
    display_row: DisplayRow,
    x_range: std::ops::Range<f32>,
    color: Color,
    corners: bevy_instanced_text::CornerRadii,
) -> RowRect {
    RowRect {
        display_row,
        horizontal: x_range.into(),
        vertical: RowVertical::GlyphBand,
        color,
        corners,
    }
}

/// Push a 1-px vertical `RowRect` per indent level per
/// visible row, so the engine paints indent guides in the same draw
/// call as the glyphs.
pub(crate) fn update_indent_guides(
    mut editor_query: Query<
        (
            EditorRenderView,
            crate::settings::EditorColors,
            &mut crate::display_map::RowDecorations,
            &Guides,
            &Indentation,
        ),
        With<CodeEditor>,
    >,
) {
    for (rv, theme, mut guide_rects, guides, indentation) in editor_query.iter_mut() {
        let theme = theme.palette();
        if !guides.indentation {
            crate::display_map::set_row_layer(
                &mut guide_rects,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::IndentGuides,
                Vec::new(),
            );
            continue;
        }

        let Some(layout) = rv.layout else {
            continue;
        };
        let indent_size = (indentation.tab_size as usize).max(1);

        let mut new_rects: Vec<RowRect> = Vec::new();
        for row in layout.lines.iter() {
            let buffer_line = row.buffer_row.as_usize();
            if buffer_line >= rv.buffer.len_lines() {
                continue;
            }
            let indent_levels =
                leading_indent_cols(rv.buffer.line(buffer_line), indent_size) / indent_size;
            // Rect x is relative to the row's `x_offset`, which insets
            // wrap continuation rows; subtract it so guides stay on their
            // columns.
            for level in 0..indent_levels {
                let x = (level * indent_size) as f32 * layout.char_width - row.x_offset;
                if x < 0.0 {
                    continue;
                }
                new_rects.push(RowRect {
                    display_row: row.display_row,
                    horizontal: (x..(x + 1.0)).into(),
                    vertical: RowVertical::FullRow,
                    color: theme.indent_guide,
                    corners: bevy_instanced_text::CornerRadii::ZERO,
                });
            }
        }

        crate::display_map::set_row_layer(
            &mut guide_rects,
            crate::display_map::RowPlacement::Under,
            crate::display_map::RowLayer::IndentGuides,
            new_rects,
        );
    }
}

/// Push a 1-px vertical `RowRect` per ruler column per visible row.
pub(crate) fn update_rulers(
    mut editor_query: Query<
        (
            EditorRenderView,
            crate::settings::EditorColors,
            &mut crate::display_map::RowDecorations,
            &Rulers,
        ),
        With<CodeEditor>,
    >,
) {
    for (rv, theme, mut ruler_rects, rulers) in editor_query.iter_mut() {
        let theme = theme.palette();
        if rulers.0.is_empty() {
            crate::display_map::set_row_layer(
                &mut ruler_rects,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::Rulers,
                Vec::new(),
            );
            continue;
        }

        let Some(layout) = rv.layout else {
            continue;
        };

        let mut new_rects: Vec<RowRect> = Vec::new();
        for row in layout.lines.iter() {
            for ruler in &rulers.0 {
                let x = ruler.column as f32 * layout.char_width - row.x_offset;
                new_rects.push(RowRect {
                    display_row: row.display_row,
                    horizontal: (x..(x + 1.0)).into(),
                    vertical: RowVertical::FullRow,
                    color: ruler.color.unwrap_or(theme.indent_guide),
                    corners: bevy_instanced_text::CornerRadii::ZERO,
                });
            }
        }

        crate::display_map::set_row_layer(
            &mut ruler_rects,
            crate::display_map::RowPlacement::Under,
            crate::display_map::RowLayer::Rulers,
            new_rects,
        );
    }
}

/// Push a 1-px-tall underline at the bottom of every folded region's
/// visible (placeholder) row when `Folding::highlight` is enabled.
///
/// The underline spans the full viewport width so the band reads as a
/// continuous boundary even when the folded line is short.
pub(crate) fn update_fold_highlights(
    mut editor_query: Query<
        (
            EditorRenderView,
            crate::settings::EditorColors,
            &mut crate::display_map::RowDecorations,
            &Folding,
        ),
        With<CodeEditor>,
    >,
) {
    for (rv, theme, mut fold_rects, folding) in editor_query.iter_mut() {
        let theme = theme.palette();
        if !folding.highlight {
            crate::display_map::set_row_layer(
                &mut fold_rects,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::FoldBand,
                Vec::new(),
            );
            continue;
        }

        let folded_regions: Vec<usize> = rv
            .fold
            .regions
            .iter()
            .filter(|r| r.is_folded)
            .map(|r| r.start_line)
            .collect();

        if folded_regions.is_empty() {
            crate::display_map::set_row_layer(
                &mut fold_rects,
                crate::display_map::RowPlacement::Under,
                crate::display_map::RowLayer::FoldBand,
                Vec::new(),
            );
            continue;
        }

        let m = rv.metrics();

        let mut new_rects: Vec<RowRect> = Vec::with_capacity(folded_regions.len());
        let Some(layout) = rv.layout else {
            continue;
        };
        for start_line in folded_regions {
            // The placeholder line's last display row (it may wrap).
            let line_end = rv.buffer.line(start_line).len_bytes();
            let Some((display_row, _)) =
                crate::text_view::locate_in_layout(layout, start_line, line_end)
            else {
                continue;
            };
            new_rects.push(RowRect {
                display_row,
                horizontal: (0.0..m.viewport_width).into(),
                vertical: RowVertical::GlyphBand,
                color: theme.fold_background,
                corners: bevy_instanced_text::CornerRadii::ZERO,
            });
        }

        crate::display_map::set_row_layer(
            &mut fold_rects,
            crate::display_map::RowPlacement::Under,
            crate::display_map::RowLayer::FoldBand,
            new_rects,
        );
    }
}

/// Push tiny `RowRect`s marking whitespace characters according to
/// [`RenderWhitespace`]. Spaces render as a centered dot (narrow x range,
/// `Caret { 0.15 }` vertical), tabs as a thin horizontal bar through the
/// row's midline.
///
/// Modes:
/// - `None`: no markers.
/// - `Boundary`: leading whitespace and trailing whitespace on each line.
/// - `Selection`: only whitespace inside the active selection range(s).
/// - `Trailing`: only trailing whitespace on each line.
/// - `All`: every whitespace character.
///
/// Tab columns are computed by walking the line and snapping to the next
/// `indentation.tab_size` boundary so the marker bar spans the actual
/// tab-stop width, not a fixed char cell.
pub(crate) fn update_whitespace_markers(mut editor_query: WhitespaceMarkersQuery) {
    for (rv, hidden, bounds, theme, render, sel, indentation, mut rects) in editor_query.iter_mut()
    {
        let theme = theme.palette();
        if matches!(render.render_whitespace, RenderWhitespace::None) {
            crate::display_map::set_row_layer(
                &mut rects,
                crate::display_map::RowPlacement::Over,
                crate::display_map::RowLayer::Whitespace,
                Vec::new(),
            );
            continue;
        }

        let m = rv.metrics();
        let wrap_cfg = bounds.copied().unwrap_or_default();
        let visible = visible_buffer_range(
            &**rv.buffer,
            bevy_instanced_text::ViewportScroll {
                scroll_y: rv.scroll.y,
                viewport_height: m.viewport_height,
                text_area_top: m.text_area_top,
                line_height: m.line_height,
                char_width: m.char_width,
            },
            wrap_cfg,
            hidden,
        );

        let tab_size = indentation.tab_size.max(1) as usize;

        let mut sel_ranges: Vec<(usize, usize)> = Vec::new();
        if matches!(render.render_whitespace, RenderWhitespace::Selection) {
            sel_ranges = sel
                .selections
                .iter()
                .filter(|s| s.has_selection())
                .map(|s| (s.start().0, s.end().0))
                .collect();
            if sel_ranges.is_empty() {
                crate::display_map::set_row_layer(
                    &mut rects,
                    crate::display_map::RowPlacement::Over,
                    crate::display_map::RowLayer::Whitespace,
                    Vec::new(),
                );
                continue;
            }
        }

        let mut new_rects: Vec<RowRect> = Vec::new();

        let Some(layout) = rv.layout else {
            continue;
        };
        if visible.start < visible.end {
            for buffer_line in visible.start..visible.end {
                let line = rv.buffer.line(buffer_line);
                let line_start_char = rv.buffer.line_to_char(buffer_line);
                let line_chars = line.len_chars();
                if line_chars == 0 {
                    continue;
                }

                let chars: Vec<char> = line.chars().collect();
                let trim_end_col = line_trim_end_col(&chars);
                let leading_end_col = line_leading_ws_end_col(&chars);

                let mut visual_col = 0usize;
                let mut byte = 0usize;
                for (col, ch) in chars.iter().enumerate() {
                    if *ch == '\n' || *ch == '\r' {
                        break;
                    }
                    let ch_byte = byte;
                    byte += ch.len_utf8();
                    let is_space = *ch == ' ';
                    let is_tab = *ch == '\t';
                    if !is_space && !is_tab {
                        visual_col += 1;
                        continue;
                    }
                    let tab_advance = if is_tab {
                        tab_size - (visual_col % tab_size)
                    } else {
                        1
                    };
                    let show = match render.render_whitespace {
                        RenderWhitespace::None => false,
                        RenderWhitespace::All => true,
                        RenderWhitespace::Trailing => col >= trim_end_col,
                        RenderWhitespace::Boundary => col < leading_end_col || col >= trim_end_col,
                        RenderWhitespace::Selection => {
                            let abs = line_start_char + col;
                            sel_ranges.iter().any(|(s, e)| abs >= *s && abs < *e)
                        }
                    };
                    // Where the layout drew this char: wrap- and fold-aware,
                    // tab stops included. `None`: folded away or off screen.
                    let placed = show
                        .then(|| crate::text_view::locate_in_layout(layout, buffer_line, ch_byte))
                        .flatten()
                        .and_then(|(row, b)| Some((row, b, layout.x_at_byte(row, b)?)));
                    if let Some((display_row, byte_in_row, x_start)) = placed {
                        if is_space {
                            let dot_half = (m.char_width * 0.07).max(0.4);
                            let center = x_start + m.char_width * 0.5;
                            new_rects.push(RowRect {
                                display_row,
                                horizontal: ((center - dot_half)..(center + dot_half)).into(),
                                vertical: RowVertical::Caret {
                                    height_fraction: 0.1,
                                },
                                color: theme.whitespace,
                                corners: bevy_instanced_text::CornerRadii::ZERO,
                            });
                        } else {
                            let x_end = layout
                                .x_at_byte(display_row, SourceByte(byte_in_row.0 + 1))
                                .filter(|&x| x > x_start)
                                .unwrap_or(x_start + tab_advance as f32 * m.char_width);
                            let pad = m.char_width * 0.25;
                            new_rects.push(RowRect {
                                display_row,
                                horizontal: ((x_start + pad)
                                    ..(x_end - pad).max(x_start + pad + 1.0))
                                    .into(),
                                vertical: RowVertical::Strikethrough { thickness: 0.8 },
                                color: theme.whitespace,
                                corners: bevy_instanced_text::CornerRadii::ZERO,
                            });
                        }
                    }
                    visual_col += tab_advance;
                }
            }
        }

        crate::display_map::set_row_layer(
            &mut rects,
            crate::display_map::RowPlacement::Over,
            crate::display_map::RowLayer::Whitespace,
            new_rects,
        );
    }
}

fn line_trim_end_col(chars: &[char]) -> usize {
    let mut end = chars.len();
    while end > 0 {
        let c = chars[end - 1];
        if c == '\n' || c == '\r' || c == ' ' || c == '\t' {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

fn line_leading_ws_end_col(chars: &[char]) -> usize {
    let mut col = 0usize;
    while col < chars.len() {
        let c = chars[col];
        if c == ' ' || c == '\t' {
            col += 1;
        } else {
            break;
        }
    }
    col
}

/// The cursor offset an editor last auto-scrolled to; auto-scroll runs
/// again only once the cursor leaves it.
#[derive(Component, Default, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct ScrolledToCursor(pub usize);

/// Run condition: auto-scroll only fires for editors that have moved their
/// cursor and aren't currently being mouse-dragged.
///
/// Drag suppression is per-entity (Component) — dragging in editor A no
/// longer blocks auto-scroll in editor B (the previous global Resource shape).
pub(crate) fn should_auto_scroll(
    editor_query: Query<
        (
            EditorBufferView,
            &CursorState,
            &ScrolledToCursor,
            Option<&bevy_instanced_text::widgets::PointerDragState>,
        ),
        With<CodeEditor>,
    >,
) -> bool {
    for (buf, cursor, scrolled_to, mouse_drag) in editor_query.iter() {
        if mouse_drag.is_some_and(|drag| drag.is_dragging()) {
            continue;
        }
        let cursor_pos = cursor.position.0.min(buf.buffer.len_chars());
        if cursor_pos != scrolled_to.0 {
            return true;
        }
    }
    false
}

pub(crate) fn auto_scroll_to_cursor(mut editor_query: AutoScrollQuery) {
    for (rv, mut scroll_target) in editor_query.iter_mut() {
        let cursor_pos = scroll_target.cursor.position.0.min(rv.buffer.len_chars());
        let m = rv.metrics();
        if m.viewport_height < 1.0 || m.line_height < 1.0 {
            scroll_target.scrolled_to.0 = cursor_pos;
            continue;
        }
        let line_index = rv.buffer.char_to_line(cursor_pos);
        let (cursor_content_y, exact) = cursor_content_y(&rv, cursor_pos, line_index);
        // An estimate runs again next frame, once the row is laid out.
        if exact {
            scroll_target.scrolled_to.0 = cursor_pos;
        }

        let mut target = if scroll_target.animator.target == Vec2::ZERO && rv.scroll.0 != Vec2::ZERO
        {
            rv.scroll.0
        } else {
            scroll_target.animator.target
        };
        let cursor_y = m.text_area_top - target.y + cursor_content_y;

        let margin_vertical = m.line_height * 2.0;
        let visible_top = margin_vertical;
        let visible_bottom = m.viewport_height - margin_vertical;

        let mut vertical_changed = true;
        if cursor_y < visible_top {
            target.y -= visible_top - cursor_y;
        } else if cursor_y > visible_bottom {
            target.y += cursor_y - visible_bottom;
        } else {
            vertical_changed = false;
        }

        if vertical_changed {
            let content_height = rv.layout.filter(|l| !l.lines.is_empty()).map_or(
                rv.buffer.len_lines() as f32 * m.line_height,
                DisplayLayout::total_content_height,
            );
            let max_scroll = (content_height - m.viewport_height + m.text_area_top).max(0.0);
            target.y = target.y.clamp(0.0, max_scroll);
        }

        // Soft-wrapped text never scrolls sideways.
        let wrap_on = scroll_target
            .text_layout
            .is_some_and(|l| l.linebreak != bevy::text::LineBreak::NoWrap);
        if wrap_on {
            target.x = 0.0;
        } else {
            let line_start = rv.buffer.line_to_char(line_index);
            let col_index = cursor_pos - line_start;
            let cursor_x = col_index as f32 * m.char_width;

            let margin_horizontal = scroll_target
                .scroll_cfg
                .reveal_horizontal_right_padding
                .max(m.char_width);
            let visible_left = target.x;
            let visible_right = target.x + m.viewport_width - m.text_area_left - margin_horizontal;

            if cursor_x < visible_left {
                target.x = cursor_x.max(0.0);
            } else if cursor_x > visible_right {
                target.x = cursor_x - (m.viewport_width - m.text_area_left - margin_horizontal);
            }

            let max_horizontal_scroll =
                (scroll_target.metrics.max_content_width - m.viewport_width).max(0.0);
            target.x = target.x.clamp(0.0, max_horizontal_scroll);
        }

        if !vertical_changed && (target.x - scroll_target.animator.target.x).abs() < f32::EPSILON {
            continue;
        }
        scroll_target.animator.target = target;
    }
}

/// Top of the cursor's display row in content coordinates (0 = first row,
/// scroll not applied), counting folded and wrapped rows.
///
/// Exact (`true`) while the row is laid out, or when nothing is laid out
/// yet. Otherwise the layout's row count is spread evenly over the buffer
/// lines, like upstream's caret reveal; scrolling there lays the row out, so
/// the next frame finds it exactly.
fn cursor_content_y(
    rv: &crate::settings::EditorRenderViewItem<'_, '_>,
    cursor_pos: usize,
    line_index: usize,
) -> (f32, bool) {
    let m = rv.metrics();
    // No layout yet (or an empty one): buffer lines × line height.
    let Some(layout) = rv.layout.filter(|l| !l.lines.is_empty()) else {
        return (line_index as f32 * m.line_height, true);
    };
    let line_start = rv.buffer.line_to_char(line_index);
    let byte_in_line = rv
        .buffer
        .line(line_index)
        .slice(..cursor_pos - line_start)
        .len_bytes();
    if let Some(row) = crate::text_view::locate_in_layout(layout, line_index, byte_in_line)
        .and_then(|(row, _)| layout.find_line(row))
    {
        // `y_top` is node-local: padding added, scroll subtracted.
        return (row.y_top + rv.scroll.y - m.text_area_top, true);
    }
    let lines = rv.buffer.len_lines().max(1) as u64;
    let estimated_row = line_index as u64 * u64::from(layout.total_display_rows) / lines;
    (estimated_row as f32 * layout.line_height, false)
}
