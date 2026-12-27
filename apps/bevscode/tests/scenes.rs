//! The widgets composed in `bsn!` the way a host writes a layout: every
//! widget, its content and its links are scene entries, spawned with the
//! app's widget plugins and no window.

use bevscode_app::WidgetPlugins;
use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::RenderPlugin;
use bevy::scene::bsn;
use bevy::text::FontSource;
use bevy::winit::WinitPlugin;
use bevy_code_editor::gutter::{EditorPartOf, EditorParts, LineNumbers};
use bevy_code_editor::prelude::{CodeEditor, GrammarName, TextSource};
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::{RopeBuffer, TextEditor};
use bevy_terminal_emulator::prelude::{TerminalConfig, TerminalView};
use bevy_tree_sitter::TreeSitterGrammar;

fn app() -> App {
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
            .disable::<WinitPlugin>(),
    )
    .add_plugins(WidgetPlugins)
    .insert_resource(UiTheme(bevscode::dark_theme()));
    app.finish();
    app.cleanup();
    app
}

fn update(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

fn all<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world.query_filtered::<Entity, F>().iter(world).collect()
}

fn text(app: &App, entity: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(entity)
        .unwrap()
        .rope()
        .to_string()
}

/// Two standard editors in one layout: each gutter shows its own editor
/// (`#CodeEditor` is scoped to each included scene), and each editor has
/// the text and grammar its scene gave it.
#[test]
fn two_editors_side_by_side_with_their_own_content() {
    let mut app = app();
    app.world_mut()
        .spawn_scene(bsn! {
            Node { width: percent(100), height: percent(100) }
            Children [
                @bevscode::code_editor(bsn! { TextSource("fn left() {}\n") GrammarName("rust") })
                Node { flex_grow: 1.0 }
                --
                @bevscode::code_editor(bsn! { TextSource("[right]\n") GrammarName("toml") })
                Node { flex_grow: 1.0 }
            ]
        })
        .unwrap();
    update(&mut app, 3);
    let editors = all::<With<CodeEditor>>(&mut app);
    assert_eq!(editors.len(), 2);
    let mut texts: Vec<String> = editors.iter().map(|e| text(&app, *e)).collect();
    texts.sort();
    assert_eq!(texts, ["[right]\n", "fn left() {}\n"]);
    for editor in editors {
        let world = app.world();
        let parts = world.get::<EditorParts>(editor).unwrap().parts().to_vec();
        assert_eq!(parts.len(), 5, "{editor}'s gutter");
        let row = world.get::<ChildOf>(editor).unwrap().parent();
        for part in parts {
            assert_eq!(world.get::<ChildOf>(part).unwrap().parent(), row);
        }
        assert!(world.get::<TreeSitterGrammar>(editor).is_some());
    }
}

/// A host places a gutter part anywhere in its tree and names the editor.
#[test]
fn a_host_placed_part_names_its_editor() {
    let mut app = app();
    app.world_mut()
        .spawn_scene(bsn! {
            Node
            Children [
                LineNumbers EditorPartOf(#Code)
                --
                Node Children [ #Code CodeEditor TextSource("a\nb\n") ]
            ]
        })
        .unwrap();
    update(&mut app, 2);
    let editor = all::<With<CodeEditor>>(&mut app)[0];
    let parts = app.world().get::<EditorParts>(editor).unwrap().parts();
    assert_eq!(parts.len(), 1);
    assert!(app.world().get::<LineNumbers>(parts[0]).is_some());
}

/// The terminal and the plain text input are scene entries too.
#[test]
fn a_terminal_and_a_text_input_in_a_scene() {
    let mut app = app();
    app.world_mut()
        .spawn_scene(bsn! {
            Node { flex_direction: FlexDirection::Column }
            Children [
                TextEditor TextSource("query")
                --
                #Shell
                TerminalView
                // No shell: the session fails once (`TerminalSessionFailed`,
                // logged) and isn't retried.
                TerminalConfig
                Node { height: px(200) }
            ]
        })
        .unwrap();
    update(&mut app, 2);
    let terminals = all::<With<TerminalView>>(&mut app);
    assert_eq!(terminals.len(), 1);
    assert_eq!(
        app.world().get::<Name>(terminals[0]).map(Name::as_str),
        Some("Shell")
    );
    let inputs = all::<(With<TextEditor>, Without<CodeEditor>)>(&mut app);
    assert_eq!(inputs.len(), 1);
    assert_eq!(text(&app, inputs[0]), "query");
}

/// A markdown view next to an editor in one layout.
#[test]
fn markdown_beside_an_editor() {
    let mut app = app();
    app.world_mut()
        .spawn_scene(bsn! {
            Node
            Children [
                @bevscode::code_editor(())
                --
                @bevscode::markdown("# Title\n\nBody.")
            ]
        })
        .unwrap();
    update(&mut app, 3);
    assert_eq!(all::<With<CodeEditor>>(&mut app).len(), 1);
    assert_eq!(all::<With<bevscode::ThemedMarkdown>>(&mut app).len(), 1);
}

/// The app's layout fits its window with a file longer than the window:
/// the column was at least as tall as the editor's text, so the terminal's
/// bottom and the status bar ran off the window.
#[test]
fn the_layout_fits_the_window_whatever_the_file() {
    use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
    use bevy::ui::UiGlobalTransform;
    use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};
    let mut app = app();
    let size = UVec2::new(1280, 800);
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: size,
                    scale_factor: 1.0,
                }),
                ..default()
            },
            viewport: Some(Viewport {
                physical_size: size,
                ..default()
            }),
            ..default()
        },
    ));
    app.world_mut()
        .spawn_scene(bevscode_app::ide_layout(TerminalConfig {
            shell: Some("/bin/sh".into()),
            ..default()
        }))
        .unwrap();
    update(&mut app, 2);
    let editor = all::<With<CodeEditor>>(&mut app)[0];
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::SetText(long));
    update(&mut app, 4);
    let bar = all::<With<bevscode_app::status::StatusBar>>(&mut app)[0];
    let world = app.world();
    let node = world.get::<ComputedNode>(bar).unwrap();
    let center = world.get::<UiGlobalTransform>(bar).unwrap().translation;
    let bottom = center.y + node.size().y / 2.0;
    assert!(node.size().y > 0.0);
    assert!(
        (bottom - size.y as f32).abs() < 0.5,
        "the status bar ends at {bottom}, not the window's bottom"
    );
}

/// The app's layout keeps the editor scene's Feathers Fira Mono; the
/// terminal's is the same with installed Nerd Fonts behind it, for icons.
#[test]
fn the_layouts_editor_and_terminal_are_in_feathers_fira_mono() {
    let mut app = app();
    app.world_mut()
        .spawn_scene(bevscode_app::ide_layout(TerminalConfig {
            shell: Some("/bin/sh".into()),
            ..default()
        }))
        .unwrap();
    update(&mut app, 2);
    let mono: Handle<bevy::text::Font> = app
        .world()
        .resource::<AssetServer>()
        .load(bevy::feathers::constants::fonts::MONO);
    let mono = FontSource::Handle(mono);
    let editor = all::<With<CodeEditor>>(&mut app)[0];
    assert_eq!(app.world().get::<TextFont>(editor).unwrap().font, mono);
    let terminal = all::<With<TerminalView>>(&mut app)[0];
    let FontSource::List(fonts) = &app.world().get::<TextFont>(terminal).unwrap().font else {
        panic!("a list of fonts");
    };
    assert_eq!(fonts[0], mono);
    for family in ["Hack Nerd Font Mono", "Hack Nerd Font"] {
        assert!(fonts.contains(&FontSource::family(family)), "{family}");
    }
    // Review of #84: their icons are wider than a cell.
    assert!(!fonts.contains(&FontSource::family("Symbols Nerd Font Mono")));
}
