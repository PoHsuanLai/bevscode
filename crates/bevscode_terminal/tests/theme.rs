//! Terminals coloured from the theme, and the terminal scene.

use bevscode_terminal::{terminal, theme_terminals, ThemedTerminal};
use bevy::ecs::system::RunSystemOnce;
use bevy::feathers::theme::{SurfaceLevel, ThemeContext, UiTheme};
use bevy::feathers::tokens::semantic;
use bevy::prelude::*;
use bevy_terminal_emulator::prelude::*;

fn themed_world() -> (World, bevscode::TerminalColors) {
    let mut world = World::new();
    let theme = UiTheme(bevscode::dark_theme());
    let colors = bevscode::terminal_colors(&theme, Default::default());
    world.insert_resource(theme);
    (world, colors)
}

#[test]
fn the_dark_themes_ansi_colours_are_the_terminals_defaults() {
    let colors = bevscode::terminal_colors(&UiTheme(bevscode::dark_theme()), Default::default());
    let ansi: Vec<Color> = colors.ansi.iter().map(|c| c.unwrap()).collect();
    assert_eq!(ansi, TerminalPalette::default().ansi);
}

#[test]
fn a_themed_terminal_takes_the_themes_colours() {
    let (mut world, colors) = themed_world();
    let terminal = world.spawn((TerminalView, ThemedTerminal)).id();
    world.run_system_once(theme_terminals).unwrap();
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

/// The theme colours only the terminals marked for it.
#[test]
fn an_unmarked_terminal_keeps_its_own_colours() {
    let (mut world, colors) = themed_world();
    let terminal = world.spawn(TerminalView).id();
    let own = world.get::<BackgroundColor>(terminal).map(|b| b.0);
    world.run_system_once(theme_terminals).unwrap();
    assert_eq!(world.get::<BackgroundColor>(terminal).map(|b| b.0), own);
    assert_ne!(own, colors.background);
}

/// Review of #66: a terminal missing one colour component matched nothing,
/// so none of its colours were themed.
#[test]
fn a_terminal_missing_a_colour_component_is_still_themed() {
    let (mut world, colors) = themed_world();
    let terminal = world.spawn((TerminalView, ThemedTerminal)).id();
    world
        .entity_mut(terminal)
        .remove::<bevy_instanced_text::TextSelectionColor>();
    world.run_system_once(theme_terminals).unwrap();
    assert_eq!(
        world.get::<BackgroundColor>(terminal).unwrap().0,
        colors.background.unwrap()
    );
}

/// Review of #66: moving a terminal onto another surface (Feathers'
/// `ThemeContext`) didn't re-theme it.
#[test]
fn a_new_surface_context_rethemes_the_terminal() {
    let raised = Color::srgb(0.2, 0.1, 0.3);
    let mut props = bevscode::dark_theme();
    props
        .semantic_overrides
        .entry(SurfaceLevel::Highest)
        .or_default()
        .insert(semantic::SURFACE_PANE_BODY, raised);
    let mut world = World::new();
    world.insert_resource(UiTheme(props));
    let terminal = world.spawn((TerminalView, ThemedTerminal)).id();
    // One system across runs, so it sees only what changed since.
    let system = world.register_system(theme_terminals);
    world.run_system(system).unwrap();
    assert_ne!(world.get::<BackgroundColor>(terminal).unwrap().0, raised);
    world
        .entity_mut(terminal)
        .insert(ThemeContext(SurfaceLevel::Highest));
    world.run_system(system).unwrap();
    assert_eq!(world.get::<BackgroundColor>(terminal).unwrap().0, raised);
}

/// The scene is a themed terminal with its config, named `Terminal`, and a
/// host's `Node` patch sizes it without losing the padding.
#[test]
fn the_scene_is_a_themed_terminal() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        bevy::scene::ScenePlugin,
    ))
    // The scene loads Feathers' Fira Mono.
    .init_asset::<bevy::text::Font>();
    let config = TerminalConfig {
        shell: Some("sh".into()),
        ..default()
    };
    let world = app.world_mut();
    let entity = world
        .spawn_scene(bevy::scene::bsn! {
            @terminal(config)
            Node { height: px(200) }
        })
        .unwrap()
        .id();
    assert!(world.get::<TerminalView>(entity).is_some());
    assert!(world.get::<ThemedTerminal>(entity).is_some());
    assert_eq!(
        world
            .get::<TerminalConfig>(entity)
            .unwrap()
            .shell
            .as_deref(),
        Some("sh")
    );
    assert_eq!(world.get::<Name>(entity).unwrap().as_str(), "Terminal");
    let node = world.get::<Node>(entity).unwrap();
    assert_eq!(node.height, px(200));
    assert_eq!(node.padding, UiRect::axes(px(12), px(6)));
    let mono: Handle<bevy::text::Font> = world
        .resource::<AssetServer>()
        .load(bevy::feathers::constants::fonts::MONO);
    assert_eq!(
        world.get::<TextFont>(entity).unwrap().font,
        bevy::text::FontSource::Handle(mono)
    );
}

/// Review of #73: the plugin in an app with no theme leaves terminals alone
/// rather than failing every frame.
#[test]
fn the_plugin_without_a_theme_does_nothing() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevscode_terminal::BevscodeTerminalPlugin));
    let terminal = app.world_mut().spawn((TerminalView, ThemedTerminal)).id();
    let own = app.world().get::<BackgroundColor>(terminal).map(|b| b.0);
    app.update();
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(terminal).map(|b| b.0),
        own
    );
}
