//! bevscode under a light theme that knows nothing of bevscode. The theme
//! sets Feathers' surfaces and text light and has none of bevscode's tokens,
//! so the editor falls back to colours derived from its background and
//! text: what an app gets with its own theme before it adds bevscode's
//! tokens (`bevscode::extend_dark_theme` adds the dark ones).
//!
//! Run: `cargo run --example light_host`

use bevy::color::palettes::css;
use bevy::feathers::dark_theme::create_dark_theme;
use bevy::feathers::theme::{ThemeProps, UiTheme};
use bevy::feathers::tokens::semantic;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::scene::bsn;
use bevy_code_editor::prelude::*;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — light host",
            (1000, 700),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .insert_resource(UiTheme(light_theme()))
        .add_systems(Startup, setup)
        .add_observer(focus_new_editor)
        .run();
}

/// Feathers' dark theme with light surfaces and dark text, and no
/// per-surface overrides.
fn light_theme() -> ThemeProps {
    let mut props = create_dark_theme();
    let light = Color::srgb(0.97, 0.97, 0.96);
    let pane = Color::srgb(0.99, 0.99, 0.98);
    for (token, color) in [
        (semantic::SURFACE_WINDOW, light),
        (semantic::SURFACE_PANE_BODY, pane),
        (semantic::SURFACE_PANE_HEADER, light),
        (semantic::SURFACE_SUBPANE_BODY, pane),
        (semantic::TEXT_DEFAULT, Color::srgb(0.12, 0.12, 0.14)),
        (semantic::TEXT_DIM, Color::srgb(0.42, 0.42, 0.45)),
        (semantic::BORDER_DEFAULT, Color::from(css::LIGHT_GRAY)),
    ] {
        props.semantic_base.insert(token, color);
    }
    props.semantic_overrides.clear();
    props
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(Color::srgb(0.97, 0.97, 0.96)),
            ..default()
        },
    ));
    // A patch on the scene's `Node`: inserting a whole `Node` would replace
    // the scene's row layout, or be replaced by it.
    commands.spawn_scene(bsn! {
        @bevscode::code_editor()
        Node {
            width: percent(100),
            height: percent(100),
        }
    });
}

fn focus_new_editor(added: On<Add<CodeEditor>>, mut focus: ResMut<InputFocus>) {
    focus.set(added.entity, FocusCause::Navigated);
}
