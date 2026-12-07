//! Copies the theme's `bevscode.terminal.*` colours into each terminal.
//! bevscode can't do it itself (it doesn't depend on the unpublished
//! terminal crate), so the app does, with [`bevscode::terminal_colors`].

use bevy::feathers::theme::{ThemeContext, UiTheme};
use bevy::prelude::*;
use bevy_instanced_text::{TextCursorColor, TextSelectionColor};
use bevy_terminal_emulator::prelude::*;

type ThemedTerminal = (
    Ref<'static, TerminalView>,
    Option<&'static ThemeContext>,
    &'static mut TerminalPalette,
    &'static mut TerminalDefaultBackground,
    &'static mut BackgroundColor,
    &'static mut TextColor,
    &'static mut TextCursorColor,
    &'static mut TextSelectionColor,
);

/// On a theme change, and for each new terminal.
pub fn theme_terminals(theme: Res<UiTheme>, mut terminals: Query<ThemedTerminal>) {
    for (view, context, mut palette, mut default_bg, mut bg, mut text, mut caret, mut selection) in
        &mut terminals
    {
        if !(theme.is_changed() || view.is_added()) {
            continue;
        }
        let colors = bevscode::terminal_colors(&theme, context.map(|c| c.0).unwrap_or_default());
        if let Some(c) = colors.background {
            default_bg.0 = c;
            bg.0 = c;
        }
        if let Some(c) = colors.text {
            text.0 = c;
        }
        if let Some(c) = colors.caret {
            caret.0 = c;
        }
        if let Some(c) = colors.selection {
            selection.0 = c;
        }
        for (slot, c) in palette.ansi.iter_mut().zip(colors.ansi) {
            if let Some(c) = c {
                *slot = c;
            }
        }
    }
}
