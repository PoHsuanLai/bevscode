//! What the examples share, so each example shows only its own subject.
//!
//! - [`ExamplePlugins`]: the editor and what it needs beyond
//!   `DefaultPlugins`, bevscode's gutter visuals, and the examples' keymap;
//!   with `lsp: true` also the language-server adapter and its keys.
//!   `editor_min` spells the list out.
//! - [`default_plugins`]: `DefaultPlugins` with the examples' window and
//!   asset folder.
//! - [`spawn_camera`], [`spawn_editor`]: the usual one-editor window.
//! - The app's jobs the widgets leave out: [`keymap`], [`open_link`],
//!   [`language_service`] (`lsp`), [`terminal`] (`terminal`).

use bevy::app::PluginGroupBuilder;
use bevy::feathers::constants::fonts;
use bevy::prelude::*;
use bevy_code_editor::prelude::*;

pub mod keymap;
#[cfg(all(feature = "lsp", not(target_arch = "wasm32")))]
pub mod language_service;
#[cfg(feature = "lsp")]
pub mod lsp_keymap;
#[cfg(not(target_arch = "wasm32"))]
pub mod open_link;
/// Headless runs (`BEVSCODE_SCREENSHOT`, `BEVSCODE_SCRIPT`).
#[cfg(not(target_arch = "wasm32"))]
pub use bevscode_headless as screenshot;
#[cfg(feature = "terminal")]
pub mod terminal;

/// The editor, its prerequisites, bevscode's gutter visuals and the
/// examples' keys. Add after `DefaultPlugins`.
pub struct ExamplePlugins {
    /// Also the language-server adapter (`LspPlugin`, `EditorLspPlugin`)
    /// and its keys, inert until an editor is attached to a server. Set it
    /// from the example's own feature (`cfg!(feature = "lsp")`): this
    /// crate's `lsp` feature is shared by everything in one build, so it
    /// can't say which example asked for it. Needs this crate's `lsp`
    /// feature.
    pub lsp: bool,
}

impl Plugin for ExamplePlugins {
    fn build(&self, app: &mut App) {
        // bevy_code_editor adds no other crate's plugins: these are what it needs.
        app.add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_tree_sitter::TreeSitterPlugin,
            // Feathers' fonts and cursor icons (it adds `CursorIconPlugin`
            // and `TabNavigationPlugin`).
            bevy::feathers::FeathersPlugins,
            CodeEditorPlugins,
            // Markdown views: hover cards, and bevscode's `markdown` scene.
            bevy_markdown::BevyMarkdownPlugin,
            // Draws the gutter's icons and fold chevrons.
            bevscode::BevscodePlugin,
        ))
        .add_observer(keymap::editor_keymap);
        #[cfg(not(target_arch = "wasm32"))]
        app.add_observer(open_link::open_link);
        #[cfg(feature = "lsp")]
        if self.lsp {
            app.add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
                .add_observer(lsp_keymap::editor_lsp_keymap);
        }
        #[cfg(not(feature = "lsp"))]
        assert!(
            !self.lsp,
            "ExamplePlugins {{ lsp: true }} needs examples_common's `lsp` feature"
        );
    }
}

/// `DefaultPlugins` with a `title`d window of `size` logical pixels, and
/// assets from the examples' `assets` folder. With `BEVSCODE_SCREENSHOT`
/// or `BEVSCODE_SCRIPT` set, the example runs headless ([`screenshot`]).
pub fn default_plugins(
    title: &str,
    size: impl Into<bevy::window::WindowResolution>,
) -> PluginGroupBuilder {
    let plugins = DefaultPlugins
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: title.to_string(),
                resolution: size.into(),
                ..default()
            }),
            ..default()
        })
        .set(AssetPlugin {
            file_path: "assets".into(),
            ..default()
        });
    #[cfg(not(target_arch = "wasm32"))]
    return screenshot::headless_from_env(plugins);
    #[cfg(target_arch = "wasm32")]
    plugins
}

/// A 2D camera clearing to the editor's background.
pub fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(bevy_code_editor::settings::DEFAULT_BACKGROUND),
            ..default()
        },
    ));
}

/// A code editor with the standard gutter, filling the window.
pub fn spawn_editor(mut commands: Commands) {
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

/// The examples' font: Feathers' Fira Mono (Medium; Feathers ships no
/// other weight, so bold is drawn in the same face). Needs
/// `FeathersPlugins`, which [`ExamplePlugins`] adds.
pub fn fira_mono(asset_server: &AssetServer, size: f32) -> (TextFont, MonoFontFaces) {
    (
        TextFont::from_font_size(size).with_font(asset_server.load(fonts::MONO)),
        MonoFontFaces::default(),
    )
}

/// Frame rate and frame time in the window's top-right corner (the
/// examples add it with their `profile` feature).
pub struct PerfOverlayPlugin;

impl Plugin for PerfOverlayPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<bevy::diagnostic::FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default());
        }
        app.add_systems(Startup, spawn_perf_overlay)
            .add_systems(Update, update_perf_overlay);
    }
}

#[derive(Component)]
struct PerfOverlay;

fn spawn_perf_overlay(mut commands: Commands) {
    commands.spawn((
        PerfOverlay,
        Text::new("fps -"),
        TextFont::from_font_size(14.0),
        TextColor(Color::srgb(0.9, 0.9, 0.2)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            ..default()
        },
        GlobalZIndex(i32::MAX),
    ));
}

fn update_perf_overlay(
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut overlay: Query<&mut Text, With<PerfOverlay>>,
) {
    use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
    let Ok(mut text) = overlay.single_mut() else {
        return;
    };
    let smoothed = |path: &bevy::diagnostic::DiagnosticPath| {
        diagnostics
            .get(path)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0)
    };
    let fps = smoothed(&FrameTimeDiagnosticsPlugin::FPS);
    let frame_ms = smoothed(&FrameTimeDiagnosticsPlugin::FRAME_TIME);
    text.0 = format!("fps {fps:>5.1}   frame {frame_ms:>5.2} ms");
}
