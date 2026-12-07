//! The dark-theme extension and token lookups with a fallback.

use bevy::feathers::{
    dark_theme::create_dark_theme,
    palette,
    theme::{SemanticToken, SurfaceLevel, ThemeProps, ThemeToken, UiTheme},
    tokens::semantic,
};
use bevy::prelude::*;
use bevy_code_editor::diagnostics::DiagnosticColors;
use bevy_code_editor::settings::SyntaxColors;

use crate::tokens::*;

/// The colour `theme` gives `token` in `context`, or `None` when the theme
/// has no such token.
///
/// Unlike Feathers' [`UiTheme::context_color`], a missing token is not an
/// error (fuchsia and a warning): apps replace [`UiTheme`] wholesale, and a
/// theme written before bevscode existed has none of its tokens. The
/// caller falls back to the widget's own colour.
pub fn theme_color(theme: &UiTheme, token: &ThemeToken, context: SurfaceLevel) -> Option<Color> {
    let props = &theme.0;
    let semantic = props.token_assignments.get(token)?;
    props
        .semantic_overrides
        .get(&context)
        .and_then(|overrides| overrides.get(semantic))
        .or_else(|| props.semantic_base.get(semantic))
        .copied()
}

/// Adds bevscode's tokens for a **dark** theme to `props`, keeping any it
/// already has. Syntax and diagnostic colours are dark presets, made for
/// light text on a dark background; a light theme should set its own
/// `bevscode.syntax.*` tokens, or leave them out so the editor picks its
/// light preset by background.
///
/// - The editor's and terminal's background and text, and markdown text,
///   follow Feathers' pane surface and text (`surface.pane.body`,
///   `text.default`), so a theme that changes those restyles the views too.
/// - The terminal's ANSI colours are xterm's.
/// - Syntax and diagnostic colours are the editor's dark presets, under
///   semantic tokens of the same name as the design token.
/// - Decoration and markdown accent tokens are left out on purpose: the
///   widgets derive them from the text and background colours.
pub fn extend_dark_theme(props: &mut ThemeProps) {
    let assign = |props: &mut ThemeProps, token: ThemeToken, semantic: SemanticToken| {
        props.token_assignments.entry(token).or_insert(semantic);
    };
    assign(props, EDITOR_BG, semantic::SURFACE_PANE_BODY);
    assign(props, EDITOR_TEXT, semantic::TEXT_DEFAULT);
    assign(props, EDITOR_CARET, semantic::TEXT_DEFAULT);
    assign(props, MARKDOWN_TEXT, semantic::TEXT_DEFAULT);
    assign(props, TERMINAL_BG, semantic::SURFACE_PANE_BODY);
    assign(props, TERMINAL_TEXT, semantic::TEXT_DEFAULT);
    assign(props, TERMINAL_CARET, semantic::TEXT_DEFAULT);

    let own = |props: &mut ThemeProps, token: ThemeToken, color: Color| {
        let semantic = SemanticToken::new(token.to_string().into());
        props.semantic_base.entry(semantic.clone()).or_insert(color);
        props.token_assignments.entry(token).or_insert(semantic);
    };
    own(props, EDITOR_SELECTION, palette::ACCENT.with_alpha(0.35));
    own(props, TERMINAL_SELECTION, palette::ACCENT.with_alpha(0.35));
    for (token, color) in TERMINAL_ANSI.iter().zip(crate::terminal::XTERM_ANSI) {
        own(props, token.clone(), color);
    }
    let diagnostics = DiagnosticColors::default();
    own(props, DIAGNOSTIC_ERROR, diagnostics.error);
    own(props, DIAGNOSTIC_WARNING, diagnostics.warning);
    own(props, DIAGNOSTIC_INFO, diagnostics.info);
    own(props, DIAGNOSTIC_HINT, diagnostics.hint);
    let syntax = SyntaxColors::dark();
    for (token, captures) in SYNTAX_CAPTURES {
        if let Some(color) = captures.iter().find_map(|c| syntax.color_for(c)) {
            own(props, token.clone(), color);
        }
    }
}

/// Feathers' dark theme with bevscode's tokens: insert
/// `UiTheme(bevscode::dark_theme())`.
pub fn dark_theme() -> ThemeProps {
    let mut props = create_dark_theme();
    extend_dark_theme(&mut props);
    props
}
