//! Helpers shared by the editor's syntax-styling producer system.
//!
//! Converts the editor's internal `LineSegment` shape into the engine's
//! `FormattedSpan` payload. The producer system `produce_line_styles` calls
//! `EditorSyntaxState::highlight_range` to get segments, then runs each
//! per-line slice through `segs_to_runs` before stuffing it into a
//! [`bevy_instanced_text::LineStyles`] map.

use bevy_instanced_text::{FormattedSpan, TextStyle};

use crate::types::LineSegment;

/// Convert a slice of `LineSegment`s (the editor's per-line styling shape)
/// into the engine's `FormattedSpan` payloads.
///
/// Empty-text segments are dropped because the engine indexes by byte
/// length and zero-len entries would shift later run boundaries without
/// effect.
pub(crate) fn segs_to_runs(segs: &[LineSegment]) -> Vec<FormattedSpan> {
    segs.iter()
        .filter(|s| !s.text.is_empty())
        .map(|s| {
            // `LineSegment` uses `0.0` for "no override" on both; upstream
            // reads a set `font_scale` / `skew` literally, so only set them
            // when they change something.
            let mut style = TextStyle::fg(s.color).with_corner_radius(s.corner_radius);
            if s.font_scale > 0.0 && s.font_scale != 1.0 {
                style = style.with_scale(s.font_scale);
            }
            if s.skew != 0.0 {
                style = style.with_skew(s.skew);
            }
            if let Some(bg) = s.background {
                style = style.with_bg(bg);
            }
            FormattedSpan::new(s.text.clone(), style)
        })
        .collect()
}
