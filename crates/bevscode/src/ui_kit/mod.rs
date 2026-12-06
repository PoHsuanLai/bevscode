//! Tempera glue layer.
//!
//! Bevscode's chrome — every LSP popup, the gutter, the editor background —
//! reads its colors and metrics from tempera's `ColorPalette`, `Spacing`,
//! `Typography`, `FontHandle`, and `MenuTokens` resources. That is
//! the same surface tempera uses to style buttons, dropdowns, dialogs in
//! the user's other apps, so swapping the palette here flips the editor in
//! lockstep with the rest of the UI.
//!
//! Pieces:
//!
//! - [`BevscodePalettePlugin`] needs tempera's [`ThemePlugin`] (from
//!   `TemperaPlugins`; it panics in `finish` without it) and runs `sync_palette_into_editor_theme` every time the palette
//!   changes, mapping the shadcn-aligned tokens onto each `EditorTheme`.
//! - [`palette_to_editor_theme`] is the single mapping function. Editor-
//!   specific fields (selection background, line numbers, bracket pair
//!   palette, fold marker, …) have no shadcn equivalent and are left alone.
//! - [`PopupChrome`] is the `SystemParam` bundle popup renderers read so
//!   they pull one parameter instead of five.

use bevy::prelude::*;
use tempera::theme::{ColorPalette, Spacing, ThemePlugin};

use crate::settings::EditorTheme;
use crate::types::CodeEditor;

#[cfg(feature = "lsp")]
pub mod markdown_theme;
#[cfg(feature = "lsp")]
mod popup;
#[cfg(feature = "lsp")]
pub use markdown_theme::markdown_theme_from_chrome;
#[cfg(feature = "lsp")]
pub use popup::{DiagnosticTokens, PopupChrome};

/// App-wide gutter metrics: decoration-bar geometry, glyph-icon scale,
/// shared bar alpha. Built from [`Spacing`] so the gutter sits on the
/// same dimension scale as tempera widgets.
#[derive(Resource, Clone, Debug)]
pub struct GutterTokens {
    /// Width (logical px) of a `GutterDecorations` bar.
    pub bar_width: f32,
    /// Corner radius of the bar — defaults to `Spacing::corner_radius_micro`.
    pub bar_radius: f32,
    /// Alpha multiplier applied to the bar's source colour.
    pub bar_alpha: f32,
    /// Glyph-margin icon size as a fraction of line height.
    pub glyph_icon_scale: f32,
    /// Fold-chevron size as a fraction of line height.
    pub chevron_scale: f32,
}

impl Default for GutterTokens {
    fn default() -> Self {
        let spacing = Spacing::default();
        Self {
            bar_width: 3.0,
            bar_radius: spacing.corner_radius_micro,
            bar_alpha: 0.85,
            glyph_icon_scale: 0.6,
            chevron_scale: 0.6,
        }
    }
}

/// Keeps every `EditorTheme` in sync with tempera's active [`ColorPalette`].
/// Needs tempera's `ThemePlugin` (in `TemperaPlugins`).
pub struct BevscodePalettePlugin;

impl Plugin for BevscodePalettePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GutterTokens>()
            .add_systems(Update, sync_palette_into_editor_theme);
        #[cfg(feature = "lsp")]
        popup::build(app);
    }

    fn finish(&self, app: &mut App) {
        crate::plugin::require_plugin::<ThemePlugin>(
            app,
            "BevscodePalettePlugin",
            "`bevscode::deps::tempera::TemperaPlugins`",
        );
    }
}

/// Map the shadcn-aligned slots of `palette` onto the slots of `theme`
/// that have a direct equivalent. Editor-specific colors (selection,
/// bracket pairs, fold, whitespace, link) keep their existing values —
/// they're tuned per-editor and don't belong to the popover/chrome
/// vocabulary.
pub fn palette_to_editor_theme(palette: &ColorPalette, theme: &mut EditorTheme) {
    theme.background = palette.background;
    theme.foreground = palette.foreground;
    theme.separator = palette.border;
    theme.placeholder_color = palette.muted_foreground;
    // Gutter digits + fold chevrons read this; shadcn's muted_foreground
    // is the same grey it uses for de-emphasised body text, which is
    // what we want for line numbers.
    theme.line_numbers = palette.muted_foreground;
}

#[allow(clippy::type_complexity)]
fn sync_palette_into_editor_theme(
    palette: Res<ColorPalette>,
    mut themes: ParamSet<(
        Query<&mut EditorTheme, With<CodeEditor>>,
        Query<&mut EditorTheme, (With<CodeEditor>, Added<EditorTheme>)>,
    )>,
) {
    if palette.is_changed() {
        for mut theme in themes.p0().iter_mut() {
            palette_to_editor_theme(&palette, &mut theme);
        }
    } else {
        for mut theme in themes.p1().iter_mut() {
            palette_to_editor_theme(&palette, &mut theme);
        }
    }
}
