//! Gutter decorations: glyph-margin icons, line-decoration bars,
//! fold chevrons. Each lives in its own submodule with a focused sync
//! system; shared pool-and-diff helpers sit in `common`.
//!
//! Host-facing surface:
//! - [`GlyphMarkers`] / [`GlyphMarker`] / [`GlyphKind`] — glyph-margin icons.
//! - [`GutterDecorations`] / [`LineDecoration`] / [`DecorationKind`] — bars.
//! - [`GlyphMarginClicked`] — click events on the editor.
//! - [`GutterIcon`] / [`GutterFoldChevron`] — the icon and fold-toggle
//!   nodes, placed and coloured but not drawn (design D21): bevscode's
//!   styled layer draws them, or a host does.

mod bars;
pub(crate) mod chevrons;
mod click;
mod common;
mod diagnostics;
mod markers;

pub use self::bars::{DecorationKind, GutterDecorationBar, GutterDecorations, LineDecoration};
pub use self::chevrons::GutterFoldChevron;
pub use self::click::GlyphMarginClicked;
pub use self::markers::{GlyphKind, GlyphMarker, GlyphMarkers, GutterIcon, GutterIconKind};

pub use self::common::{buffer_line_at_y, GutterTokens};

pub(crate) use self::bars::sync_gutter_decoration_bars;
pub(crate) use self::chevrons::sync_fold_chevron_icons;
pub(crate) use self::diagnostics::sync_diagnostic_glyphs;
pub(crate) use self::markers::sync_gutter_icons;
