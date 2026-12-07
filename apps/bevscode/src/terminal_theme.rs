//! Copies the theme's `bevscode.terminal.*` colours into each terminal.
//! bevscode can't do it itself (it doesn't depend on the unpublished
//! terminal crate), so the app does, with [`bevscode::terminal_colors`].
//! Runs in `Update` before `TerminalSnapshotSet`, so a new terminal's first
//! frame is already themed. The examples carry the same system.

use bevy::ecs::entity::EntityHashSet;
use bevy::feathers::theme::{ThemeContext, UiTheme};
use bevy::prelude::*;
use bevy_instanced_text::{TextCursorColor, TextSelectionColor};
use bevy_terminal_emulator::prelude::*;

type ThemedTerminal = (
    Entity,
    Ref<'static, TerminalView>,
    Option<Ref<'static, ThemeContext>>,
    Option<&'static mut TerminalPalette>,
    Option<&'static mut TerminalDefaultBackground>,
    Option<&'static mut BackgroundColor>,
    Option<&'static mut TextColor>,
    Option<&'static mut TextCursorColor>,
    Option<&'static mut TextSelectionColor>,
);

/// On a theme change, for each new terminal, and when a terminal's surface
/// context (Feathers' `ThemeContext`) changes or goes. Colours the theme
/// lacks, and components a terminal lacks, are left alone.
pub fn theme_terminals(
    theme: Res<UiTheme>,
    mut removed: RemovedComponents<ThemeContext>,
    mut terminals: Query<ThemedTerminal>,
) {
    let removed: EntityHashSet = removed.read().collect();
    for (entity, view, context, palette, default_bg, bg, text, caret, selection) in &mut terminals {
        let context_changed = context.as_ref().is_some_and(|c| c.is_changed());
        if !(theme.is_changed() || view.is_added() || context_changed || removed.contains(&entity))
        {
            continue;
        }
        let surface = context.map(|c| c.0).unwrap_or_default();
        let colors = bevscode::terminal_colors(&theme, surface);
        if let Some(c) = colors.background {
            if let Some(mut default_bg) = default_bg {
                default_bg.0 = c;
            }
            if let Some(mut bg) = bg {
                bg.0 = c;
            }
        }
        if let (Some(c), Some(mut text)) = (colors.text, text) {
            text.0 = c;
        }
        if let (Some(c), Some(mut caret)) = (colors.caret, caret) {
            caret.0 = c;
        }
        if let (Some(c), Some(mut selection)) = (colors.selection, selection) {
            selection.0 = c;
        }
        if let Some(mut palette) = palette {
            for (slot, c) in palette.ansi.iter_mut().zip(colors.ansi) {
                if let Some(c) = c {
                    *slot = c;
                }
            }
        }
    }
}
