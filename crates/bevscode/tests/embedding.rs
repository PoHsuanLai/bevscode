//! Embedding harness (design D2): a host adds `CodeEditorPlugins` to a
//! headless app, then every prerequisite *after* it, and builds the app the
//! way `App::run` does. bevscode must add none of those plugins itself (a
//! second add panics) and must not depend on their order.

use bevscode::prelude::CodeEditorPlugins;
use bevscode::types::CodeEditor;
use bevy::prelude::*;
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

/// Everything bevscode leaves to the app: the parts of `DefaultPlugins` a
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
    app.add_plugins(bevscode::deps::bevy_resvg::plugin::SvgPlugin);
    // The editor needs tempera's theme; the LSP popups need all of
    // `TemperaPlugins`, which wants Bevy's UI widgets.
    #[cfg(not(feature = "lsp"))]
    app.add_plugins(bevscode::deps::tempera::theme::ThemePlugin);
    #[cfg(feature = "lsp")]
    app.add_plugins((
        bevy::picking::DefaultPickingPlugins,
        bevy::ui_widgets::UiWidgetsPlugins,
        bevscode::deps::tempera::TemperaPlugins,
        bevy_lsp::LspPlugin,
        bevy_markdown::BevyMarkdownPlugin,
    ));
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
    app.add_plugins((
        bevscode::deps::tempera::theme::ThemePlugin,
        bevscode::deps::bevy_resvg::plugin::SvgPlugin,
    ));
    #[cfg(feature = "lsp")]
    app.add_plugins((bevy_lsp::LspPlugin, bevy_markdown::BevyMarkdownPlugin));
    // No `TreeSitterPlugin`.
    app.finish();
}
