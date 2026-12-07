//! Capture-name → theme-color mapping.
//!
//! `bevy_tree_sitter` emits structural `HighlightRange`s keyed by capture
//! name (e.g. `"keyword"`, `"function.method"`). The editor's renderer wants
//! `Color`s — this module bridges the two using the editor-side
//! `SyntaxColors`. Theme hot-swap is a free side effect: callers re-run
//! `map_highlight_color` on the read path, no cache invalidation needed.

use bevy::prelude::*;

/// Map a tree-sitter capture name (or `None`, meaning "no capture") to a
/// concrete color drawn from `syntax_colors`. Unmapped captures fall back
/// to `default_color`.
pub fn map_highlight_color(
    highlight_type: Option<&str>,
    syntax_colors: &crate::settings::SyntaxColors,
    default_color: Color,
) -> Color {
    highlight_type
        .and_then(|capture| syntax_colors.color_for(capture))
        .unwrap_or(default_color)
}
