//! Editor-side text-view module.
//!
//! The generic text-view types live in [`bevy_instanced_text`] and the rope
//! content in [`bevy_instanced_text_editor`]; they are re-exported here so
//! `crate::text_view::…` stays the editor's single import point for them.

pub use bevy_instanced_text::{
    ContentMetrics, DisplayLayout, InstancedText, RowRect, RowVertical, TextOverlays, TextUnderlays,
};

pub use bevy_instanced_text_editor::{copy_selection, RopeBuffer};

use bevy::math::Vec2;
use bevy_instanced_text::{
    DisplayRow, HitTestMetrics, LayoutRow, MonoCellWidth, SourceByte, TextContent,
};

/// Where byte `byte_in_line` of `buffer_line` is drawn: its laid-out
/// `(display row, byte within the row)`, or `None` when that part of the line
/// is outside the layout window (off screen, or hidden by a fold). The
/// renderer drops anything placed on a row the layout doesn't hold, so callers
/// skip those.
pub fn locate_in_layout(
    layout: &DisplayLayout,
    buffer_line: usize,
    byte_in_line: usize,
) -> Option<(DisplayRow, SourceByte)> {
    layout.buffer_to_display(buffer_line as u32, SourceByte(byte_in_line))
}

/// The right edge of `row`'s text, if the row is laid out.
pub fn row_text_end(layout: &DisplayLayout, row: DisplayRow) -> Option<f32> {
    layout
        .find_line(row)
        .and_then(|line| layout.x_at_byte(row, SourceByte(line.text.len())))
}

/// Whether node-local `local_pos` is past the text: right of the end of
/// the row under it, or below the last row. Nothing is under the pointer
/// there (VS Code shows no hover), though a click still lands on the
/// row's end. `text_area_left` is the node's content inset and `scroll_x`
/// its horizontal scroll, in logical px.
pub fn is_past_text(
    layout: &DisplayLayout,
    local_pos: Vec2,
    text_area_left: f32,
    scroll_x: f32,
) -> bool {
    let Some(row) = row_at_y(layout, local_pos.y) else {
        return layout
            .lines
            .last()
            .is_some_and(|last| local_pos.y >= last.y_top);
    };
    let Some(end) = row_text_end(layout, row.display_row) else {
        return false;
    };
    local_pos.x - text_area_left + scroll_x - row.x_offset > end
}

/// The laid-out row painted at node-local `local_y` (the space
/// `input::mouse::hit_to_local_px` returns; `LayoutRow::y_top` already
/// includes padding and scroll). `None` above the first or below the last
/// laid-out row.
pub fn row_at_y(layout: &DisplayLayout, local_y: f32) -> Option<&LayoutRow> {
    let idx = layout.lines.partition_point(|l| l.y_top <= local_y);
    let row = layout.lines.get(idx.checked_sub(1)?)?;
    let height = row.line_height.unwrap_or(layout.line_height);
    (local_y < row.y_top + height).then_some(row)
}

/// The char offset under node-local `local_pos`, through upstream's
/// fold-, wrap- and row-height-aware hit test.
///
/// `text_area_origin` is the node's content inset (the editor pads its text
/// to make room for the gutter), in logical px.
pub fn char_at_local_pos<T: TextContent>(
    local_pos: Vec2,
    content: &T,
    layout: Option<&DisplayLayout>,
    text_area_origin: Vec2,
    scroll: Vec2,
    fallback_line_height: f32,
    fallback_cell_width: f32,
) -> usize {
    let metrics = HitTestMetrics {
        text_area_origin,
        scroll,
        line_height: layout.map_or(fallback_line_height, |l| l.line_height),
        cell_width: layout.map_or(fallback_cell_width, |l| l.char_width),
        justify: bevy::text::Justify::Left,
        content_width: 0.0,
    };
    bevy_instanced_text::local_pos_to_char_offset(local_pos, content, layout, metrics).0
}

/// Font size, in logical pixels, that an unmeasured cell width resolves
/// against. Matches the editor's starting [`MonoCellWidth`].
pub const DEFAULT_CELL_FONT_PX: f32 = 14.0;

/// An editor's cell pitch in logical pixels.
///
/// The editor measures its font and stores the advance as
/// [`MonoCellWidth::Px`]; until then the width is `0.6 em` of
/// [`DEFAULT_CELL_FONT_PX`].
pub trait CellPx {
    /// The cell pitch in logical pixels.
    fn px(&self) -> f32;
}

impl CellPx for MonoCellWidth {
    fn px(&self) -> f32 {
        self.resolve(DEFAULT_CELL_FONT_PX)
    }
}

/// `line_height` resolved against `font_size`, in logical pixels.
///
/// Viewport- and rem-relative sizes resolve against
/// [`bevy_instanced_text::FALLBACK_VIEWPORT`] and the default [`RemSize`];
/// prefer the laid-out row height ([`DisplayLayout::line_height`]) where one
/// exists.
///
/// [`RemSize`]: bevy::text::RemSize
pub fn line_height_px(line_height: bevy::text::LineHeight, font_size: bevy::text::FontSize) -> f32 {
    bevy_instanced_text::resolve_line_height_with(
        line_height,
        font_size,
        bevy_instanced_text::FALLBACK_VIEWPORT,
        bevy::text::RemSize::default(),
    )
}

/// `font_size` in logical pixels, resolved like [`line_height_px`].
pub fn font_size_px(font_size: bevy::text::FontSize) -> f32 {
    bevy_instanced_text::font_size_px_with(
        font_size,
        bevy_instanced_text::FALLBACK_VIEWPORT,
        bevy::text::RemSize::default(),
    )
}
