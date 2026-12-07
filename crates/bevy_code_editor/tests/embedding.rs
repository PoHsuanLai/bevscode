//! Embedding harness (design D2): a host adds `CodeEditorPlugins` to a
//! headless app, then every prerequisite *after* it, and builds the app the
//! way `App::run` does. bevy_code_editor must add none of those plugins itself (a
//! second add panics) and must not depend on their order.

use bevy::prelude::*;
use bevy_code_editor::prelude::CodeEditorPlugins;
use bevy_code_editor::types::CodeEditor;
use bevy_instanced_text::{DisplayLayout, InstancedText};
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, OnEdit, RopeBuffer};

/// `CodeEditorPlugins` first, then what it needs, then `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(CodeEditorPlugins);
    add_prerequisites(&mut app);
    app.finish();
    app.cleanup();
    app
}

/// Everything bevy_code_editor leaves to the app: the parts of `DefaultPlugins` a
/// headless app needs, the shared text stack, and the sibling crates.
fn add_prerequisites(app: &mut App) {
    app.add_plugins((
        bevy::input::InputPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(bevy_instanced_text::InstancedTextPlugins);
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    app.add_plugins(bevy_tree_sitter::TreeSitterPlugin);
    #[cfg(feature = "lsp")]
    app.add_plugins(bevy_lsp::LspPlugin);
}

fn spawn_editor(app: &mut App, text: &str, color: Color) -> Entity {
    app.world_mut()
        .spawn((
            CodeEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            TextColor(color),
            Node {
                width: Val::Px(400.0),
                height: Val::Px(300.0),
                ..default()
            },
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

#[derive(Resource, Default)]
struct EditedEntities(Vec<Entity>);

/// Design D21: the editor and its popup behaviours run with no render
/// plugin at all: an editor edits, and a popup under it navigates, accepts
/// and asks to close.
#[test]
fn the_editor_and_its_popups_behave_without_rendering() {
    use bevy::ui_widgets::{Activate, ActiveDescendant, ListBox, ListItem, RequestClose};
    use bevy_code_editor::popup::{
        Dismiss, ListAccept, ListController, ListMove, ListStep, TextAnchor,
    };

    #[derive(Resource, Default)]
    struct Seen {
        activated: Vec<Entity>,
        close_requests_at_owner: Vec<Entity>,
    }

    let mut app = host_app();
    assert!(app.get_sub_app(bevy::render::RenderApp).is_none());
    assert!(!app.is_plugin_added::<bevy::render::RenderPlugin>());

    let editor = spawn_editor(&mut app, "fn main() {}\n", Color::WHITE);
    app.update();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(editor, bevy::input_focus::FocusCause::Navigated);
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::Replace {
            range: 3..7,
            text: "start".into(),
        });
    app.update();
    assert_eq!(text_of(&app, editor), "fn start() {}\n");

    app.init_resource::<Seen>();
    app.add_observer(|a: On<Activate>, mut seen: ResMut<Seen>| seen.activated.push(a.entity));
    app.add_observer(move |close: On<RequestClose>, mut seen: ResMut<Seen>| {
        // The request bubbles from the popup up to its owner.
        if close.event().source == editor && close.original_event_target() != editor {
            seen.close_requests_at_owner.push(editor);
        }
    });
    // A completion-style popup: anchored in the editor, a list it drives.
    let anchor = app
        .world_mut()
        .spawn((TextAnchor { offset: 3 }, ChildOf(editor)))
        .id();
    let list = app
        .world_mut()
        .spawn((ListBox, Dismiss, ChildOf(anchor)))
        .id();
    let rows: Vec<Entity> = (0..3)
        .map(|_| app.world_mut().spawn((ListItem, ChildOf(list))).id())
        .collect();
    app.world_mut()
        .entity_mut(editor)
        .insert(ListController { list });
    app.update();

    for step in [ListStep::Next, ListStep::Next] {
        app.world_mut().trigger(ListMove {
            entity: editor,
            step,
        });
    }
    app.world_mut().flush();
    assert_eq!(
        app.world().get::<ActiveDescendant>(list).unwrap().0,
        Some(rows[1])
    );
    app.world_mut().trigger(ListAccept { entity: editor });
    app.world_mut().flush();
    assert_eq!(app.world().resource::<Seen>().activated, [rows[1]]);

    // Escape while the editor (the owner) has focus asks the popup to close.
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code: KeyCode::Escape,
            logical_key: bevy::input::keyboard::Key::Escape,
            state: bevy::input::ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    app.update();
    assert_eq!(
        app.world().resource::<Seen>().close_requests_at_owner,
        [editor]
    );
}

#[test]
fn two_editors_light_and_dark_build_and_edit_independently() {
    let mut app = host_app();
    app.init_resource::<EditedEntities>();
    app.add_observer(|t: On<OnEdit>, mut seen: ResMut<EditedEntities>| {
        seen.0.push(t.event().entity);
    });

    let light = spawn_editor(&mut app, "fn light() {}\n", Color::BLACK);
    let dark = spawn_editor(&mut app, "fn dark() {}\n", Color::WHITE);
    for _ in 0..3 {
        app.update();
    }
    for editor in [light, dark] {
        let layout = app.world().get::<DisplayLayout>(editor).unwrap();
        assert!(!layout.lines.is_empty(), "every editor is laid out");
    }

    app.world_mut()
        .get_mut::<CodeEditQueue>(light)
        .unwrap()
        .push(CodeEdit::Replace {
            range: 3..8,
            text: "bright".into(),
        });
    app.update();

    assert_eq!(text_of(&app, light), "fn bright() {}\n");
    assert_eq!(
        text_of(&app, dark),
        "fn dark() {}\n",
        "the other editor is untouched"
    );
    assert_eq!(
        app.world().resource::<EditedEntities>().0,
        vec![light],
        "only the edited editor reports an edit"
    );
}

#[test]
#[should_panic(expected = "bevy_tree_sitter::TreeSitterPlugin")]
fn a_missing_prerequisite_is_named_when_the_app_is_built() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(CodeEditorPlugins);
    app.add_plugins((
        bevy::input::InputPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
    ));
    app.add_plugins(bevy_instanced_text::InstancedTextPlugins);
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    #[cfg(feature = "lsp")]
    app.add_plugins(bevy_lsp::LspPlugin);
    // No `TreeSitterPlugin`.
    app.finish();
}
