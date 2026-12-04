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
