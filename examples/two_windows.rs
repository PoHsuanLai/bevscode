//! One editor in each of two windows. The widgets query no `PrimaryWindow`:
//! each sizes from its own node and scale factor, so the second window can
//! sit on a monitor with another scale. Each window's UI belongs to its
//! camera through `UiTargetCamera`.
//!
//! Run: `cargo run --example two_windows`

use bevy::camera::RenderTarget;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::window::WindowRef;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — first window",
            (800, 600),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_systems(Startup, setup)
        .run();
}

fn setup(
    primary: Single<Entity, With<bevy::window::PrimaryWindow>>,
    asset_server: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let second = commands
        .spawn(Window {
            title: "bevscode — second window".into(),
            resolution: (700, 500).into(),
            ..default()
        })
        .id();
    let mut first_editor = None;
    for (window, text) in [
        (*primary, "// The first window.\n"),
        (second, "// The second window.\n"),
    ] {
        let camera = commands
            .spawn((
                Camera2d,
                RenderTarget::Window(WindowRef::Entity(window)),
                Camera {
                    clear_color: ClearColorConfig::Custom(
                        bevy_code_editor::settings::DEFAULT_BACKGROUND,
                    ),
                    ..default()
                },
            ))
            .id();
        let row = bevy_code_editor::gutter::spawn_code_editor(
            &mut commands,
            (
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                UiTargetCamera(camera),
            ),
            (
                CodeEditor,
                examples_common::fira_mono(&asset_server, 14.0),
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            ),
        );
        first_editor.get_or_insert(row.editor);
    }
    if let Some(editor) = first_editor {
        focus.set(editor, FocusCause::Navigated);
    }
}
