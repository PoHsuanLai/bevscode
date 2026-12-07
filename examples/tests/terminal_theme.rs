//! The theme's terminal colours reach a terminal (the app-side copy in
//! `support/terminal_theme.rs`), and bevscode's dark ANSI defaults are the
//! terminal's own.

use bevy::ecs::system::RunSystemOnce;
use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;
use bevy_terminal_emulator::prelude::*;

#[path = "../support/terminal_theme.rs"]
mod terminal_theme;

#[test]
fn the_dark_themes_ansi_colours_are_the_terminals_defaults() {
    let colors = bevscode::terminal_colors(&UiTheme(bevscode::dark_theme()), Default::default());
    let ansi: Vec<Color> = colors.ansi.iter().map(|c| c.unwrap()).collect();
    assert_eq!(ansi, TerminalPalette::default().ansi);
}

#[test]
fn a_terminal_takes_the_themes_colours() {
    let mut world = World::new();
    let theme = UiTheme(bevscode::dark_theme());
    let colors = bevscode::terminal_colors(&theme, Default::default());
    world.insert_resource(theme);
    let terminal = world.spawn(TerminalView).id();
    world
        .run_system_once(terminal_theme::theme_terminals)
        .unwrap();
    let background = colors.background.unwrap();
    assert_eq!(
        world.get::<TerminalDefaultBackground>(terminal).unwrap().0,
        background
    );
    assert_eq!(
        world.get::<BackgroundColor>(terminal).unwrap().0,
        background
    );
    assert_eq!(
        world.get::<TextColor>(terminal).unwrap().0,
        colors.text.unwrap()
    );
}
