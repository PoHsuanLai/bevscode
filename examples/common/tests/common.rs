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
