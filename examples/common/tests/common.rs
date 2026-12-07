//! `ExamplePlugins` meets every prerequisite; with the `terminal` feature,
//! the theme's terminal colours reach a terminal (the app-side copy in
//! `examples_common::terminal`), and bevscode's dark ANSI defaults are the
//! terminal's own.

use bevy::prelude::*;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::RenderPlugin;
use bevy::winit::WinitPlugin;
use bevy_code_editor::prelude::CodeEditor;

#[test]
fn the_example_plugins_start_with_an_editor() {
    let mut app = App::new();
    app.add_plugins(
        examples_common::default_plugins("test", (800, 600))
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins(examples_common::ExamplePlugins { lsp: false })
    .add_systems(
        Startup,
        (examples_common::spawn_camera, examples_common::spawn_editor),
    );
    app.finish();
    app.cleanup();
    for _ in 0..3 {
        app.update();
    }
    // Review of #68: this crate's `lsp` feature is shared by the whole
    // build, so it alone must not add the adapter to an example that
    // didn't ask for it.
    #[cfg(feature = "lsp")]
    assert!(!app.is_plugin_added::<bevy_lsp::LspPlugin>());
    let world = app.world_mut();
    let editors = world
        .query_filtered::<(), With<CodeEditor>>()
        .iter(world)
        .count();
    assert_eq!(editors, 1);
}

#[cfg(feature = "terminal")]
mod terminal {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::feathers::theme::UiTheme;
    use bevy::prelude::*;
    use bevy_terminal_emulator::prelude::*;
    use examples_common::terminal as terminal_theme;

    #[test]
    fn the_dark_themes_ansi_colours_are_the_terminals_defaults() {
        let colors =
            bevscode::terminal_colors(&UiTheme(bevscode::dark_theme()), Default::default());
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

    /// Review of #66: a terminal missing one colour component matched nothing,
    /// so none of its colours were themed.
    #[test]
    fn a_terminal_missing_a_colour_component_is_still_themed() {
        let mut world = World::new();
        let theme = UiTheme(bevscode::dark_theme());
        let colors = bevscode::terminal_colors(&theme, Default::default());
        world.insert_resource(theme);
        let terminal = world.spawn(TerminalView).id();
        world
            .entity_mut(terminal)
            .remove::<bevy_instanced_text::TextSelectionColor>();
        world
            .run_system_once(terminal_theme::theme_terminals)
            .unwrap();
        assert_eq!(
            world.get::<BackgroundColor>(terminal).unwrap().0,
            colors.background.unwrap()
        );
    }

    /// Review of #66: moving a terminal onto another surface (Feathers'
    /// `ThemeContext`) didn't re-theme it.
    #[test]
    fn a_new_surface_context_rethemes_the_terminal() {
        use bevy::feathers::theme::{SurfaceLevel, ThemeContext};
        use bevy::feathers::tokens::semantic;
        let raised = Color::srgb(0.2, 0.1, 0.3);
        let mut props = bevscode::dark_theme();
        props
            .semantic_overrides
            .entry(SurfaceLevel::Highest)
            .or_default()
            .insert(semantic::SURFACE_PANE_BODY, raised);
        let mut world = World::new();
        world.insert_resource(UiTheme(props));
        let terminal = world.spawn(TerminalView).id();
        // One system across runs, so it sees only what changed since.
        let theme_terminals = world.register_system(terminal_theme::theme_terminals);
        world.run_system(theme_terminals).unwrap();
        assert_ne!(world.get::<BackgroundColor>(terminal).unwrap().0, raised);
        world
            .entity_mut(terminal)
            .insert(ThemeContext(SurfaceLevel::Highest));
        world.run_system(theme_terminals).unwrap();
        assert_eq!(world.get::<BackgroundColor>(terminal).unwrap().0, raised);
    }
}
