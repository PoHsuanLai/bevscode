//! Wezterm grid → `InstancedText<String>` (string buffer) + per-line `LineStyles`,
//! and the laid-out glyphs back onto the grid's cells.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};

use bevy::text::FontWeight;
use bevy_instanced_text::{
    BufferLine, DisplayLayout, FormattedSpan, InstancedText, LayoutRow, LineShape, LineStyles,
    TextColor, TextDecoration, TextStyle,
};
use wezterm_surface::SequenceNo;
use wezterm_term::Line as VtLine;

use crate::backend::{ColorAttribute, CursorVisibility, Intensity, Underline as VtUnderline};
use crate::text::{
    TerminalDefaultBackground, TerminalGridSnapshot, TerminalPalette, TerminalScreen,
    TerminalScrollFollow,
};

#[derive(Clone)]
struct CachedLine {
    text: String,
    runs: Vec<FormattedSpan>,
    cells: Option<Cells>,
}

/// Where each cell of a line begins: its byte in the line's text and its
/// column, then the text's end and the column after it. Only for a line whose
/// glyphs may not be one cell wide each (not all ASCII), and are in the order
/// of its cells (no right-to-left text).
type Cells = Arc<[(usize, usize)]>;

/// What the last rebuild of a view's text saw, so unchanged lines are
/// reused. One per view.
#[derive(Component, Default)]
pub(crate) struct RebuildCache {
    last_seqno: Option<SequenceNo>,
    last_rows: usize,
    last_cols: usize,
    last_total_lines: usize,
    lines: Vec<CachedLine>,
}

type SnapshotQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static TerminalScreen,
        &'static mut InstancedText<String>,
        &'static ComputedNode,
        crate::metrics::CellMetrics,
        &'static mut ScrollPosition,
        Ref<'static, TerminalPalette>,
        Ref<'static, TextColor>,
        Ref<'static, TerminalDefaultBackground>,
        &'static mut TerminalGridSnapshot,
        &'static mut TerminalScrollFollow,
        &'static mut crate::text::ScrollFollowState,
        &'static mut RebuildCache,
    ),
>;

pub(crate) fn sync_grid_snapshot(
    mut commands: Commands,
    mut q: SnapshotQuery,
    rem_size: Option<Res<bevy::text::RemSize>>,
) {
    let rem = crate::metrics::rem(&rem_size);
    for (
        entity,
        screen,
        mut buffer,
        computed,
        cell,
        mut scroll,
        palette,
        fg_color,
        bg_color,
        mut snapshot,
        mut follow,
        mut follow_state,
        mut cache_entry,
    ) in q.iter_mut()
    {
        let (_, line_height) = cell.resolve(rem);

        let term = screen.vt.lock();
        let grid = term.screen();
        let cols = grid.physical_cols;
        let rows = grid.physical_rows;
        let total_lines = grid.scrollback_rows();
        let scrollback_offset = total_lines.saturating_sub(rows);
        let seqno = term.current_seqno();
        // New colours restyle every line, the cached ones included.
        let recolored = palette.is_changed() || fg_color.is_changed() || bg_color.is_changed();
        let needs_rebuild =
            recolored || cache_entry.last_seqno != Some(seqno) || cache_entry.last_rows != rows;

        if !needs_rebuild {
            anchor_scroll_to_bottom(
                &mut scroll,
                computed,
                line_height,
                total_lines,
                &mut follow,
                &mut follow_state,
            );
            continue;
        }

        let cache_valid = !recolored
            && cache_entry.last_seqno.is_some()
            && cache_entry.last_cols == cols
            && cache_entry.last_total_lines == total_lines
            && cache_entry.lines.len() == total_lines;
        let prev_seqno = cache_entry.last_seqno.unwrap_or(0);

        let mut text = String::with_capacity(total_lines * (cols + 1));
        let mut by_line: bevy::platform::collections::HashMap<BufferLine, Vec<FormattedSpan>> =
            bevy::platform::collections::HashMap::with_capacity(total_lines);
        let mut next_lines: Vec<CachedLine> = Vec::with_capacity(total_lines);

        grid.for_each_phys_line(|phys_y, line| {
            if cache_valid && !line.changed_since(prev_seqno) {
                let cached = &cache_entry.lines[phys_y];
                text.push_str(&cached.text);
                text.push('\n');
                by_line.insert(BufferLine(phys_y as u32), cached.runs.clone());
                next_lines.push(cached.clone());
                return;
            }

            let shaped = shape_phys_line(line, cols, &palette, &fg_color, &bg_color);
            text.push_str(&shaped.text);
            text.push('\n');
            by_line.insert(BufferLine(phys_y as u32), shaped.runs.clone());
            next_lines.push(shaped);
        });

        if **buffer != text {
            **buffer = text;
        }

        // `LineStyles` is immutable: replace it whole.
        commands.entity(entity).insert(LineStyles::new(by_line));

        let cursor = term.cursor_pos();
        drop(term);

        snapshot.version = snapshot.version.wrapping_add(1);
        snapshot.cols = cols as u16;
        snapshot.rows = rows as u16;
        let cursor_row_in_buffer = scrollback_offset as u32 + cursor.y.max(0) as u32;
        let max_row = total_lines.saturating_sub(1) as u32;
        let max_col = (cols as u16).saturating_sub(1);
        snapshot.cursor_row = cursor_row_in_buffer.min(max_row);
        snapshot.cursor_col = (cursor.x as u16).min(max_col);
        snapshot.cursor_hidden = matches!(cursor.visibility, CursorVisibility::Hidden);

        cache_entry.last_seqno = Some(seqno);
        cache_entry.last_rows = rows;
        cache_entry.last_cols = cols;
        cache_entry.last_total_lines = total_lines;
        cache_entry.lines = next_lines;
        anchor_scroll_to_bottom(
            &mut scroll,
            computed,
            line_height,
            total_lines,
            &mut follow,
            &mut follow_state,
        );
    }
}

fn anchor_scroll_to_bottom(
    scroll: &mut ScrollPosition,
    computed: &ComputedNode,
    line_height: f32,
    total_lines: usize,
    follow: &mut TerminalScrollFollow,
    follow_state: &mut crate::text::ScrollFollowState,
) {
    if line_height <= 0.0 {
        return;
    }
    let inv = computed.inverse_scale_factor();
    let viewport_height = computed.size().y * inv;
    let text_area_top = computed.content_inset().min_inset.y * inv;
    let visible_rows = ((viewport_height - text_area_top) / line_height)
        .floor()
        .max(0.0) as usize;
    let hidden_rows = total_lines.saturating_sub(visible_rows);
    let max_scroll = hidden_rows as f32 * line_height;
    let stick_threshold = line_height;

    if (scroll.y - follow_state.last_applied_target).abs() > 0.5 {
        follow.stick_to_bottom = max_scroll - scroll.y <= stick_threshold;
    }

    if follow.stick_to_bottom || max_scroll - scroll.y <= stick_threshold {
        follow.stick_to_bottom = true;
        scroll.y = max_scroll;
        follow_state.last_applied_target = max_scroll;
    } else {
        follow_state.last_applied_target = scroll.y;
    }
}

fn shape_phys_line(
    line: &VtLine,
    cols: usize,
    palette: &TerminalPalette,
    fg: &TextColor,
    bg: &TerminalDefaultBackground,
) -> CachedLine {
    let mut line_text = String::with_capacity(cols);
    let mut cells: Vec<(usize, usize)> = Vec::new();
    let mut end_col = 0;
    // The last cell wasn't plain ASCII, so its run is its own.
    let mut after_wide = false;
    // Its glyphs are drawn in another order than its cells come in, so they
    // stay as they were laid out, in whole runs.
    let right_to_left = line
        .visible_cells()
        .any(|cell| cell.str().chars().any(is_right_to_left));
    let mut runs: Vec<FormattedSpan> = Vec::new();
    let mut current: Option<(TextStyle, String)> = None;

    for cell in line.visible_cells() {
        // All of the cell: a letter with its accents, a joined emoji.
        let cell_str = match cell.str() {
            "" => " ",
            text => text,
        };
        let wide = !right_to_left && !cell_str.is_ascii();
        cells.push((line_text.len(), cell.cell_index()));
        end_col = cell.cell_index() + cell.width();
        line_text.push_str(cell_str);

        let attrs = cell.attrs();
        let fg_color = resolve_color(attrs.foreground(), palette, fg, bg, true);
        let bg_color = match attrs.background() {
            ColorAttribute::Default => None,
            other => Some(resolve_color(other, palette, fg, bg, false)),
        };

        let mut run_proto = TextStyle::fg(fg_color);
        if let Some(bg) = bg_color {
            run_proto = run_proto.with_bg(bg);
        }
        match attrs.intensity() {
            Intensity::Bold => run_proto = run_proto.with_weight(FontWeight::BOLD),
            Intensity::Half => run_proto = run_proto.with_weight(FontWeight::LIGHT),
            Intensity::Normal => {}
        }
        if attrs.italic() {
            run_proto = run_proto.italic();
        }
        let mut decoration = TextDecoration::empty();
        if !matches!(attrs.underline(), VtUnderline::None) {
            decoration |= TextDecoration::UNDERLINE;
        }
        if attrs.strikethrough() {
            decoration |= TextDecoration::STRIKETHROUGH;
        }
        run_proto = run_proto.with_decoration(decoration);

        match current.as_mut() {
            // A cell whose glyph may not be a cell wide starts a run, and so
            // does the one after it: bold and italic runs are shaped again
            // one by one, each from where it starts.
            Some((prev, buf)) if !wide && !after_wide && style_run_matches(prev, &run_proto) => {
                buf.push_str(cell_str)
            }
            _ => {
                if let Some((style, buf)) = current.take() {
                    runs.push(FormattedSpan::new(buf, style));
                }
                current = Some((run_proto, cell_str.to_string()));
            }
        }
        after_wide = wide;
    }
    for col in end_col..cols {
        cells.push((line_text.len(), col));
        line_text.push(' ');
    }
    cells.push((line_text.len(), end_col.max(cols)));
    if let Some((style, buf)) = current.take() {
        runs.push(FormattedSpan::new(buf, style));
    }
    let cells = (!right_to_left && !line_text.is_ascii()).then(|| cells.into());
    CachedLine {
        text: line_text,
        runs,
        cells,
    }
}

/// Whether `c` is in a right-to-left script's block (Hebrew, Arabic and
/// their neighbours) or its presentation forms.
fn is_right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'
        | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

/// Put laid-out glyphs on the grid's cells. A wide character, an emoji or a
/// symbol from another font isn't a whole number of cells wide, and would
/// shift the rest of its row off the grid (and the caret, which is on it).
/// Drawing, selecting and clicking all read the positions from here.
pub(crate) fn place_glyphs_on_cells(
    mut views: Query<(&RebuildCache, &mut DisplayLayout), Changed<DisplayLayout>>,
) {
    for (cache, mut layout) in &mut views {
        let cells_of = |row: &LayoutRow| {
            let line = cache.lines.get(row.buffer_row.0 as usize)?;
            // A row laid out from other text (a frame behind) is left alone.
            // The layout has the line's runs, without the blanks after them.
            let same = line.text.starts_with(row.text.trim_end_matches('\n'));
            line.cells.as_ref().filter(|_| same)
        };
        if !layout.lines.iter().any(|row| cells_of(row).is_some()) {
            continue;
        }
        // Bypassed: the layout has changed already, for whoever reads it next.
        let layout = layout.bypass_change_detection();
        let cell_width = layout.char_width;
        for row in Arc::make_mut(&mut layout.lines) {
            if let (Some(cells), Some(shape)) = (cells_of(row), row.shape.as_mut()) {
                place_row(Arc::make_mut(shape), row.text.len(), cells, cell_width);
            }
        }
    }
}

/// Each cell's first glyph goes to its column; the cell's others keep their
/// distance to it. The row ends where the cell after its `text_len` bytes
/// begins.
fn place_row(shape: &mut LineShape, text_len: usize, cells: &[(usize, usize)], cell_width: f32) {
    let mut placed: Option<(usize, f32)> = None;
    for glyph in &mut shape.glyphs {
        let after = cells.partition_point(|&(byte, _)| byte <= glyph.byte_index.0);
        let Some(&(_, col)) = after.checked_sub(1).and_then(|cell| cells.get(cell)) else {
            continue;
        };
        let shift = match placed {
            Some((cell, shift)) if cell == after => shift,
            _ => col as f32 * cell_width - glyph.x,
        };
        placed = Some((after, shift));
        glyph.x += shift;
    }
    if let Some(&(_, end)) = cells.iter().find(|&&(byte, _)| byte >= text_len) {
        shape.width = end as f32 * cell_width;
    }
}

fn style_run_matches(a: &TextStyle, b: &TextStyle) -> bool {
    a == b
}

fn resolve_color(
    color: ColorAttribute,
    palette: &TerminalPalette,
    fg: &TextColor,
    bg: &TerminalDefaultBackground,
    is_fg: bool,
) -> Color {
    match color {
        ColorAttribute::Default => {
            if is_fg {
                **fg
            } else {
                **bg
            }
        }
        ColorAttribute::PaletteIndex(idx) => {
            if (idx as usize) < palette.ansi.len() {
                palette.ansi[idx as usize]
            } else {
                indexed_to_color(idx)
            }
        }
        ColorAttribute::TrueColorWithPaletteFallback(color, _)
        | ColorAttribute::TrueColorWithDefaultFallback(color) => {
            Color::srgba(color.0, color.1, color.2, color.3)
        }
    }
}

fn indexed_to_color(idx: u8) -> Color {
    if idx < 16 {
        return Color::srgb(0.5, 0.5, 0.5);
    }
    if idx < 232 {
        let n = idx - 16;
        let r = (n / 36) % 6;
        let g = (n / 6) % 6;
        let b = n % 6;
        let to_f = |c: u8| {
            if c == 0 {
                0.0
            } else {
                (40.0 * c as f32 + 55.0) / 255.0
            }
        };
        return Color::srgb(to_f(r), to_f(g), to_f(b));
    }
    let step = idx - 232;
    let v = (8.0 + 10.0 * step as f32) / 255.0;
    Color::srgb(v, v, v)
}
