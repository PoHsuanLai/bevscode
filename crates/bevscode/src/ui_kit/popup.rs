//! The LSP popups' share of the palette (`lsp` feature): diagnostic
//! colours and the popup chrome bundle.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use tempera::menu_tokens::MenuTokens;
use tempera::theme::{ColorPalette, FontHandle, Spacing, Typography};

use crate::types::CodeEditor;

pub(super) fn build(app: &mut App) {
    app.init_resource::<DiagnosticTokens>()
        .add_systems(Update, sync_diagnostic_tokens_into_editor_colors);
}

/// App-wide diagnostic palette + squiggle metrics. Lives alongside
/// tempera's [`MenuTokens`] so a host can recolour every diagnostic
/// surface (gutter icon, decoration bar, wavy underline) by swapping
/// one resource. Per-editor overrides go on
/// [`crate::settings::DiagnosticColors`].
#[derive(Resource, Clone, Debug)]
pub struct DiagnosticTokens {
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub hint: Color,
    pub squiggle_alpha: f32,
    pub squiggle_thickness: f32,
}

impl Default for DiagnosticTokens {
    fn default() -> Self {
        let palette = ColorPalette::dark();
        Self {
            error: palette.destructive,
            warning: Color::srgb(0.918, 0.706, 0.282),
            info: Color::srgb(0.349, 0.706, 0.929),
            hint: Color::srgb(0.631, 0.631, 0.671),
            squiggle_alpha: 0.85,
            squiggle_thickness: 1.5,
        }
    }
}

/// Map the four shadcn-aligned diagnostic colours onto every editor's
/// per-entity [`crate::settings::DiagnosticColors`]. Mirrors
/// [`sync_palette_into_editor_theme`](super::sync_palette_into_editor_theme) — touch every editor when the
/// resource changes, and freshly-spawned editors on the next tick.
#[allow(clippy::type_complexity)]
fn sync_diagnostic_tokens_into_editor_colors(
    tokens: Res<DiagnosticTokens>,
    mut colors: ParamSet<(
        Query<&mut crate::settings::DiagnosticColors, With<CodeEditor>>,
        Query<
            &mut crate::settings::DiagnosticColors,
            (With<CodeEditor>, Added<crate::settings::DiagnosticColors>),
        >,
    )>,
) {
    let apply = |c: &mut crate::settings::DiagnosticColors| {
        c.error = tokens.error;
        c.warning = tokens.warning;
        c.info = tokens.info;
        c.hint = tokens.hint;
    };
    if tokens.is_changed() {
        for mut c in colors.p0().iter_mut() {
            apply(&mut c);
        }
    } else {
        for mut c in colors.p1().iter_mut() {
            apply(&mut c);
        }
    }
}

/// Read-only slice of tempera tokens consumed by popup renderers. Pulls
/// the five resources every chrome path touches in one `SystemParam`.
#[derive(SystemParam)]
pub struct PopupChrome<'w> {
    pub palette: Res<'w, ColorPalette>,
    pub spacing: Res<'w, Spacing>,
    pub typography: Res<'w, Typography>,
    pub font: Res<'w, FontHandle>,
    pub menu: Res<'w, MenuTokens>,
}

impl PopupChrome<'_> {
    /// Body-row font (typography.sm). Matches tempera's command palette
    /// and dropdown row sizes.
    #[must_use]
    pub fn body_font(&self) -> TextFont {
        self.font.text_font(self.typography.sm)
    }

    /// Bold variant of the body font — used for active signature
    /// parameters.
    #[must_use]
    pub fn body_font_bold(&self) -> TextFont {
        self.font.text_font_bold(self.typography.sm)
    }

    /// Smaller secondary font (typography.xs) — pagers, detail spans.
    #[must_use]
    pub fn small_font(&self) -> TextFont {
        self.font.text_font(self.typography.xs)
    }
}
