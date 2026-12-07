//! Embedding harness (design D2): a host adds `InstancedTextEditPlugin` to a
//! headless app before its prerequisites, builds the app the way `App::run`
//! does, and runs two editors with opposite themes. Each editor's text,
//! carets, edits and colour stay its own.
//!
//! The plugin still adds `bevy_instanced_text`'s widgets plugin when it is
//! missing, so the host doesn't add that one; item 10 turns that add into a
//! `finish()` assert.

use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text::{InstancedText, SelectionState, TextEditQueue};
use bevy_instanced_text_editor::{InstancedTextEditPlugin, OnEdit, RopeBuffer, TextEditor};

const LIGHT_TEXT: Color = Color::srgb(0.1, 0.1, 0.12);
const DARK_TEXT: Color = Color::srgb(0.9, 0.9, 0.92);

#[derive(Resource, Default)]
struct Edits(Vec<Entity>);

/// `InstancedTextEditPlugin` first, then what it needs, then
/// `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(InstancedTextEditPlugin);
    app.add_plugins(MinimalPlugins);
    app.add_plugins((
        bevy::input::InputPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.finish();
    app.cleanup();
    app.init_resource::<Edits>();
    app.add_observer(|t: On<OnEdit>, mut edits: ResMut<Edits>| edits.0.push(t.event().entity));
    app
}

fn spawn_editor(app: &mut App, text: &str, color: Color) -> Entity {
    app.world_mut()
        .spawn((
            TextEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            TextColor(color),
        ))
        .id()
}

fn text_of(app: &App, entity: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(entity)
        .unwrap()
        .rope()
        .to_string()
}

fn type_at_end(app: &mut App, entity: Entity, s: &str) {
    let len = text_of(app, entity).chars().count();
    app.world_mut()
        .get_mut::<SelectionState>(entity)
        .unwrap()
        .selections
        .set_cursor(len);
    app.world_mut()
        .get_mut::<TextEditQueue>(entity)
        .unwrap()
        .queue_edit(TextEdit::Insert(s.into()));
}

#[test]
fn two_editors_keep_their_text_edits_and_colours_apart() {
    let mut app = host_app();
    let light = spawn_editor(&mut app, "light", LIGHT_TEXT);
    let dark = spawn_editor(&mut app, "dark", DARK_TEXT);
    app.update();

    type_at_end(&mut app, light, "!");
    app.update();
    assert_eq!(text_of(&app, light), "light!");
    assert_eq!(text_of(&app, dark), "dark");
    assert_eq!(app.world().resource::<Edits>().0, vec![light]);

    type_at_end(&mut app, dark, "?");
    app.update();
    assert_eq!(text_of(&app, light), "light!");
    assert_eq!(text_of(&app, dark), "dark?");
    assert_eq!(app.world().resource::<Edits>().0, vec![light, dark]);

    // The editor leaves the host's `TextColor` component alone. Rendered
    // glyph colours are the renderer's, covered by the bevy_code_editor harness.
    assert_eq!(app.world().get::<TextColor>(light).unwrap().0, LIGHT_TEXT);
    assert_eq!(app.world().get::<TextColor>(dark).unwrap().0, DARK_TEXT);
}
