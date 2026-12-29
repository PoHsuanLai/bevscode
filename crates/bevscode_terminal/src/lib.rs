//! bevscode's styling for [`bevy_terminal_emulator`], as `bevscode` is for
//! the editor and markdown: [`ThemedTerminal`] colours a terminal from the
//! Feathers [`UiTheme`]'s `bevscode.terminal.*` tokens, and [`terminal`] is
//! a themed terminal scene.
//!
//! ```rust,no_run
//! # use bevy::prelude::*;
//! # use bevy_terminal_emulator::prelude::TerminalConfig;
//! # fn setup(mut commands: Commands) {
//! let shell = TerminalConfig { shell: Some("bash".into()), ..default() };
//! commands.spawn_scene(bevscode_terminal::terminal(shell));
//! # }
//! ```
//!
//! A separate crate because the terminal depends on wezterm's crates, which
//! aren't on crates.io, so a published `bevscode` can't depend on it.

pub mod context_menu;

use bevy::ecs::entity::EntityHashSet;
use bevy::feathers::constants::fonts;
use bevy::feathers::theme::{ThemeContext, UiTheme};
use bevy::prelude::*;
use bevy::scene::{bsn, Scene};
use bevy::text::FontSourceTemplate;
use bevy_instanced_text::{TextCursorColor, TextSelectionColor};
use bevy_terminal_emulator::prelude::*;

/// Colours a [`TerminalView`] from the theme: its background, text, caret,
/// selection and 16 ANSI colours, from `bevscode::terminal_colors` in the
/// terminal's surface context (Feathers' [`ThemeContext`]). The theme owns
/// these colours: they are rewritten on every theme change. A colour the
/// theme lacks keeps the terminal's own.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ThemedTerminal;

/// A themed terminal running `config`, with bevscode's padding. Size it by
/// patching its `Node` after including the scene.
pub fn terminal(config: TerminalConfig) -> impl Scene {
    bsn! {
        #Terminal
        TerminalView
        ThemedTerminal
        TextFont { font: FontSourceTemplate::Handle(fonts::MONO) }
        config
        Node {
            padding: UiRect::axes(px(12), px(6)),
        }
    }
}

/// Colours [`ThemedTerminal`]s from the app's [`UiTheme`] (with none, they
/// keep their own colours). Needs the terminal's plugins. In an app that also
/// has `bevscode::BevscodePlugin` and Bevy's menu and popover plugins (in
/// `UiWidgetsPlugins`), as an editor's menu needs, terminals get a
/// [`context_menu`].
pub struct BevscodeTerminalPlugin;

impl Plugin for BevscodeTerminalPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<ThemedTerminal>().add_systems(
            Update,
            // Before the grid snapshot, so a new terminal's first frame is
            // already themed.
            theme_terminals
                .run_if(resource_exists::<UiTheme>)
                .before(TerminalSnapshotSet),
        );
    }

    fn finish(&self, app: &mut App) {
        // Without these a menu would open that can't be used or closed.
        if app.is_plugin_added::<bevscode::BevscodePlugin>()
            && app.is_plugin_added::<bevy::ui_widgets::MenuPlugin>()
            && app.is_plugin_added::<bevy::ui_widgets::popover::PopoverPlugin>()
        {
            context_menu::build(app);
        }
    }
}

type Terminal = (
    Entity,
    Ref<'static, ThemedTerminal>,
    Option<Ref<'static, ThemeContext>>,
    Option<&'static mut TerminalPalette>,
    Option<&'static mut TerminalDefaultBackground>,
    Option<&'static mut BackgroundColor>,
    Option<&'static mut TextColor>,
    Option<&'static mut TextCursorColor>,
    Option<&'static mut TextSelectionColor>,
);

/// On a theme change, for each newly themed terminal, and when a terminal's
/// surface context changes or goes. Components a terminal lacks are left
/// alone.
pub fn theme_terminals(
    theme: Res<UiTheme>,
    mut removed: RemovedComponents<ThemeContext>,
    mut terminals: Query<Terminal, With<TerminalView>>,
) {
    let removed: EntityHashSet = removed.read().collect();
    for (entity, marker, context, palette, default_bg, bg, text, caret, selection) in &mut terminals
    {
        let context_changed = context.as_ref().is_some_and(|c| c.is_changed());
        if !(theme.is_changed()
            || marker.is_added()
            || context_changed
            || removed.contains(&entity))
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
