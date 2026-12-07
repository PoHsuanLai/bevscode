//! Rendering toggles — Monaco `renderWhitespace`, `renderFinalNewline`,
//! `renderValidationDecorations` and `stopRenderingLineAfter`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct RenderSettings {
    pub render_whitespace: RenderWhitespace,
    pub render_final_newline: RenderFinalNewline,
    pub render_validation_decorations: RenderValidationDecorations,
    pub stop_rendering_line_after: u32,
    /// An icon in the glyph margin on lines with a diagnostic, for its
    /// worst severity. Off by default: Monaco and VS Code mark diagnostics
    /// in the text (the squiggle) and leave the gutter to breakpoints and
    /// the like.
    #[serde(default)]
    pub diagnostic_glyphs: bool,
    /// A bar in the change bars on lines with a diagnostic. Off by
    /// default, so the change bars show only changes.
    #[serde(default)]
    pub diagnostic_bars: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum RenderWhitespace {
    None,
    Boundary,
    #[default]
    Selection,
    Trailing,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum RenderFinalNewline {
    #[default]
    On,
    Off,
    Dimmed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum RenderValidationDecorations {
    #[default]
    Editable,
    On,
    Off,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            render_whitespace: RenderWhitespace::Selection,
            render_final_newline: RenderFinalNewline::On,
            render_validation_decorations: RenderValidationDecorations::Editable,
            stop_rendering_line_after: 10_000,
            diagnostic_glyphs: false,
            diagnostic_bars: false,
        }
    }
}
