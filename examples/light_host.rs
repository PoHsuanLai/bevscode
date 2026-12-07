//! bevscode under a light theme written without bevscode. The theme sets
//! Feathers' surfaces and text light and adds only two of bevscode's
//! tokens: the editor's background and text, pointed at its own pane
//! surface and text. Everything else follows from those: the editor picks
//! its light syntax preset by background and derives its decorations
//! (line numbers, current line, guides) from background and text. A theme
//! that leaves even those two out gets the editor's own dark colours
//! (`bevscode::extend_dark_theme` adds a dark theme's full set).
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

/// Feathers' dark theme with light surfaces and dark text, no per-surface
/// overrides, and the editor's background and text on those.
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
        .token_assignments
        .insert(bevscode::tokens::EDITOR_BG, semantic::SURFACE_PANE_BODY);
    props
        .token_assignments
        .insert(bevscode::tokens::EDITOR_TEXT, semantic::TEXT_DEFAULT);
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

const SAMPLE: &str = "// Light syntax colours, picked by background.
fn greet(name: &str) -> String {
    let greeting = format!(\"Hello, {name}!\");
    greeting
}
";

/// Focus the scene's editor and give it some Rust to colour.
fn focus_new_editor(
    added: On<Add<CodeEditor>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    focus.set(added.entity, FocusCause::Navigated);
    commands.entity(added.entity).insert((
        bevy_code_editor::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
            bevy_instanced_text_editor::RopeBuffer::new(SAMPLE),
        ),
        bevy_tree_sitter::TreeSitterGrammar::new(
            bevy_tree_sitter::grammars::rust::language().into(),
            bevy_tree_sitter::grammars::rust::HIGHLIGHTS_QUERY,
        ),
    ));
}
