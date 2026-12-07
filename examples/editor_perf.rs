//! Performance test example with a very large file (sqlite3.c - 150k+ lines)
//!
//! This example loads sqlite3.c to test scrolling performance, viewport culling,
//! and entity pooling with a massive codebase.

use bevy::prelude::*;
use bevy_code_editor::prelude::*;

#[cfg(feature = "profile")]
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};

#[path = "support/editor_keymap.rs"]
mod editor_keymap;
#[cfg(feature = "lsp")]
#[path = "support/editor_lsp_keymap.rs"]
mod editor_lsp_keymap;

fn main() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Bevy Code Editor - Performance Test (sqlite3.c - 150k lines)"
                        .to_string(),
                    resolution: (1400, 900).into(),
                    ..default()
                }),
                ..default()
            })
            .set(bevy::asset::AssetPlugin {
                file_path: "assets".into(),
                ..default()
            }),
    )
    // bevy_code_editor adds no other crate's plugins: these are what it needs.
    .add_plugins(bevy_instanced_text::InstancedTextPlugins)
    .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
    .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
    .add_plugins(bevy::picking::cursor::CursorIconPlugin)
    .add_plugins(lsp_prerequisites)
    .add_observer(editor_keymap::editor_keymap)
    .add_plugins(CodeEditorPlugins)
    // Draws the gutter's icons and fold chevrons.
    .add_plugins(bevscode::BevscodePlugin)
    .add_systems(Startup, (setup_camera, spawn_editor))
    .add_systems(PostStartup, setup_editor);

    #[cfg(feature = "profile")]
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_systems(Startup, spawn_perf_overlay)
        .add_systems(Update, update_perf_overlay);

    app.run();
}

fn spawn_editor(mut commands: Commands) {
    bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        CodeEditor,
    );
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(bevy_code_editor::settings::DEFAULT_BACKGROUND),
            ..default()
        },
    ));
}

fn setup_editor(
    mut commands: Commands,
    editor_query: Query<Entity, With<CodeEditor>>,
    asset_server: Res<AssetServer>,
    mut input_focus: ResMut<bevy::input_focus::InputFocus>,
    mut edit_queues: Query<&mut CodeEditQueue>,
) {
    let Ok(entity) = editor_query.single() else {
        return;
    };

    commands.entity(entity).insert((
        TextFont::from_font_size(14.0).with_font(asset_server.load("fonts/FiraMono-Regular.ttf")),
        MonoFontFaces::default().with_bold(asset_server.load("fonts/FiraMono-Medium.ttf")),
    ));

    input_focus.set(entity, bevy::input_focus::FocusCause::Navigated);

    let file_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sqlite3.c");
    let content = match std::fs::read_to_string(&file_path) {
        Ok(content) => {
            println!(
                "Loaded {} with {} lines",
                file_path.display(),
                content.lines().count()
            );
            content
        }
        Err(e) => {
            eprintln!("Failed to load {}: {}", file_path.display(), e);
            format!(
                "// Failed to load sqlite3.c: {}\n// Make sure assets/sqlite3.c exists",
                e
            )
        }
    };

    if let Ok(mut queue) = edit_queues.get_mut(entity) {
        queue.push(CodeEdit::SetText(content));
    }

    commands.entity(entity).insert(TreeSitterGrammar::new(
        bevy_tree_sitter::grammars::c::language().into(),
        bevy_tree_sitter::grammars::c::HIGHLIGHTS_QUERY,
    ));
}

#[cfg(feature = "profile")]
#[derive(Component)]
struct PerfOverlay;

#[cfg(feature = "profile")]
fn spawn_perf_overlay(mut commands: Commands, windows: Query<&Window>) {
    let Ok(window) = windows.single() else {
        return;
    };
    let x = window.width() / 2.0 - 12.0;
    let y = window.height() / 2.0 - 12.0;

    commands.spawn((
        PerfOverlay,
        Text2d::new("fps: -"),
        TextFont::from_font_size(14.0),
        TextColor(Color::srgb(0.9, 0.9, 0.2)),
        bevy::sprite::Anchor::TOP_RIGHT,
        Transform::from_xyz(x, y, 1000.0),
    ));
}

#[cfg(feature = "profile")]
fn update_perf_overlay(
    diagnostics: Res<DiagnosticsStore>,
    mut overlay: Query<&mut Text2d, With<PerfOverlay>>,
) {
    let Ok(mut text) = overlay.single_mut() else {
        return;
    };
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    text.0 = format!("fps {fps:>5.1}   frame {frame_ms:>5.2} ms");
}

/// With the examples' `lsp` feature: the language-server adapter and its
/// keys (inert until an editor is attached to a server).
fn lsp_prerequisites(_app: &mut App) {
    #[cfg(feature = "lsp")]
    _app.add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
        .add_observer(editor_lsp_keymap::editor_lsp_keymap);
}
