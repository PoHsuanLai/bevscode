//! The terminal's colours from the theme.
//!
//! bevscode doesn't depend on `bevy_terminal_emulator` (it isn't published:
//! wezterm's crates aren't on crates.io), so it doesn't write the
//! terminal's components itself. `bevscode_terminal` (in the repository,
//! unpublished for the same reason) copies [`TerminalColors`] into
//! terminals marked `ThemedTerminal`, following theme changes, new
//! terminals and their surface context like bevscode's own sync.

use bevy::feathers::theme::{SurfaceLevel, ThemeToken, UiTheme};
use bevy::prelude::*;

use crate::theme::theme_color;
use crate::tokens::*;

/// The theme's `bevscode.terminal.*` colours. `None` where the theme lacks
/// the token: the terminal keeps its own colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TerminalColors {
    pub background: Option<Color>,
    pub text: Option<Color>,
    pub caret: Option<Color>,
    pub selection: Option<Color>,
    /// The 16 ANSI colours, in palette order.
    pub ansi: [Option<Color>; 16],
}

/// The terminal colours `theme` gives in `context`.
pub fn terminal_colors(theme: &UiTheme, context: SurfaceLevel) -> TerminalColors {
    let get = |token: &ThemeToken| theme_color(theme, token, context);
    TerminalColors {
        background: get(&TERMINAL_BG),
        text: get(&TERMINAL_TEXT),
        caret: get(&TERMINAL_CARET),
        selection: get(&TERMINAL_SELECTION),
        ansi: std::array::from_fn(|i| get(&TERMINAL_ANSI[i])),
    }
}

/// xterm's 16 colours, the dark theme's ANSI defaults (the terminal's own
/// default palette).
pub(crate) const XTERM_ANSI: [Color; 16] = [
    Color::srgb(0.000, 0.000, 0.000),
    Color::srgb(0.804, 0.000, 0.000),
    Color::srgb(0.000, 0.804, 0.000),
    Color::srgb(0.804, 0.804, 0.000),
    Color::srgb(0.000, 0.000, 0.804),
    Color::srgb(0.804, 0.000, 0.804),
    Color::srgb(0.000, 0.804, 0.804),
    Color::srgb(0.898, 0.898, 0.898),
    Color::srgb(0.494, 0.494, 0.494),
    Color::srgb(1.000, 0.000, 0.000),
    Color::srgb(0.000, 1.000, 0.000),
    Color::srgb(1.000, 1.000, 0.000),
    Color::srgb(0.357, 0.502, 1.000),
    Color::srgb(1.000, 0.000, 1.000),
    Color::srgb(0.000, 1.000, 1.000),
    Color::srgb(1.000, 1.000, 1.000),
];
