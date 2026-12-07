use bevy::prelude::*;
use bevy::ui::ComputedNode;
use bevy_instanced_text::MonoCellWidth;

use crate::backend;
use crate::text::TerminalScreen;

pub const MIN_COLS: u16 = 2;
pub const MIN_ROWS: u16 = 1;

/// Convert a computed node + cell dimensions into a (cols, rows) cell count, or `None`
/// if the viewport hasn't been laid out yet (zero-area).
pub fn cells_from_viewport(
    computed: &ComputedNode,
    char_width: f32,
    line_height: f32,
) -> Option<(u16, u16)> {
    let inv = computed.inverse_scale_factor();
    let usable_w = (computed.size().x * inv - computed.content_inset().min_inset.x * inv).max(0.0);
    let usable_h = (computed.size().y * inv - computed.content_inset().min_inset.y * inv).max(0.0);
    if usable_w <= 0.0 || usable_h <= 0.0 || char_width <= 0.0 || line_height <= 0.0 {
        return None;
    }
    let cols = (usable_w / char_width).floor() as u16;
    let rows = (usable_h / line_height).floor() as u16;
    Some((cols, rows))
}

/// The VT size for a `cols` × `rows` grid of `char_width` × `line_height`
/// logical-pixel cells on a node whose `ComputedNode::inverse_scale_factor`
/// is `inverse_scale`. Pixel sizes are physical (what xterm reports), and
/// `dpi` is 72 × the scale factor, the basis wezterm's cell-size report
/// divides by. Read from the node, not a window, so it holds on any render
/// target (B8: it read `PrimaryWindow` and truncated 1.5 to 1).
pub(crate) fn terminal_size(
    cols: u16,
    rows: u16,
    char_width: f32,
    line_height: f32,
    inverse_scale: f32,
) -> backend::TerminalSize {
    let scale = if inverse_scale > 0.0 {
        1.0 / inverse_scale
    } else {
        1.0
    };
    let cell_w = (char_width * scale).round().max(1.0) as usize;
    let cell_h = (line_height * scale).round().max(1.0) as usize;
    backend::TerminalSize {
        cols: cols as usize,
        rows: rows as usize,
        pixel_width: cols as usize * cell_w,
        pixel_height: rows as usize * cell_h,
        dpi: (72.0 * scale).round() as u32,
    }
}

#[derive(bevy::ecs::query::QueryData)]
#[query_data(mutable)]
pub(crate) struct TerminalSizeRow {
    computed: &'static ComputedNode,
    cell: crate::metrics::CellMetrics,
    screen: &'static mut TerminalScreen,
}

type TerminalSizeChanged = Or<(Changed<ComputedNode>, Changed<MonoCellWidth>)>;

pub(crate) fn sync_terminal_size(
    mut q: Query<TerminalSizeRow, TerminalSizeChanged>,
    rem_size: Option<Res<bevy::text::RemSize>>,
) {
    let rem = crate::metrics::rem(&rem_size);

    for mut row in q.iter_mut() {
        let computed = row.computed;
        let (char_width, line_height) = row.cell.resolve(rem);
        let screen = &mut row.screen;
        let Some((raw_cols, raw_rows)) = cells_from_viewport(computed, char_width, line_height)
        else {
            continue;
        };
        let cols = raw_cols.max(MIN_COLS);
        let rows = raw_rows.max(MIN_ROWS);

        let new_size = terminal_size(
            cols,
            rows,
            char_width,
            line_height,
            computed.inverse_scale_factor(),
        );
        if screen.size == new_size {
            continue;
        }

        screen.vt.lock().resize(new_size);
        screen.size = new_size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B8: a 1.5 scale factor was truncated to 1, and pixel sizes were
    /// logical.
    #[test]
    fn a_fractional_scale_factor_sizes_the_grid_in_physical_pixels() {
        let size = terminal_size(80, 24, 8.0, 16.0, 1.0 / 1.5);
        assert_eq!(size.dpi, 108);
        assert_eq!((size.pixel_width, size.pixel_height), (80 * 12, 24 * 24));
        let size = terminal_size(80, 24, 8.0, 16.0, 1.0);
        assert_eq!((size.dpi, size.pixel_width), (72, 640));
    }
}
