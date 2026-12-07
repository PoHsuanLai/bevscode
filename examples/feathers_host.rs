//! bevscode in a Feathers app. Feathers adds `CursorIconPlugin` and
//! `TabNavigationPlugin` itself, so the app adds the editor's other
//! prerequisites and not those (a second add would panic). The editor
//! comes from bevscode's `code_editor` scene next to a Feathers button,
//! and both take their colours from the same `UiTheme`.
//!
//! Run: `cargo run --example feathers_host`

use bevy::feathers::controls::FeathersButton;
use bevy::feathers::display::caption;
use bevy::feathers::theme::UiTheme;
use bevy::feathers::FeathersPlugins;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::scene::bsn;
use bevy::ui_widgets::Activate;
use bevy_code_editor::prelude::*;
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — Feathers host",
            (1100, 720),
        ))
        .add_plugins(FeathersPlugins)
        // The editor's prerequisites, less what Feathers already added.
        .add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_tree_sitter::TreeSitterPlugin,
            CodeEditorPlugins,
            bevy_markdown::BevyMarkdownPlugin,
            bevscode::BevscodePlugin,
        ))
        .add_observer(examples_common::keymap::editor_keymap)
        .insert_resource(UiTheme(bevscode::dark_theme()))
        .add_systems(Startup, setup)
        .add_observer(focus_new_editor)
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn_scene(bsn! {
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
        }
        Children [
            Node {
                padding: UiRect::all(px(8)),
                column_gap: px(8),
            }
            Children [
                @FeathersButton {
                    @caption: bsn! { @caption("Clear") }
                }
                on(clear_editor)
            ]
            --
            @bevscode::code_editor(())
            Node {
                flex_grow: 1.0,
                min_height: px(0),
            }
        ]
    });
}

fn clear_editor(_: On<Activate>, mut editors: Query<&mut CodeEditQueue, With<CodeEditor>>) {
    for mut queue in &mut editors {
        queue.push(CodeEdit::SetText(String::new()));
    }
}

fn focus_new_editor(added: On<Add<CodeEditor>>, mut focus: ResMut<InputFocus>) {
    focus.set(added.entity, FocusCause::Navigated);
}
