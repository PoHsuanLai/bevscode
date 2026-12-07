//! LSP integration example: `bevy_code_editor_lsp` connects the editor to a
//! language server.
//!
//! Diagnostics, inlay hints, document highlights, formatting, rename and
//! navigation come through the editor's models. The completion, hover,
//! signature-help and code-action popups are models without views until
//! bevscode's popup views land. The app starts the language server
//! (`support/language_service.rs`), attaches the editor to it, opens
//! ctrl-clicked links with the OS, and binds the LSP commands
//! (`support/editor_lsp_keymap.rs`).
//!
//! Run: `cargo run --example editor_lsp --features lsp`. Requires
//! `rust-analyzer` on `PATH` (`rustup component add rust-analyzer`).

use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_code_editor::types::CodeEditor;
use bevy_code_editor_lsp::lsp_ui::{attach_lsp, LspClient, LspRequest};
use bevy_lsp::messages::{LspLogReceived, LspShowMessageReceived};

#[path = "support/editor_keymap.rs"]
mod editor_keymap;
#[path = "support/editor_lsp_keymap.rs"]
mod editor_lsp_keymap;
#[path = "support/language_service.rs"]
mod language_service;
#[path = "support/open_link.rs"]
mod open_link;

fn main() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "LSP Integration Example".to_string(),
                    resolution: (1200, 800).into(),
                    ..default()
                }),
                ..default()
            })
            .set(bevy::asset::AssetPlugin {
                file_path: "assets".into(),
                ..default()
            }),
    );

    // bevy_code_editor adds no other crate's plugins: these are what it needs.
    app.add_plugins(bevy_instanced_text::InstancedTextPlugins);
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    app.add_plugins(bevy_tree_sitter::TreeSitterPlugin);
    app.add_plugins(bevy::picking::cursor::CursorIconPlugin);
    app.add_plugins(bevy_lsp::LspPlugin);
    app.add_plugins(CodeEditorPlugins);
    app.add_plugins(bevy_code_editor_lsp::EditorLspPlugin);
    // Draws the gutter's icons and fold chevrons.
    app.add_plugins(bevscode::BevscodePlugin);
    app.add_observer(editor_keymap::editor_keymap)
        .add_observer(open_link::open_link)
        .add_observer(editor_lsp_keymap::editor_lsp_keymap);

    app.add_systems(Startup, (setup_camera, spawn_editor))
        .add_systems(PostStartup, setup_editor)
        .add_systems(Update, (display_lsp_info, log_lsp_server_messages))
        .run();
}

fn log_lsp_server_messages(
    mut logs: MessageReader<LspLogReceived>,
    mut shows: MessageReader<LspShowMessageReceived>,
) {
    for ev in logs.read() {
        info!("[ra log] {:?}: {}", ev.typ, ev.message);
    }
    for ev in shows.read() {
        info!("[ra show] {:?}: {}", ev.typ, ev.message);
    }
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
    mut edit_queues: Query<&mut CodeEditQueue>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let Ok(editor_entity) = editor_query.single() else {
        return;
    };

    commands.entity(editor_entity).insert((
        TextFont::from_font_size(14.0).with_font(asset_server.load("fonts/FiraMono-Regular.ttf")),
        MonoFontFaces::default().with_bold(asset_server.load("fonts/FiraMono-Medium.ttf")),
    ));

    let example_file_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("editor_lsp.rs");
    let rust_code =
        std::fs::read_to_string(&example_file_path).expect("Failed to read example file");

    if let Ok(mut queue) = edit_queues.get_mut(editor_entity) {
        queue.push(CodeEdit::SetText(rust_code.clone()));
    }

    commands
        .entity(editor_entity)
        .insert(TreeSitterGrammar::new(
            bevy_tree_sitter::grammars::rust::language().into(),
            bevy_tree_sitter::grammars::rust::HIGHLIGHTS_QUERY,
        ));

    let file_uri_str = format!("file://{}", example_file_path.to_string_lossy());
    #[cfg(target_os = "windows")]
    let file_uri_str = format!(
        "file:///{}",
        example_file_path.to_string_lossy().replace('\\', "/")
    );

    let doc_uri = lsp_types::Url::parse(&file_uri_str).expect("Failed to parse URI");

    let project_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root_uri =
        lsp_types::Url::from_directory_path(&project_root).expect("Failed to get project root URI");

    let capabilities = bevy_code_editor_lsp::lsp_ui::client_capabilities();

    let service = language_service::spawn_language_service(
        &mut commands,
        &mut lsp_requests,
        "rust-analyzer",
        &[],
        root_uri,
        capabilities,
    );

    attach_lsp(
        &mut commands,
        &mut lsp_requests,
        editor_entity,
        service,
        doc_uri,
        "rust",
        rust_code.to_string(),
    );

    info!("LSP started for file: {:?}", example_file_path);
}

fn display_lsp_info(query: Query<&LspClient, Changed<LspClient>>) {
    if !query.is_empty() {
        debug!("LSP client state changed");
    }
}
