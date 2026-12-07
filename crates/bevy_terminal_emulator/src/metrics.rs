//! A terminal's cell size, resolved the way `bevy_instanced_text` lays it out.

use bevy::prelude::*;
use bevy::text::{LetterSpacing, LineHeight, RemSize};
use bevy::ui::ComputedUiRenderTargetInfo;
use bevy_instanced_text::{resolve_line_height_with, MonoCellWidth, FALLBACK_VIEWPORT};

/// The components that decide a terminal's cell size.
#[derive(bevy::ecs::query::QueryData)]
pub struct CellMetrics {
    font: &'static TextFont,
    line_height: &'static LineHeight,
    mono: &'static MonoCellWidth,
    letter_spacing: Option<&'static LetterSpacing>,
    target_info: Option<&'static ComputedUiRenderTargetInfo>,
}

impl CellMetricsItem<'_, '_> {
    /// `(cell_width, line_height)` in logical pixels.
    pub fn resolve(&self, rem: RemSize) -> (f32, f32) {
        let viewport = self
            .target_info
            .map_or(FALLBACK_VIEWPORT, |info| info.logical_size());
        let cell_width = self
            .mono
            .pitch_for_view(self.font, self.letter_spacing, viewport, rem);
        let line_height =
            resolve_line_height_with(*self.line_height, self.font.font_size, viewport, rem);
        (cell_width, line_height)
    }
}

/// The app's [`RemSize`], or Bevy's default when the UI plugin is absent.
pub(crate) fn rem(rem: &Option<Res<RemSize>>) -> RemSize {
    rem.as_deref().copied().unwrap_or_default()
}
