//! An editor drawn into an image instead of a window, shown on a turning
//! sprite. A camera renders to the image and the editor's UI targets that
//! camera with `UiTargetCamera`; nothing in the editor knows. Typing works
//! (keyboard input goes to the focused entity); pointer input would need
//! the host to map the sprite's hit point into the image, which this
//! example leaves out.
//!
//! Run: `cargo run --example render_to_texture`

use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;

const SIZE: UVec2 = UVec2::new(640, 400);

/// The editor and its camera draw on this layer; the window's camera and
/// the sprite showing the image stay on layer 0. Without it the texture
/// camera would also draw the sprite, sampling the image it renders into.
const EDITOR_LAYER: usize = 1;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — render to texture",
            (1000, 700),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_systems(Startup, setup)
        .add_systems(Update, turn)
        .run();
}

#[derive(Component)]
struct Screen;

fn setup(
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let image = images.add(Image::new_target_texture(
        SIZE.x,
        SIZE.y,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));
    // Renders the editor into the image, before the window's camera.
    let texture_camera = commands
        .spawn((
            Camera2d,
            RenderTarget::from(image.clone()),
            RenderLayers::layer(EDITOR_LAYER),
            Camera {
                order: -1,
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
            UiTargetCamera(texture_camera),
            RenderLayers::layer(EDITOR_LAYER),
        ),
        (
            CodeEditor,
            RenderLayers::layer(EDITOR_LAYER),
            examples_common::fira_mono(&asset_server, 16.0),
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(
                "// Rendered into an image.\n// Type: keys reach the focused editor.\n",
            )),
        ),
    );
    focus.set(row.editor, FocusCause::Navigated);

    // The window: the image on a sprite.
    commands.spawn(Camera2d);
    commands.spawn((Screen, Sprite::from_image(image)));
}

fn turn(time: Res<Time>, mut screens: Query<&mut Transform, With<Screen>>) {
    for mut transform in &mut screens {
        transform.rotation = Quat::from_rotation_z(0.15 * (time.elapsed_secs() * 0.7).sin());
    }
}
