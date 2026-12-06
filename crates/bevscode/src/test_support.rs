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

/// A headless app with `CodeEditorPlugin` and real keyboard dispatch: key
/// presses written as `KeyboardInput` messages reach the focused editor.
pub(crate) fn input_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    add_text_plugins(&mut app);
    app.add_plugins((
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    app.add_plugins(crate::plugin::CodeEditorPlugin);
    add_editor_prerequisites(&mut app);
    // Focused input is only dispatched when a primary window exists.
    app.world_mut()
        .spawn((bevy::window::Window::default(), bevy::window::PrimaryWindow));
    finish(&mut app);
    app
}

/// Spawn a `CodeEditor` with `text`, focus it and run one frame.
pub(crate) fn spawn_focused_editor(app: &mut App, text: &str) -> Entity {
    let entity = app
        .world_mut()
        .spawn((
            crate::types::CodeEditor,
            crate::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                bevy_instanced_text_editor::RopeBuffer::new(text),
            ),
        ))
        .id();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(entity, bevy::input_focus::FocusCause::Navigated);
    app.update();
    entity
}

/// Write one key press for the next frame.
pub(crate) fn press_key(
    app: &mut App,
    key_code: KeyCode,
    logical_key: bevy::input::keyboard::Key,
    text: Option<&str>,
) {
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key,
            state: bevy::input::ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
}
