//! Shared plumbing for headless unit-test apps.

use bevy::prelude::*;

/// Add the text stack a headless test app needs for layout: `ImagePlugin`,
/// Bevy's `TextPlugin` and the glyph atlas. Without the atlas the engine's
/// `produce_layouts` cannot run. Expects `AssetPlugin` to be added already.
pub(crate) fn add_text_plugins(app: &mut App) {
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins((
        bevy::text::TextPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
    ));
}

/// Add what `CodeEditorPlugin` needs (it adds no other crate's plugins),
/// skipping any the test app already has.
pub(crate) fn add_editor_prerequisites(app: &mut App) {
    if !app.is_plugin_added::<bevy::input_focus::InputFocusPlugin>() {
        app.add_plugins(bevy::input_focus::InputFocusPlugin);
    }
    if !app.is_plugin_added::<bevy::input_focus::InputDispatchPlugin>() {
        app.add_plugins(bevy::input_focus::InputDispatchPlugin);
    }
    if !app.is_plugin_added::<bevy_instanced_text::InstancedTextPlugin>() {
        app.add_plugins(bevy_instanced_text::InstancedTextPlugin);
    }
    if !app.is_plugin_added::<bevy_instanced_text_editor::InstancedTextEditPlugin>() {
        app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    }
    #[cfg(feature = "lsp")]
    if !app.is_plugin_added::<bevy_lsp::LspPlugin>() {
        app.add_plugins(bevy_lsp::LspPlugin);
    }
}

/// Finish building the app the way `App::run` does, so every plugin's
/// `finish` (and its prerequisite checks) runs.
pub(crate) fn finish(app: &mut App) {
    app.finish();
    app.cleanup();
}
