//! Browser-hosted bevy_code_editor editor that talks to rust-analyzer through a
//! WebSocket-to-stdio bridge. Build and serve with `trunk serve` from this
//! directory; see `README.md` for the full setup including the bridge
//! script that proxies the WebSocket to the language server.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("This example targets wasm32-unknown-unknown — build with `trunk serve`.");
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use bevy::prelude::*;
    use bevy_code_editor::prelude::*;
    use bevy_code_editor_lsp::lsp_ui::attach_lsp;
    use bevy_lsp::{LspClient, LspOutbound, LspRequest, WebSocketTransport};

    console_error_panic_hook::set_once();

    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "bevy_code_editor — wasm + LSP".to_string(),
                        canvas: Some("#bevy".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::asset::AssetPlugin {
                    file_path: "assets".into(),
                    ..default()
                }),
        )
        // The editor, the language-server adapter and the examples' keys.
        .add_plugins(examples_common::ExamplePlugins { lsp: true })
        .add_systems(
            Startup,
            (examples_common::spawn_camera, examples_common::spawn_editor),
        )
        .add_systems(PostStartup, setup_editor)
        .run();

    fn setup_editor(
        mut commands: Commands,
        editor_query: Query<Entity, With<CodeEditor>>,
        asset_server: Res<AssetServer>,
        mut input_focus: ResMut<bevy::input_focus::InputFocus>,
        mut edit_queues: Query<&mut CodeEditQueue>,
        mut lsp_requests: MessageWriter<LspRequest>,
    ) {
        let Ok(entity) = editor_query.single() else {
            return;
        };

        commands
            .entity(entity)
            .insert(examples_common::fira_mono(&asset_server, 14.0));
        input_focus.set(entity, bevy::input_focus::FocusCause::Navigated);

        let initial_text = include_str!("sample.rs").to_string();
        if let Ok(mut queue) = edit_queues.get_mut(entity) {
            queue.push(CodeEdit::SetText(initial_text.clone()));
        }

        commands.entity(entity).insert(TreeSitterGrammar::new(
            bevy_tree_sitter::grammars::rust::language().into(),
            bevy_tree_sitter::grammars::rust::HIGHLIGHTS_QUERY,
        ));

        // Trunk's `[ws_protocol]` proxy hands /lsp to the local bridge, so a
        // host-relative URL is enough — no hardcoded port.
        let ws_url = browser_ws_url("/lsp");
        bevy::log::info!("opening LSP WebSocket: {ws_url}");
        let mut lsp_client = LspClient::new();
        lsp_client.start_with(WebSocketTransport::new(ws_url));
        let service = commands.spawn(lsp_client).id();

        let doc_uri = lsp_types::Url::parse("file:///workspace/main.rs")
            .expect("Failed to parse workspace URI");
        let root_uri = lsp_types::Url::parse("file:///workspace/")
            .expect("Failed to parse workspace root URI");

        lsp_requests.write(LspRequest::direct(
            service,
            LspOutbound::Initialize {
                root_uri,
                capabilities: Box::new(bevy_code_editor_lsp::lsp_ui::client_capabilities()),
            },
        ));
        attach_lsp(
            &mut commands,
            &mut lsp_requests,
            entity,
            service,
            doc_uri,
            "rust",
            initial_text,
        );
    }

    fn browser_ws_url(path: &str) -> String {
        let window = web_sys::window().expect("no window in this context");
        let location = window.location();
        let proto = match location.protocol().as_deref() {
            Ok("https:") => "wss",
            _ => "ws",
        };
        let host = location.host().unwrap_or_else(|_| "localhost:8765".into());
        format!("{proto}://{host}{path}")
    }
}
