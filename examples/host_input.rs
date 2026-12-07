//! The host's own input next to an editor. The arrow keys move the host's
//! square, but only while the editor doesn't have focus: the host reads
//! `InputFocus`, the same resource the editor's keys go through. F1 gives
//! focus to the editor or takes it away; clicking the editor focuses it too.
//!
//! Run: `cargo run --example host_input`

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — host input",
            (1100, 700),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_systems(Startup, setup)
        .add_systems(Update, (toggle_focus, move_square, show_owner))
        .run();
}

#[derive(Component)]
struct Square;

#[derive(Component)]
struct Owner;

fn setup(asset_server: Res<AssetServer>, mut commands: Commands) {
    examples_common::spawn_camera(commands.reborrow());
    commands.spawn((
        Square,
        Sprite::from_color(Color::srgb(0.9, 0.5, 0.2), Vec2::splat(40.0)),
        Transform::from_xyz(250.0, 0.0, 1.0),
    ));
    commands.spawn((
        Owner,
        Text::new(""),
        TextLayout::justify(Justify::Right),
        // In the right half, beside the editor rather than under it.
        Node {
            position_type: PositionType::Absolute,
            bottom: px(12),
            left: percent(50),
            right: px(12),
            ..default()
        },
    ));
    bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            width: percent(50),
            height: percent(100),
            ..default()
        },
        (
            CodeEditor,
            examples_common::fira_mono(&asset_server, 14.0),
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(
                "// F1 focuses this editor or leaves it.\n// Arrow keys move the square while it isn't focused.\n",
            )),
        ),
    );
}

fn toggle_focus(
    keys: Res<ButtonInput<KeyCode>>,
    editor: Single<Entity, With<CodeEditor>>,
    mut focus: ResMut<InputFocus>,
) {
    if !keys.just_pressed(KeyCode::F1) {
        return;
    }
    if focus.get() == Some(*editor) {
        focus.clear();
    } else {
        focus.set(*editor, FocusCause::Navigated);
    }
}

fn move_square(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    focus: Res<InputFocus>,
    editors: Query<(), With<CodeEditor>>,
    mut square: Single<&mut Transform, With<Square>>,
) {
    // The editor has the keys while it has focus.
    if focus.get().is_some_and(|e| editors.contains(e)) {
        return;
    }
    let mut step = Vec2::ZERO;
    for (key, dir) in [
        (KeyCode::ArrowLeft, Vec2::NEG_X),
        (KeyCode::ArrowRight, Vec2::X),
        (KeyCode::ArrowUp, Vec2::Y),
        (KeyCode::ArrowDown, Vec2::NEG_Y),
    ] {
        if keys.pressed(key) {
            step += dir;
        }
    }
    square.translation += (step * 300.0 * time.delta_secs()).extend(0.0);
}

fn show_owner(
    focus: Res<InputFocus>,
    editors: Query<(), With<CodeEditor>>,
    mut text: Single<&mut Text, With<Owner>>,
) {
    let owner = if focus.get().is_some_and(|e| editors.contains(e)) {
        "keys: editor (F1 to leave)"
    } else {
        "keys: host (arrows move the square; F1 for the editor)"
    };
    if text.0 != owner {
        text.0 = owner.into();
    }
}
