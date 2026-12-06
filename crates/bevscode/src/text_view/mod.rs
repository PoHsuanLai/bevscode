//! Editor-side text-view module.
//!
//! The generic text-view types live in [`bevy_instanced_text`] and the rope
//! content in [`bevy_instanced_text_editor`]; they are re-exported here so
//! `crate::text_view::…` stays the editor's single import point for them.

pub use bevy_instanced_text::{
    ContentMetrics, DisplayLayout, InstancedText, RowRect, RowVertical, TextOverlays, TextUnderlays,
};

pub use bevy_instanced_text_editor::{copy_selection, RopeBuffer};

use bevy_instanced_text::{DisplayRow, MonoCellWidth, SourceByte};

/// Where byte `byte_in_line` of `buffer_line` is drawn: its laid-out
/// `(display row, byte within the row)`, or `fallback_row` and the raw byte
/// when the line is outside the layout window.
pub fn locate_in_layout(
    layout: Option<&DisplayLayout>,
    buffer_line: usize,
    byte_in_line: usize,
    fallback_row: usize,
) -> (DisplayRow, SourceByte) {
    layout
        .and_then(|l| l.buffer_to_display(buffer_line as u32, SourceByte(byte_in_line)))
        .unwrap_or((DisplayRow(fallback_row as u32), SourceByte(byte_in_line)))
}

/// The right edge of `row`'s text, if the row is laid out.
pub fn row_text_end(layout: &DisplayLayout, row: DisplayRow) -> Option<f32> {
    layout
        .find_line(row)
        .and_then(|line| layout.x_at_byte(row, SourceByte(line.text.len())))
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
