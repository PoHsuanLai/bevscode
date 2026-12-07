//! Two `CodeEditor` entities side by side, each with its own state.
//!
//! Shows that the editor is multi-instance:
//!   - Two editors coexist; nothing assumes a single editor.
//!   - Each tracks its own text, cursor, selection, folds and bracket match.
//!   - Clicking an editor focuses it (`bevy::input_focus::InputFocus`), and
//!     keyboard input goes to the focused one.
//!
//! Layout is plain Bevy UI: one camera, a row node, and an editor row in
//! each half. (UI nodes ignore `RenderLayers`; splitting the window between
//! cameras would need `UiTargetCamera` on each half.)
//!
//! Run: `cargo run --example editor_multi`

use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;

const LEFT: &str = "// Left editor\nfn left() -> u32 {\n    1\n}\n";
const RIGHT: &str = "// Right editor\nfn right() -> u32 {\n    2\n}\n";

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevy_code_editor — multi-editor",
            (1600, 900),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_systems(Startup, spawn_two_editors)
        .run();
}

fn spawn_two_editors(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut input_focus: ResMut<bevy::input_focus::InputFocus>,
) {
    commands.spawn(Camera2d);
    let (font, faces) = examples_common::fira_mono(&asset_server, 14.0);

    let split = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                column_gap: px(2),
                ..default()
            },
            // The gap between the halves shows through as a divider.
            BackgroundColor(Color::srgb(0.25, 0.25, 0.28)),
            Name::new("Split"),
        ))
        .id();

    let mut half = |text: &str, name: &'static str| {
        let editor_row = bevy_code_editor::gutter::spawn_code_editor(
            &mut commands,
            (
                Node {
                    flex_basis: px(0),
                    flex_grow: 1.0,
                    height: percent(100),
                    ..default()
                },
                ChildOf(split),
            ),
            (
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
                font.clone(),
                faces.clone(),
                Name::new(name),
            ),
        );
        editor_row.editor
    };
    let left = half(LEFT, "LeftEditor");
    let right = half(RIGHT, "RightEditor");

    input_focus.set(left, bevy::input_focus::FocusCause::Navigated);
    info!("Spawned multi-editor demo: left = {left:?}, right = {right:?}. Click either side to focus.");
}
