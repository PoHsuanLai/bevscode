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
//!   `TemperaPlugins`; it panics in `finish` without it) and runs
//!   `sync_palette_into_editors` every time the palette changes, mapping
//!   the shadcn-aligned tokens onto each editor's colours.
//! - [`palette_to_editor_colors`] is the single mapping function. Editor-
//!   specific colours with no shadcn equivalent (selection, current line,
//!   fold band, …) are left alone.
//! - [`PopupChrome`] is the `SystemParam` bundle popup renderers read so
//!   they pull one parameter instead of five.

use bevy::prelude::*;
use tempera::theme::{ColorPalette, Spacing, ThemePlugin};

use crate::settings::EditorDecorationColors;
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

/// Keeps every editor's colours in sync with tempera's active [`ColorPalette`].
/// Needs tempera's `ThemePlugin` (in `TemperaPlugins`).
pub struct BevscodePalettePlugin;

impl Plugin for BevscodePalettePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GutterTokens>()
            .add_systems(Update, sync_palette_into_editors);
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

/// Map the shadcn-aligned slots of `palette` onto an editor's colours:
/// background, text, the gutter separator and line numbers. The rest of
/// the decorations keep their values (derived by default).
pub fn palette_to_editor_colors(
    palette: &ColorPalette,
    mut background: Mut<BackgroundColor>,
    mut text: Mut<TextColor>,
    mut decorations: Mut<EditorDecorationColors>,
) {
    background.set_if_neq(BackgroundColor(palette.background));
    text.set_if_neq(TextColor(palette.foreground));
    let separator = Some(palette.border);
    if decorations.separator != separator {
        decorations.separator = separator;
    }
    // shadcn's muted_foreground is the grey it uses for de-emphasised body
    // text, which is what line numbers want.
    let line_numbers = Some(palette.muted_foreground);
    if decorations.line_numbers != line_numbers {
        decorations.line_numbers = line_numbers;
    }
}

type PaletteTargets = (
    &'static mut BackgroundColor,
    &'static mut TextColor,
    &'static mut EditorDecorationColors,
);

#[allow(clippy::type_complexity)]
fn sync_palette_into_editors(
    palette: Res<ColorPalette>,
    mut editors: ParamSet<(
        Query<PaletteTargets, With<CodeEditor>>,
        Query<PaletteTargets, (With<CodeEditor>, Added<EditorDecorationColors>)>,
    )>,
) {
    if palette.is_changed() {
        for (bg, text, decorations) in editors.p0().iter_mut() {
            palette_to_editor_colors(&palette, bg, text, decorations);
        }
    } else {
        for (bg, text, decorations) in editors.p1().iter_mut() {
            palette_to_editor_colors(&palette, bg, text, decorations);
        }
    }
}
