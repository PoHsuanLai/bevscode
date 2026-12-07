//! Gutter decorations: glyph-margin icons, line-decoration bars,
//! fold chevrons. Each lives in its own submodule with a focused sync
//! system; shared pool-and-diff helpers sit in `common`.
//!
//! Host-facing surface:
//! - [`GlyphMarkers`] / [`GlyphMarker`] / [`GlyphKind`] — glyph-margin icons.
//! - [`GutterDecorations`] / [`LineDecoration`] / [`DecorationKind`] — bars.
//! - [`GlyphMarginClicked`] — click events on the editor.
//! - [`IconAtlas`] — icon handles for hosts that want to
//!   spawn additional decorations sharing the same atlas.
//!
//! Icons ship bundled as Iconoir icons (MIT-licensed; see
//! `assets/icons/LICENSE-ICONOIR`) baked to white PNGs, embedded via
//! `include_bytes!` and decoded once at PreStartup. Hosts do not need to
//! copy any asset files.

mod bars;
pub(crate) mod chevrons;
mod click;
mod common;
mod diagnostics;
pub(crate) mod icons;
mod markers;

pub use self::bars::{DecorationKind, GutterDecorationBar, GutterDecorations, LineDecoration};
pub use self::chevrons::GutterFoldChevron;
pub use self::click::GlyphMarginClicked;
pub use self::icons::IconAtlas;
pub use self::markers::{GlyphKind, GlyphMarker, GlyphMarkers, GutterIcon};

pub use self::common::{buffer_line_at_y, GutterTokens};

pub(crate) use self::bars::sync_gutter_decoration_bars;
pub(crate) use self::chevrons::{drive_chevron_rotation, sync_fold_chevron_icons};
pub(crate) use self::diagnostics::sync_diagnostic_glyphs;
pub(crate) use self::icons::setup_icon_atlas;
pub(crate) use self::markers::sync_gutter_icons;
