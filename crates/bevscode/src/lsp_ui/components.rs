//! Inline-decoration data materialized by [`super::sync`]: inlay hints and
//! document highlights, one entity each, naming their editor.

use bevy::prelude::*;

/// Semantic data for a single inlay hint.
///
/// `character` stays in the LSP server's negotiated position encoding and is
/// decoded against `LspServerCapabilities::position_encoding()` during splice.
#[derive(Component, Clone, Debug)]
pub struct InlayHintData {
    pub editor: Entity,
    pub label: String,
    pub kind: InlayHintKind,
    /// 0-indexed buffer line.
    pub line: u32,
    /// 0-indexed column in the server's negotiated position encoding.
    pub character: u32,
}

/// Kind of inlay hint (for styling).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlayHintKind {
    Type,
    Parameter,
    Other,
}

/// Semantic data for a single document highlight in UTF-8 line byte coordinates.
#[derive(Component, Clone, Debug)]
pub struct DocumentHighlightData {
    pub editor: Entity,
    /// 0-indexed buffer line.
    pub line: u32,
    /// 0-indexed start byte offset within `line`.
    pub start_byte: usize,
    /// Exclusive end byte offset within `line`, or `None` to highlight to end-of-line.
    pub end_byte: Option<usize>,
    /// `true` for write references, `false` for read references.
    pub is_write: bool,
}

/// Colours and scale for an editor's inline LSP decorations (inlay hints
/// and document highlights). Optional: an editor without one uses the
/// default.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct InlineDecorationsTheme {
    pub inlay_type: Color,
    pub inlay_parameter: Color,
    pub inlay_other: Color,
    pub inlay_font_scale: f32,
    pub highlight_read: Color,
    pub highlight_write: Color,
}

impl Default for InlineDecorationsTheme {
    fn default() -> Self {
        Self {
            inlay_type: Color::srgba(0.5, 0.7, 0.9, 0.7),
            inlay_parameter: Color::srgba(0.7, 0.6, 0.9, 0.7),
            inlay_other: Color::srgba(0.6, 0.6, 0.6, 0.7),
            inlay_font_scale: 0.85,
            highlight_read: Color::srgba(0.5, 0.6, 0.8, 0.25),
            highlight_write: Color::srgba(0.8, 0.5, 0.3, 0.3),
        }
    }
}
