//! The embedding app's logic, run natively: what the JavaScript calls do to
//! the world, minus the browser.

use bevscode_web::{EditorPlugins, Embed, EmbedBridge, EmbedCommand, EmbedPlugin};
use bevy::camera::RenderTarget;
use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::RenderPlugin;
use bevy::window::WindowRef;
use bevy::winit::WinitPlugin;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_tree_sitter::TreeSitterGrammar;

fn app() -> (App, EmbedBridge) {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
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
            .disable::<WinitPlugin>()
            .disable::<bevy::log::LogPlugin>(),
    )
    .add_plugins((EditorPlugins, EmbedPlugin))
    .insert_resource(UiTheme(bevscode::dark_theme()));
    app.finish();
    app.cleanup();
    let bridge = app.world().resource::<EmbedBridge>().clone();
    (app, bridge)
}

fn mount(bridge: &EmbedBridge, id: u32, text: &str, language: Option<&str>) {
    bridge.send(EmbedCommand::Mount {
        id,
        canvas: format!("#c{id}"),
        text: text.into(),
        language: language.map(Into::into),
    });
}

fn editor(app: &mut App, id: u32) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query::<(Entity, &Embed)>()
        .iter(world)
        .find(|(_, embed)| embed.id == id)
        .map(|(entity, _)| entity)
}

fn text(app: &App, editor: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(editor)
        .unwrap()
        .rope()
        .to_string()
}

fn update(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

#[test]
fn a_mount_makes_a_window_camera_and_editor() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "fn main() {}\n", Some("rust"));
    update(&mut app, 2);
    let editor = editor(&mut app, 1).expect("the editor");
    let world = app.world();
    let embed = world.get::<Embed>(editor).unwrap();
    let window = world.get::<Window>(embed.window).unwrap();
    assert_eq!(window.canvas.as_deref(), Some("#c1"));
    assert!(window.fit_canvas_to_parent);
    assert!(matches!(
        world.get::<RenderTarget>(embed.camera),
        Some(RenderTarget::Window(WindowRef::Entity(w))) if *w == embed.window
    ));
    assert_eq!(
        world.get::<UiTargetCamera>(embed.row).map(|c| c.entity()),
        Some(embed.camera)
    );
    assert!(world.get::<TreeSitterGrammar>(editor).is_some());
    assert_eq!(text(&app, editor), "fn main() {}\n");
    assert_eq!(bridge.lock().texts[&1], "fn main() {}\n");
    // Mounting isn't a user edit.
    assert!(bridge.lock().changed.is_empty());
}

#[test]
fn set_text_replaces_quietly_and_user_edits_are_reported() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "one\ntwo\n", None);
    update(&mut app, 2);
    bridge.send(EmbedCommand::SetText {
        id: 1,
        text: "alpha\nbeta\n".into(),
    });
    // Read back at once, before a frame.
    assert_eq!(bridge.lock().texts[&1], "alpha\nbeta\n");
    update(&mut app, 3);
    let editor = editor(&mut app, 1).unwrap();
    assert_eq!(text(&app, editor), "alpha\nbeta\n");
    assert!(bridge.lock().changed.is_empty());

    // An edit through the editor's own queue stands in for typing.
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::DeleteLine);
    update(&mut app, 2);
    let now = text(&app, editor);
    assert_ne!(now, "alpha\nbeta\n");
    assert_eq!(bridge.lock().texts[&1], now);
    assert_eq!(bridge.lock().changed, vec![1]);
}

/// The page focuses or fills an editor right after creating it, before the
/// app has spawned it: those commands wait a frame instead of being lost.
#[test]
fn commands_right_after_a_mount_apply_once_it_exists() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "old\n", None);
    bridge.send(EmbedCommand::SetText {
        id: 1,
        text: "new\n".into(),
    });
    bridge.send(EmbedCommand::Focus { id: 1 });
    update(&mut app, 4);
    let editor = editor(&mut app, 1).unwrap();
    assert_eq!(text(&app, editor), "new\n");
    assert_eq!(
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get(),
        Some(editor)
    );
}

#[test]
fn set_language_switches_or_removes_the_grammar() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "x = 1\n", None);
    update(&mut app, 2);
    let editor = editor(&mut app, 1).unwrap();
    assert!(app.world().get::<TreeSitterGrammar>(editor).is_none());
    bridge.send(EmbedCommand::SetLanguage {
        id: 1,
        language: Some("python".into()),
    });
    update(&mut app, 1);
    assert!(app.world().get::<TreeSitterGrammar>(editor).is_some());
    bridge.send(EmbedCommand::SetLanguage {
        id: 1,
        language: Some("cobol".into()),
    });
    update(&mut app, 1);
    assert!(app.world().get::<TreeSitterGrammar>(editor).is_none());
}

/// On the web the first editor's window is made with the app (the renderer
/// needs a primary window then); mounting adopts it instead of adding one.
#[test]
fn the_first_mount_adopts_a_matching_primary_window() {
    let (mut app, bridge) = app();
    let primary = app
        .world_mut()
        .spawn((
            bevscode_web::embed_window("#c1".into()),
            bevy::window::PrimaryWindow,
        ))
        .id();
    mount(&bridge, 1, "a\n", None);
    mount(&bridge, 2, "b\n", None);
    update(&mut app, 2);
    let first = editor(&mut app, 1).unwrap();
    let second = editor(&mut app, 2).unwrap();
    let world = app.world();
    assert_eq!(world.get::<Embed>(first).unwrap().window, primary);
    assert_ne!(world.get::<Embed>(second).unwrap().window, primary);
    let world = app.world_mut();
    assert_eq!(world.query::<&Window>().iter(world).count(), 2);

    // Unmounting keeps the primary window for the next editor, which takes
    // it over (the JS side moves the same canvas to the new editor).
    bridge.send(EmbedCommand::Unmount { id: 1 });
    update(&mut app, 2);
    assert!(app.world().get_entity(primary).is_ok());
    bridge.send(EmbedCommand::Mount {
        id: 3,
        canvas: "#c1".into(),
        text: "c\n".into(),
        language: None,
    });
    update(&mut app, 2);
    let third = editor(&mut app, 3).unwrap();
    assert_eq!(app.world().get::<Embed>(third).unwrap().window, primary);
}

#[test]
fn two_editors_are_independent_and_unmount_cleans_up() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "first\n", None);
    mount(&bridge, 2, "second\n", None);
    update(&mut app, 2);
    let first = editor(&mut app, 1).unwrap();
    let second = editor(&mut app, 2).unwrap();
    let (a, b) = {
        let world = app.world();
        (
            world.get::<Embed>(first).unwrap(),
            world.get::<Embed>(second).unwrap(),
        )
    };
    assert_ne!(a.window, b.window);
    assert_ne!(a.camera, b.camera);
    let (window, camera, row) = (a.window, a.camera, a.row);
    assert_eq!(text(&app, second), "second\n");

    bridge.send(EmbedCommand::Unmount { id: 1 });
    update(&mut app, 2);
    let world = app.world();
    for entity in [window, camera, row, first] {
        assert!(world.get_entity(entity).is_err(), "{entity} survived");
    }
    assert!(world.get_entity(second).is_ok());
    assert!(!bridge.lock().texts.contains_key(&1));
}

/// `destroy()` then a new editor in one tick: the new editor takes the
/// window the old one leaves, instead of a second window on its canvas.
#[test]
fn a_mount_in_the_same_batch_as_an_unmount_takes_its_window() {
    let (mut app, bridge) = app();
    let primary = app
        .world_mut()
        .spawn((
            bevscode_web::embed_window("#c1".into()),
            bevy::window::PrimaryWindow,
        ))
        .id();
    mount(&bridge, 1, "a\n", None);
    update(&mut app, 2);
    bridge.send(EmbedCommand::Unmount { id: 1 });
    bridge.send(EmbedCommand::Mount {
        id: 2,
        canvas: "#c1".into(),
        text: "b\n".into(),
        language: None,
    });
    update(&mut app, 2);
    let second = editor(&mut app, 2).unwrap();
    assert_eq!(app.world().get::<Embed>(second).unwrap().window, primary);
    let world = app.world_mut();
    assert_eq!(world.query::<&Window>().iter(world).count(), 1);
}

/// A user's edit applied in the same frame as the host's `SetText` is still
/// the user's: only reaching exactly the host's text is quiet.
#[test]
fn a_user_edit_in_the_frame_of_a_set_text_is_reported() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "one\n", None);
    update(&mut app, 2);
    let editor = editor(&mut app, 1).unwrap();
    bridge.send(EmbedCommand::SetText {
        id: 1,
        text: "alpha\nbeta\n".into(),
    });
    // The command reaches the editor's queue; the user's edit follows it
    // there before the frame applies both.
    app.world_mut().run_schedule(First);
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::DeleteLine);
    update(&mut app, 2);
    let now = text(&app, editor);
    assert_ne!(now, "alpha\nbeta\n");
    assert_eq!(bridge.lock().texts[&1], now);
    assert_eq!(bridge.lock().changed, vec![1]);
}

/// The languages the page is told about are the ones the crate's features
/// bundle; dropping a feature fails here, not silently in the page.
#[test]
fn the_page_gets_every_bundled_language() {
    for language in [
        "rust",
        "c",
        "python",
        "javascript",
        "typescript",
        "json",
        "toml",
    ] {
        assert!(bevscode_web::LANGUAGES.contains(&language), "{language}");
        assert!(
            bevy_tree_sitter::grammars::by_name(language).is_some(),
            "{language}"
        );
    }
}

/// A mounted editor draws in Feathers' Fira Mono (Bevy's default font is a
/// subset without `…` or box drawing).
#[test]
fn a_mounted_editor_is_in_feathers_fira_mono() {
    let (mut app, bridge) = app();
    mount(&bridge, 1, "fn main() {}\n", None);
    update(&mut app, 3);
    let editor = editor(&mut app, 1).expect("an editor");
    let mono: Handle<bevy::text::Font> = app
        .world()
        .resource::<AssetServer>()
        .load(bevy::feathers::constants::fonts::MONO);
    assert_eq!(
        app.world().get::<TextFont>(editor).unwrap().font,
        bevy::text::FontSource::Handle(mono)
    );
}
