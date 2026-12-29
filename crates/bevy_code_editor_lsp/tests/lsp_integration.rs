//! Integration tests for the `bevy_lsp` → `bevy_code_editor` LSP pipeline.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimePlugin;
use bevy_lsp::messages::{LspOutbound, LspRequest};
use bevy_lsp::test_support::FakeLanguageServer;
use bevy_lsp::{LspClient, LspDocumentVersion, LspPlugin, LspRequestId};
use lsp_types::notification::Notification;
use lsp_types::{ClientCapabilities, ServerCapabilities, Url};

pub struct LspTestContext {
    pub app: App,
    pub editor: Entity,
    pub fake: FakeLanguageServer,
    pub uri: Url,
}

impl LspTestContext {
    pub fn new(capabilities: ServerCapabilities) -> Self {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
        app.add_plugins(TimePlugin);
        app.add_plugins(LspPlugin);

        let (transport, fake) = FakeLanguageServer::new(capabilities);

        let mut client = LspClient::new();
        client.start_with(transport);
        let editor = app.world_mut().spawn(client).id();

        let uri = Url::parse("file:///tmp/lsp_integration/main.rs").unwrap();
        Self {
            app,
            editor,
            fake,
            uri,
        }
    }

    pub fn initialize(&mut self) {
        self.app.world_mut().write_message(LspRequest::direct(
            self.editor,
            LspOutbound::Initialize {
                root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
                capabilities: Box::new(ClientCapabilities::default()),
            },
        ));
        let ready = self.run_until(Duration::from_secs(5), |app, editor| {
            app.world()
                .get::<LspClient>(editor)
                .map(|c| c.is_ready())
                .unwrap_or(false)
        });
        assert!(ready, "fake server never returned initialize");
    }

    pub fn run_until<F>(&mut self, timeout: Duration, mut predicate: F) -> bool
    where
        F: FnMut(&App, Entity) -> bool,
    {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            self.app.update();
            if predicate(&self.app, self.editor) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    pub fn run_until_parked(&mut self) {
        let mut quiet = 0;
        for _ in 0..100 {
            let before = self.fake.notifications_pending();
            self.app.update();
            std::thread::sleep(Duration::from_millis(5));
            let after = self.fake.notifications_pending();
            if before == after {
                quiet += 1;
            } else {
                quiet = 0;
            }
            if quiet >= 2 {
                return;
            }
        }
        panic!("run_until_parked exceeded 100 frames");
    }
}

#[test]
fn initialize_handshake_completes() {
    let caps = ServerCapabilities {
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        ..Default::default()
    };
    let mut ctx = LspTestContext::new(caps);
    ctx.initialize();

    let ready = ctx
        .app
        .world()
        .get::<LspClient>(ctx.editor)
        .map(|c| c.is_ready())
        .unwrap_or(false);
    assert!(ready, "client.is_ready() never flipped to true");
}

#[test]
fn client_didopen_reaches_server() {
    let mut ctx = LspTestContext::new(ServerCapabilities::default());
    ctx.initialize();

    let uri = ctx.uri.clone();
    ctx.app.world_mut().write_message(LspRequest::direct(
        ctx.editor,
        LspOutbound::DidOpen {
            uri: uri.clone(),
            language_id: "rust".into(),
            version: LspDocumentVersion::INITIAL,
            text: "fn main() {}".into(),
        },
    ));
    ctx.run_until_parked();

    let mut methods = Vec::new();
    while let Some(n) = ctx.fake.try_recv_notification() {
        methods.push(n.method);
    }
    assert!(
        methods
            .iter()
            .any(|m| m == lsp_types::notification::DidOpenTextDocument::METHOD),
        "didOpen never arrived; saw: {methods:?}",
    );
}

#[test]
fn server_publishdiagnostics_emits_message() {
    use bevy_lsp::messages::LspDiagnosticsUpdated;
    use lsp_types::notification::PublishDiagnostics;
    use lsp_types::PublishDiagnosticsParams;

    let mut ctx = LspTestContext::new(ServerCapabilities::default());
    ctx.initialize();

    let diag_uri = ctx.uri.clone();
    ctx.fake
        .notify::<PublishDiagnostics>(PublishDiagnosticsParams {
            uri: diag_uri.clone(),
            diagnostics: vec![],
            version: Some(7),
        });

    let saw_diag = ctx.run_until(Duration::from_secs(5), |app, _| {
        let messages = app
            .world()
            .resource::<bevy::ecs::message::Messages<LspDiagnosticsUpdated>>();
        let mut reader = messages.get_cursor();
        reader.read(messages).any(|m| m.uri == diag_uri)
    });
    assert!(
        saw_diag,
        "LspDiagnosticsUpdated for {diag_uri} never emitted"
    );
}

#[test]
fn pre_init_didopen_drains_after_initialize() {
    let mut ctx = LspTestContext::new(ServerCapabilities::default());

    ctx.app.world_mut().write_message(LspRequest::direct(
        ctx.editor,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
    let uri = ctx.uri.clone();
    ctx.app.world_mut().write_message(LspRequest::direct(
        ctx.editor,
        LspOutbound::DidOpen {
            uri: uri.clone(),
            language_id: "rust".into(),
            version: LspDocumentVersion::INITIAL,
            text: "fn main() {}".into(),
        },
    ));

    // Wait for the notification itself: under load the transport can be
    // quiet for longer than `run_until_parked`'s two frames.
    let opened = |methods: &[String]| {
        methods
            .iter()
            .any(|m| m == lsp_types::notification::DidOpenTextDocument::METHOD)
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut methods = Vec::new();
    while !opened(&methods) && Instant::now() < deadline {
        ctx.app.update();
        std::thread::sleep(Duration::from_millis(5));
        while let Some(n) = ctx.fake.try_recv_notification() {
            methods.push(n.method);
        }
    }
    assert!(
        opened(&methods),
        "pre-init didOpen never drained; saw: {methods:?}",
    );
}

#[test]
fn completion_roundtrip_emits_response() {
    use bevy_lsp::messages::LspCompletionResponse;
    use lsp_types::request::Completion;
    use lsp_types::{CompletionItem, CompletionResponse, Position};

    #[derive(Resource, Default)]
    struct SeenCompletion(Vec<Entity>);

    let caps = ServerCapabilities {
        completion_provider: Some(lsp_types::CompletionOptions::default()),
        ..Default::default()
    };
    let mut ctx = LspTestContext::new(caps);
    ctx.app.init_resource::<SeenCompletion>();
    ctx.app.add_observer(
        |trigger: On<LspCompletionResponse>, mut seen: ResMut<SeenCompletion>| {
            seen.0.push(trigger.event().entity);
        },
    );
    ctx.initialize();

    ctx.fake
        .set_request_handler::<Completion, _, _>(|_params| async move {
            Ok(Some(CompletionResponse::Array(vec![CompletionItem {
                label: "println!".into(),
                ..Default::default()
            }])))
        });

    let uri = ctx.uri.clone();
    ctx.app.world_mut().write_message(LspRequest::direct(
        ctx.editor,
        LspOutbound::Completion {
            uri: uri.clone(),
            position: Position {
                line: 0,
                character: 0,
            },
            id: LspRequestId::next(),
        },
    ));

    let saw_completion = ctx.run_until(Duration::from_secs(5), |app, editor| {
        app.world().resource::<SeenCompletion>().0.contains(&editor)
    });
    assert!(saw_completion, "LspCompletionResponse never emitted");
}

#[test]
fn server_crash_emits_message() {
    use bevy_lsp::messages::LspServerCrashed;

    #[derive(Resource, Default)]
    struct SeenCrash(Vec<Entity>);

    let mut ctx = LspTestContext::new(ServerCapabilities::default());
    ctx.app.init_resource::<SeenCrash>();
    ctx.app.add_observer(
        |trigger: On<LspServerCrashed>, mut seen: ResMut<SeenCrash>| {
            seen.0.push(trigger.event().entity);
        },
    );
    ctx.initialize();

    ctx.fake.simulate_exit();

    let saw_crash = ctx.run_until(Duration::from_secs(5), |app, editor| {
        app.world().resource::<SeenCrash>().0.contains(&editor)
    });
    assert!(saw_crash, "LspServerCrashed never emitted");
    let mut clients = ctx
        .app
        .world_mut()
        .query_filtered::<&bevy_lsp::LspServerCapabilities, With<LspClient>>();
    let clients: Vec<_> = clients.iter(ctx.app.world()).collect();
    assert_eq!(clients.len(), 1);
    assert!(
        clients[0].get().is_none(),
        "a crashed server can do nothing"
    );
}

// ─── Full EditorLspPlugin + CodeEditor Pipeline Tests ───────────────────────

fn make_editor_lsp_app() -> App {
    make_editor_lsp_app_with(|_| {})
}

/// [`make_editor_lsp_app`], with `more` added before the plugins finish.
fn make_editor_lsp_app_with(more: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
    app.add_plugins(TimePlugin);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::input_focus::InputFocusPlugin);
    app.add_message::<bevy::window::WindowEvent>();
    // The text stack the engine's layout needs.
    app.add_plugins((
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
    ));
    app.add_plugins((
        bevy_code_editor::plugin::CodeEditorPlugin,
        bevy_code_editor::completion::CompletionPlugin,
    ));
    app.add_plugins(bevy_code_editor_lsp::EditorLspPlugin);
    // What bevy_code_editor needs and leaves to the app, added after its plugins.
    app.add_plugins((
        bevy::input_focus::InputDispatchPlugin,
        bevy_instanced_text::InstancedTextPlugin,
        bevy_instanced_text_editor::InstancedTextEditPlugin,
        LspPlugin,
    ));
    // These tests stand in for a host that draws the popups.
    app.init_resource::<bevy_code_editor_lsp::lsp_ui::LspPopupsPresented>();
    more(&mut app);
    app.finish();
    app.cleanup();
    app.world_mut()
        .spawn((bevy::window::Window::default(), bevy::window::PrimaryWindow));
    app
}

fn spawn_focused_code_editor(app: &mut App, text: &str) -> Entity {
    let editor =
        app.world_mut()
            .spawn(
                (
                    bevy_code_editor::prelude::CodeEditor,
                    bevy_code_editor::types::CursorState::default(),
                    bevy_code_editor::types::SelectionState::default(),
                    bevy_code_editor::types::GotoLineState::default(),
                    bevy_code_editor::settings::Misc::default(),
                    bevy_code_editor::settings::AutoEdit::default(),
                    bevy_code_editor::settings::Indentation::default(),
                    bevy_code_editor::text_view::InstancedText::<
                        bevy_instanced_text_editor::RopeBuffer,
                    >::new(bevy_instanced_text_editor::RopeBuffer::new(text)),
                ),
            )
            .id();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(editor, bevy::input_focus::FocusCause::Navigated);
    editor
}

fn send_key(
    app: &mut App,
    _editor: Entity,
    key_code: KeyCode,
    logical_key: bevy::input::keyboard::Key,
) {
    use bevy::input::keyboard::KeyboardInput;
    use bevy::input::ButtonState;

    // As winit does: printable keys carry their text.
    let text = match &logical_key {
        bevy::input::keyboard::Key::Character(c) => Some(c.clone()),
        _ => None,
    };
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key,
        state: ButtonState::Pressed,
        text,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

#[test]
fn non_lsp_editor_accepts_keyboard_input_with_lsp_plugin_loaded() {
    use bevy::input::keyboard::Key;

    let mut app = make_editor_lsp_app();
    let editor = spawn_focused_code_editor(&mut app, "");
    app.update();

    send_key(&mut app, editor, KeyCode::KeyA, Key::Character("a".into()));
    app.update();

    let text = app
        .world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap()
        .rope()
        .to_string();
    assert_eq!(text, "a");
}

#[test]
fn attach_lsp_wires_service_routing_and_completion_and_rename_round_trips() {
    use bevy_code_editor::completion::CompletionMenu;
    use bevy_code_editor_lsp::lsp_ui::{attach_lsp, LspRenamePopup};
    use bevy_lsp::LspServerCapabilities as BevyLspCaps;
    use lsp_types::request::{Completion, PrepareRenameRequest, Rename};
    use lsp_types::{
        CompletionItem, CompletionOptions, CompletionResponse, PrepareRenameResponse, Range,
    };
    use std::sync::{Arc, Mutex};

    let mut app = make_editor_lsp_app_with(|app| {
        app.add_observer(text_input_lets_keys_bubble);
    });
    let caps = ServerCapabilities {
        completion_provider: Some(CompletionOptions::default()),
        rename_provider: Some(lsp_types::OneOf::Right(lsp_types::RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        ..Default::default()
    };
    let (transport, fake) = FakeLanguageServer::new(caps);
    fake.set_request_handler::<Completion, _, _>(|_| async move {
        Ok(Some(CompletionResponse::Array(vec![CompletionItem {
            label: "demo_fn".into(),
            ..Default::default()
        }])))
    });
    let seen_prepare = Arc::new(Mutex::new(0usize));
    let seen_prepare_clone = seen_prepare.clone();
    fake.set_request_handler::<PrepareRenameRequest, _, _>(move |_| {
        *seen_prepare_clone.lock().unwrap() += 1;
        async move {
            Ok(Some(PrepareRenameResponse::Range(Range::new(
                lsp_types::Position::new(0, 3),
                lsp_types::Position::new(0, 7),
            ))))
        }
    });

    let renamed_to = Arc::new(Mutex::new(None::<String>));
    let renamed_to_clone = renamed_to.clone();
    fake.set_request_handler::<Rename, _, _>(move |params| {
        *renamed_to_clone.lock().unwrap() = Some(params.new_name);
        async move { Ok(None) }
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    let editor = spawn_focused_code_editor(&mut app, "fn main() {}");
    let uri = Url::parse("file:///tmp/lsp_integration/attached.rs").unwrap();

    app.world_mut().commands().queue(move |world: &mut World| {
        world.write_message(LspRequest::direct(
            service,
            LspOutbound::Initialize {
                root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
                capabilities: Box::new(ClientCapabilities::default()),
            },
        ));
    });
    {
        let mut system_state = bevy::ecs::system::SystemState::<(
            Commands,
            MessageWriter<LspRequest>,
        )>::new(app.world_mut());
        let (mut commands, mut lsp_w) = system_state.get_mut(app.world_mut()).unwrap();
        attach_lsp(
            &mut commands,
            &mut lsp_w,
            editor,
            service,
            uri.clone(),
            "rust",
            "fn main() {}".into(),
        );
        system_state.apply(app.world_mut());
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .get::<BevyLspCaps>(editor)
            .is_some_and(|c| c.supports_completion())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.world().get::<CompletionMenu>(editor).is_some(),
        "On<Add<LspDocumentOf>> observer must insert LSP UI state components"
    );
    assert!(
        app.world()
            .get::<BevyLspCaps>(editor)
            .is_some_and(|c| c.supports_prepare_rename()),
        "sync_capabilities_from_service must copy capabilities onto editor"
    );

    app.world_mut()
        .trigger(bevy_code_editor::input::commands::RequestCompletion { entity: editor });
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .get::<CompletionMenu>(editor)
            .is_some_and(|p| p.entries().iter().any(|i| i.label == "demo_fn"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.world()
            .get::<CompletionMenu>(editor)
            .is_some_and(|p| p.entries().iter().any(|i| i.label == "demo_fn")),
        "Completion response should route back to the editor popup"
    );

    app.world_mut()
        .trigger(bevy_code_editor_lsp::commands::RenameSymbol { entity: editor });
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .get::<LspRenamePopup>(editor)
            .is_some_and(|r| r.is_visible())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(*seen_prepare.lock().unwrap() >= 1);
    assert!(app
        .world()
        .get::<LspRenamePopup>(editor)
        .unwrap()
        .is_visible());

    // 32d: the app's field, with a new name typed into it; Enter renames
    // to it and types nothing into the editor.
    let frame = app.world_mut().spawn(ChildOf(editor)).id();
    let field = app
        .world_mut()
        .spawn((
            bevy::text::EditableText::new("start"),
            bevy_code_editor_lsp::lsp_ui::RenameField { editor },
            ChildOf(frame),
        ))
        .id();
    app.update();
    assert_eq!(focused(&app), Some(field), "the field takes focus");
    send_key(
        &mut app,
        editor,
        KeyCode::Enter,
        bevy::input::keyboard::Key::Enter,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && renamed_to.lock().unwrap().is_none() {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(renamed_to.lock().unwrap().as_deref(), Some("start"));
    assert!(!app
        .world()
        .get::<LspRenamePopup>(editor)
        .unwrap()
        .is_visible());
    assert_eq!(focused(&app), Some(editor));
    assert_eq!(editor_text(&app, editor), "fn main() {}");
}

/// `on_lsp_request_failed` must hide visible popups, clear in-flight highlights/inlays,
/// and fail active popup lifecycles for the matching request id.
#[test]
fn lsp_request_failed_clears_inflight_popup_and_highlight_state() {
    use bevy_code_editor_lsp::lsp_ui::state::InlayHintsCache;
    use bevy_code_editor_lsp::lsp_ui::{
        HoverLifecycle, LspDocumentHighlights, LspHoverPopup, LspInlayHints,
    };
    use bevy_lsp::{
        CharOffset, HoverContent, JsonRpcErrorCode, LspDocumentOf, LspMethod, LspProtocolError,
        LspRequestFailed,
    };

    let mut app = make_editor_lsp_app();
    let service = app.world_mut().spawn(LspClient::new()).id();
    let editor = spawn_focused_code_editor(&mut app, "fn main() {}");
    app.world_mut()
        .entity_mut(editor)
        .insert(LspDocumentOf(service));
    app.update();

    let highlight_id = LspRequestId::next();
    let inlay_id = LspRequestId::next();
    let hover_id = {
        let mut entity = app.world_mut().entity_mut(editor);
        entity.get_mut::<LspHoverPopup>().unwrap().show(
            HoverContent {
                content: "stale hover".into(),
                kind: lsp_types::MarkupKind::PlainText,
                range: None,
            }
            .into(),
        );
        *entity.get_mut::<LspDocumentHighlights>().unwrap() = LspDocumentHighlights::InFlight {
            cursor_pos: CharOffset(3),
            request_id: highlight_id,
        };
        entity
            .get_mut::<LspInlayHints>()
            .unwrap()
            .mark_in_flight(lsp_types::Range::default(), inlay_id);
        entity.get_mut::<HoverLifecycle>().unwrap().new_request()
    };

    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: hover_id,
        method: LspMethod::Hover,
        error: LspProtocolError::Rpc {
            code: JsonRpcErrorCode::new(-32603),
            message: "hover failed".into(),
            data: None,
        },
    });
    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: highlight_id,
        method: LspMethod::DocumentHighlight,
        error: LspProtocolError::Rpc {
            code: JsonRpcErrorCode::new(-32603),
            message: "highlight failed".into(),
            data: None,
        },
    });
    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: inlay_id,
        method: LspMethod::InlayHint,
        error: LspProtocolError::Rpc {
            code: JsonRpcErrorCode::new(-32603),
            message: "inlay failed".into(),
            data: None,
        },
    });

    let entity = app.world().entity(editor);
    let hover_lc = entity.get::<HoverLifecycle>().unwrap();
    assert!(hover_lc.latest_request.is_none());
    assert_eq!(hover_lc.last_accepted, Some(hover_id));
    assert!(!entity.get::<LspHoverPopup>().unwrap().is_visible());
    assert!(matches!(
        entity.get::<LspDocumentHighlights>().unwrap(),
        LspDocumentHighlights::Idle
    ));
    let hints = entity.get::<LspInlayHints>().unwrap();
    assert!(matches!(hints.state, InlayHintsCache::Empty));
    // Asked again on the next change, not every frame.
    assert!(!hints.needs_refresh);
}

#[test]
fn utf16_emoji_edit_and_goto_definition_land_at_exact_rope_char() {
    use bevy_lsp::{LspDefinitionResponse, LspDocument, LspDocumentOf, LspFormattingResponse};
    use lsp_types::{Location, Position, Range, TextEdit};

    let mut app = make_editor_lsp_app();
    let initial = "let 😀 = 1;\nfoo();";
    let service = app.world_mut().spawn(LspClient::new()).id();
    let editor = spawn_focused_code_editor(&mut app, initial);
    let uri = Url::parse("file:///tmp/lsp_integration/emoji.rs").unwrap();
    app.world_mut().entity_mut(editor).insert((
        LspDocument::new(uri.clone(), "rust"),
        LspDocumentOf(service),
    ));
    app.update();

    app.world_mut().trigger(LspDefinitionResponse {
        entity: editor,
        id: LspRequestId::next(),
        locations: vec![Location {
            uri: uri.clone(),
            range: Range::new(Position::new(0, 6), Position::new(0, 6)),
        }],
    });
    assert_eq!(
        app.world()
            .get::<bevy_code_editor::types::CursorState>(editor)
            .unwrap()
            .position
            .0,
        5
    );

    app.world_mut().trigger(LspFormattingResponse {
        entity: editor,
        id: LspRequestId::next(),
        edits: vec![TextEdit {
            range: Range::new(Position::new(0, 9), Position::new(0, 10)),
            new_text: "42".into(),
        }],
    });
    app.update();

    let updated = app
        .world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap()
        .rope()
        .to_string();
    assert_eq!(updated, "let 😀 = 42;\nfoo();");
}

#[test]
fn diagnostics_are_scoped_per_editor_with_same_uri() {
    use bevy_code_editor::diagnostics::Diagnostics;
    use bevy_lsp::{LspDiagnosticsUpdated, LspDocument, LspDocumentOf};
    use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

    let mut app = make_editor_lsp_app();
    let client_a = app.world_mut().spawn(LspClient::new()).id();
    let client_b = app.world_mut().spawn(LspClient::new()).id();
    let editor_a = spawn_focused_code_editor(&mut app, "fn a() {}");
    let editor_b = spawn_focused_code_editor(&mut app, "fn b() {}");
    let shared_uri = Url::parse("file:///tmp/lsp_integration/shared.rs").unwrap();

    app.world_mut().entity_mut(editor_a).insert((
        LspDocument::new(shared_uri.clone(), "rust"),
        LspDocumentOf(client_a),
    ));
    app.world_mut().entity_mut(editor_b).insert((
        LspDocument::new(shared_uri.clone(), "rust"),
        LspDocumentOf(client_b),
    ));
    app.update();

    app.world_mut().write_message(LspDiagnosticsUpdated {
        entity: editor_a,
        uri: shared_uri.clone(),
        version: None,
        diagnostics: vec![Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 2)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "diag for a".into(),
            ..Default::default()
        }],
    });
    app.world_mut().write_message(LspDiagnosticsUpdated {
        entity: editor_b,
        uri: shared_uri,
        version: None,
        diagnostics: vec![Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 2)),
            severity: Some(DiagnosticSeverity::WARNING),
            message: "diag for b".into(),
            ..Default::default()
        }],
    });
    app.update();

    let messages = |editor| -> Vec<String> {
        let diagnostics = app.world().get::<Diagnostics>(editor).unwrap();
        diagnostics.iter().map(|d| d.message.clone()).collect()
    };
    assert_eq!(messages(editor_a), ["diag for a"]);
    assert_eq!(messages(editor_b), ["diag for b"]);
}

fn rpc_error(message: &str) -> bevy_lsp::LspProtocolError {
    bevy_lsp::LspProtocolError::Rpc {
        code: bevy_lsp::JsonRpcErrorCode::new(-32603),
        message: message.into(),
        data: None,
    }
}

fn editor_text(app: &App, editor: Entity) -> String {
    app.world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap()
        .rope()
        .to_string()
}

/// Spawns a service plus an attached editor holding `text`, with the server's negotiated
/// position encoding set to `encoding` (or the UTF-16 default when `None`).
fn attach_editor_with_encoding(
    app: &mut App,
    text: &str,
    encoding: Option<lsp_types::PositionEncodingKind>,
) -> (Entity, Entity, Url) {
    use bevy_lsp::{LspDocument, LspDocumentOf, LspServerCapabilities as Caps};

    let service = app.world_mut().spawn(LspClient::new()).id();
    if let Some(kind) = encoding {
        app.world_mut()
            .get_mut::<Caps>(service)
            .unwrap()
            .set(ServerCapabilities {
                position_encoding: Some(kind),
                ..Default::default()
            });
    }
    let editor = spawn_focused_code_editor(app, text);
    let uri = Url::parse("file:///tmp/lsp_integration/doc.rs").unwrap();
    app.world_mut().entity_mut(editor).insert((
        LspDocument::new(uri.clone(), "rust"),
        LspDocumentOf(service),
    ));
    app.update();
    (service, editor, uri)
}

#[test]
fn goto_definition_and_edits_respect_negotiated_position_encoding() {
    use bevy_lsp::{LspDefinitionResponse, LspFormattingResponse, PositionEncoding};
    use lsp_types::{Location, Position, PositionEncodingKind, Range, TextEdit};

    // In "let 😀 = 1;" the emoji is 4 UTF-8 bytes, 2 UTF-16 units and 1 UTF-32 unit.
    // Columns: (goto target = the space after the emoji, start/end of the `1`).
    let cases = [
        (
            PositionEncodingKind::UTF8,
            PositionEncoding::Utf8,
            8,
            11,
            12,
        ),
        (
            PositionEncodingKind::UTF16,
            PositionEncoding::Utf16,
            6,
            9,
            10,
        ),
        (
            PositionEncodingKind::UTF32,
            PositionEncoding::Utf32,
            5,
            8,
            9,
        ),
    ];
    for (kind, expected, goto_col, start, end) in cases {
        let mut app = make_editor_lsp_app();
        let (_, editor, uri) =
            attach_editor_with_encoding(&mut app, "let 😀 = 1;\nfoo();", Some(kind));
        assert_eq!(
            app.world()
                .get::<bevy_lsp::LspServerCapabilities>(editor)
                .unwrap()
                .position_encoding(),
            expected,
            "editor must see the negotiated encoding"
        );

        app.world_mut().trigger(LspDefinitionResponse {
            entity: editor,
            id: LspRequestId::next(),
            locations: vec![Location {
                uri: uri.clone(),
                range: Range::new(Position::new(0, goto_col), Position::new(0, goto_col)),
            }],
        });
        assert_eq!(
            app.world()
                .get::<bevy_code_editor::types::CursorState>(editor)
                .unwrap()
                .position
                .0,
            5,
            "goto-definition column under {expected:?}"
        );

        app.world_mut().trigger(LspFormattingResponse {
            entity: editor,
            id: LspRequestId::next(),
            edits: vec![TextEdit {
                range: Range::new(Position::new(0, start), Position::new(0, end)),
                new_text: "42".into(),
            }],
        });
        app.update();
        assert_eq!(
            editor_text(&app, editor),
            "let 😀 = 42;\nfoo();",
            "edit range under {expected:?}"
        );
    }
}

#[test]
fn out_of_range_edit_is_skipped_and_past_eol_column_clamps_before_newline() {
    use bevy_lsp::LspFormattingResponse;
    use lsp_types::{Position, Range, TextEdit};

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "ab\ncd", None);

    // Starts past the last line: must be ignored, not clamped onto the last line.
    app.world_mut().trigger(LspFormattingResponse {
        entity: editor,
        id: LspRequestId::next(),
        edits: vec![TextEdit {
            range: Range::new(Position::new(99, 0), Position::new(99, 5)),
            new_text: "X".into(),
        }],
    });
    app.update();
    assert_eq!(editor_text(&app, editor), "ab\ncd");

    // Column past the end of line 0 means "end of line", i.e. before the newline.
    app.world_mut().trigger(LspFormattingResponse {
        entity: editor,
        id: LspRequestId::next(),
        edits: vec![TextEdit {
            range: Range::new(Position::new(0, 99), Position::new(0, 99)),
            new_text: "!".into(),
        }],
    });
    app.update();
    assert_eq!(editor_text(&app, editor), "ab!\ncd");
}

#[test]
fn stale_hover_failure_does_not_dismiss_newer_request() {
    use bevy_code_editor_lsp::lsp_ui::{HoverLifecycle, LspHoverPopup};
    use bevy_lsp::{HoverContent, LspMethod, LspRequestFailed};

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "fn main() {}", None);
    let (stale, latest) = {
        let mut entity = app.world_mut().entity_mut(editor);
        let mut lifecycle = entity.get_mut::<HoverLifecycle>().unwrap();
        (lifecycle.new_request(), lifecycle.new_request())
    };
    app.world_mut()
        .entity_mut(editor)
        .get_mut::<LspHoverPopup>()
        .unwrap()
        .show(
            HoverContent {
                content: "newer hover".into(),
                kind: lsp_types::MarkupKind::PlainText,
                range: None,
            }
            .into(),
        );

    let fail = |app: &mut App, id| {
        app.world_mut().trigger(LspRequestFailed {
            entity: editor,
            id,
            method: LspMethod::Hover,
            error: rpc_error("hover failed"),
        });
    };
    fail(&mut app, stale);
    assert!(
        app.world()
            .get::<LspHoverPopup>(editor)
            .unwrap()
            .is_visible(),
        "a failure for an older request must not hide the newer one"
    );
    fail(&mut app, latest);
    assert!(!app
        .world()
        .get::<LspHoverPopup>(editor)
        .unwrap()
        .is_visible());
}

#[test]
fn rename_failure_surfaces_even_with_unrelated_request_id() {
    use bevy_code_editor_lsp::lsp_ui::LspRenamePopup;
    use bevy_lsp::{LspMethod, LspRequestFailed};
    use lsp_types::Position;

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "fn main() {}", None);
    app.world_mut()
        .get_mut::<LspRenamePopup>(editor)
        .unwrap()
        .start_prepare(Position::new(0, 3));

    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: LspRequestId::next(),
        method: LspMethod::Rename,
        error: rpc_error("invalid identifier"),
    });
    assert!(matches!(
        app.world().get::<LspRenamePopup>(editor).unwrap(),
        LspRenamePopup::Failed { .. }
    ));
}

#[test]
fn rename_applies_current_document_locally_and_forwards_only_other_files() {
    use bevy_code_editor_lsp::lsp_ui::WorkspaceEditRequested;
    use bevy_lsp::LspRenameResponse;
    use lsp_types::{Position, Range, TextEdit, WorkspaceEdit};
    use std::collections::HashMap;

    #[derive(Resource, Default)]
    struct Forwarded(Vec<WorkspaceEditRequested>);

    let mut app = make_editor_lsp_app();
    app.init_resource::<Forwarded>().add_observer(
        |ev: On<WorkspaceEditRequested>, mut seen: ResMut<Forwarded>| {
            seen.0.push(ev.event().clone());
        },
    );
    let (_, editor, uri) = attach_editor_with_encoding(&mut app, "let x = 1;", None);
    let other = Url::parse("file:///tmp/lsp_integration/other.rs").unwrap();
    let edit_at = |new_text: &str| TextEdit {
        range: Range::new(Position::new(0, 4), Position::new(0, 5)),
        new_text: new_text.into(),
    };
    let mut changes = HashMap::new();
    changes.insert(uri.clone(), vec![edit_at("renamed")]);
    changes.insert(other.clone(), vec![edit_at("renamed")]);

    app.world_mut().trigger(LspRenameResponse {
        entity: editor,
        id: LspRequestId::next(),
        edit: Some(Box::new(WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        })),
    });
    app.update();

    assert_eq!(editor_text(&app, editor), "let renamed = 1;");
    let forwarded = &app.world().resource::<Forwarded>().0;
    assert_eq!(forwarded.len(), 1);
    assert_eq!(forwarded[0].entity, editor, "triggered on the editor");
    let changes = forwarded[0].edit.changes.as_ref().unwrap();
    assert!(
        !changes.contains_key(&uri),
        "current doc was already applied locally"
    );
    assert!(changes.contains_key(&other));
}

/// The completion commands act on the editor they name.
#[test]
fn dismiss_completion_targets_the_named_editor() {
    use bevy_code_editor::completion::CompletionMenu;
    use bevy_code_editor::input::commands::{DismissCompletion, RequestCompletion};

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "let x = 1;", None);
    app.world_mut()
        .trigger(RequestCompletion { entity: editor });
    assert!(app.world().get::<CompletionMenu>(editor).unwrap().is_open());
    app.world_mut()
        .trigger(DismissCompletion { entity: editor });
    assert!(
        !app.world().get::<CompletionMenu>(editor).unwrap().is_open(),
        "the named editor's menu closes"
    );
}

/// The requests written since the last frame.
fn sent(app: &App) -> Vec<bevy_lsp::LspOutbound> {
    app.world()
        .resource::<bevy::ecs::message::Messages<LspRequest>>()
        .iter_current_update_messages()
        .map(|r| r.payload.clone())
        .collect()
}

fn attach_to(app: &mut App, service: Entity, text: &str, name: &str) -> (Entity, Url) {
    let editor = spawn_focused_code_editor(app, text);
    let uri = Url::parse(&format!("file:///tmp/lsp_integration/{name}")).unwrap();
    app.world_mut().entity_mut(editor).insert((
        bevy_lsp::LspDocument::new(uri.clone(), "rust"),
        bevy_lsp::LspDocumentOf(service),
    ));
    app.update();
    (editor, uri)
}

fn edit(range: (u32, u32), text: &str) -> lsp_types::TextEdit {
    use lsp_types::{Position, Range};
    lsp_types::TextEdit {
        range: Range::new(Position::new(0, range.0), Position::new(0, range.1)),
        new_text: text.into(),
    }
}

/// L1: a rename reaches every open editor holding an edited file, as one
/// undo step each, and only the files no editor holds go to the app.
#[test]
fn rename_edits_every_open_editor_and_forwards_only_closed_files() {
    use bevy_code_editor_lsp::lsp_ui::WorkspaceEditRequested;
    use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};
    use bevy_lsp::LspRenameResponse;
    use std::collections::HashMap;

    #[derive(Resource, Default)]
    struct Forwarded(Vec<WorkspaceEditRequested>);

    let mut app = make_editor_lsp_app();
    app.init_resource::<Forwarded>().add_observer(
        |ev: On<WorkspaceEditRequested>, mut seen: ResMut<Forwarded>| {
            seen.0.push(ev.event().clone());
        },
    );
    let (service, a, a_uri) = attach_editor_with_encoding(&mut app, "x + x", None);
    let (b, b_uri) = attach_to(&mut app, service, "use x;", "b.rs");
    let closed = Url::parse("file:///tmp/lsp_integration/closed.rs").unwrap();

    app.world_mut().trigger(LspRenameResponse {
        entity: a,
        id: LspRequestId::next(),
        edit: Some(Box::new(lsp_types::WorkspaceEdit {
            changes: Some(HashMap::from([
                (a_uri, vec![edit((0, 1), "y"), edit((4, 5), "y")]),
                (b_uri, vec![edit((4, 5), "y")]),
                (closed.clone(), vec![edit((0, 1), "y")]),
            ])),
            ..Default::default()
        })),
    });
    app.update();

    assert_eq!(editor_text(&app, a), "y + y");
    assert_eq!(
        editor_text(&app, b),
        "use y;",
        "the other open editor changes too"
    );
    let forwarded = &app.world().resource::<Forwarded>().0;
    assert_eq!(forwarded.len(), 1);
    let rest = forwarded[0].edit.changes.as_ref().unwrap();
    assert_eq!(rest.keys().collect::<Vec<_>>(), vec![&closed]);

    app.world_mut()
        .get_mut::<CodeEditQueue>(a)
        .unwrap()
        .push(CodeEdit::Undo);
    app.update();
    assert_eq!(editor_text(&app, a), "x + x", "one undo reverts the rename");
}

/// L1: the server's `workspace/applyEdit` lands in the open editor and is
/// answered; a stale version is refused and nothing changes.
#[test]
fn server_apply_edit_is_applied_and_answered() {
    use bevy_lsp::{LspApplyEditRequested, LspInboundRequestId, LspOutbound};
    use lsp_types::{
        DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, TextDocumentEdit,
    };
    use std::num::NonZeroU64;

    let mut app = make_editor_lsp_app();
    let (service, editor, uri) = attach_editor_with_encoding(&mut app, "let x;", None);
    let at_version = |version| lsp_types::WorkspaceEdit {
        document_changes: Some(DocumentChanges::Edits(vec![TextDocumentEdit {
            text_document: OptionalVersionedTextDocumentIdentifier {
                uri: uri.clone(),
                version,
            },
            edits: vec![OneOf::Left(edit((4, 5), "y"))],
        }])),
        ..Default::default()
    };
    let replies = |app: &App| -> Vec<bool> {
        sent(app)
            .into_iter()
            .filter_map(|p| match p {
                LspOutbound::RespondApplyEdit { response, .. } => Some(response.applied),
                _ => None,
            })
            .collect()
    };

    app.world_mut().trigger(LspApplyEditRequested {
        entity: service,
        request_id: LspInboundRequestId(NonZeroU64::new(7).unwrap()),
        label: None,
        edit: Box::new(at_version(Some(99))),
    });
    assert_eq!(replies(&app), vec![false], "a stale version is refused");
    app.update();
    assert_eq!(editor_text(&app, editor), "let x;");

    app.world_mut().trigger(LspApplyEditRequested {
        entity: service,
        request_id: LspInboundRequestId(NonZeroU64::new(8).unwrap()),
        label: None,
        edit: Box::new(at_version(None)),
    });
    assert_eq!(replies(&app), vec![true]);
    app.update();
    assert_eq!(editor_text(&app, editor), "let y;");
}

/// L1: despawning an editor closes its document on the server, and
/// `DocumentSaved` sends `didSave`.
#[test]
fn document_lifecycle_sends_did_save_and_did_close() {
    use bevy_code_editor_lsp::lsp_ui::DocumentSaved;
    use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};
    use bevy_lsp::LspOutbound;

    #[derive(Resource, Default)]
    struct Dispatched(Vec<LspOutbound>);

    let mut app = make_editor_lsp_app();
    app.init_resource::<Dispatched>().add_systems(
        Update,
        (|requests: Res<bevy::ecs::message::Messages<LspRequest>>,
          mut seen: ResMut<Dispatched>| {
            seen.0.extend(
                requests
                    .iter_current_update_messages()
                    .map(|r| r.payload.clone()),
            );
        })
        .after(bevy_code_editor_lsp::lsp_ui::session::send_pending_did_save)
        .before(bevy_lsp::LspSystems::DispatchRequests),
    );
    let (service, editor, uri) = attach_editor_with_encoding(&mut app, "fn main() {}", None);
    let (twin, _) = attach_to(&mut app, service, "fn main() {}", "doc.rs");

    // An edit still waiting in the debounce goes out before the save.
    let at = app
        .world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap()
        .revision();
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::ReplaceMany {
            at,
            edits: vec![(0..0, "x".into())],
        });
    app.update();
    app.world_mut().resource_mut::<Dispatched>().0.clear();
    app.world_mut().trigger(DocumentSaved { entity: editor });
    app.update();
    let seen = std::mem::take(&mut app.world_mut().resource_mut::<Dispatched>().0);
    let change = seen
        .iter()
        .position(|p| matches!(p, LspOutbound::DidChange { .. }));
    let save = seen
        .iter()
        .position(|p| matches!(p, LspOutbound::DidSave { uri: u, text: None } if *u == uri));
    assert!(change.is_some() && save.is_some(), "both sent: {seen:?}");
    assert!(change < save, "didChange first: {seen:?}");

    // The document stays open while another editor holds it.
    app.world_mut().despawn(editor);
    assert!(!sent(&app)
        .iter()
        .any(|p| matches!(p, LspOutbound::DidClose { .. })));
    app.world_mut().despawn(twin);
    assert!(sent(&app).iter().any(|p| matches!(
        p,
        LspOutbound::DidClose { uri: u } if *u == uri
    )));
}

/// L1: `workspace/configuration` is answered from `LspWorkspaceSettings`.
#[test]
fn configuration_is_answered_from_workspace_settings() {
    use bevy_code_editor_lsp::lsp_ui::LspWorkspaceSettings;
    use bevy_lsp::{LspConfigurationRequested, LspInboundRequestId, LspOutbound};
    use std::num::NonZeroU64;

    let mut app = make_editor_lsp_app();
    let (service, ..) = attach_editor_with_encoding(&mut app, "", None);
    app.world_mut()
        .entity_mut(service)
        .insert(LspWorkspaceSettings(serde_json::json!({
            "rust-analyzer": { "cargo": { "features": "all" } }
        })));
    let item = |section: &str| lsp_types::ConfigurationItem {
        scope_uri: None,
        section: Some(section.into()),
    };
    app.world_mut().trigger(LspConfigurationRequested {
        entity: service,
        request_id: LspInboundRequestId(NonZeroU64::new(1).unwrap()),
        items: vec![item("rust-analyzer.cargo"), item("missing")],
    });
    let items = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::RespondConfiguration { items, .. } => Some(items),
            _ => None,
        })
        .expect("answered");
    assert_eq!(
        items,
        vec![
            serde_json::json!({ "features": "all" }),
            serde_json::Value::Null
        ]
    );
}

// --- L2: completion end to end -------------------------------------------

/// Requests that reached dispatch, recorded just before it.
#[derive(Resource, Default)]
struct Requested(Vec<bevy_lsp::LspOutbound>);

fn record_requests(app: &mut App) {
    use bevy_code_editor_lsp::lsp_ui::completion::{
        resolve_selected_completion, send_completion_requests,
    };
    app.init_resource::<Requested>().add_systems(
        Update,
        (|requests: Res<bevy::ecs::message::Messages<LspRequest>>, mut seen: ResMut<Requested>| {
            seen.0.extend(
                requests
                    .iter_current_update_messages()
                    .map(|r| r.payload.clone()),
            );
        })
        .after(send_completion_requests)
        .after(resolve_selected_completion)
        .before(bevy_lsp::LspSystems::DispatchRequests),
    );
}

/// An editor on a server that completes and resolves, caret at the end.
fn completion_editor(app: &mut App, text: &str) -> Entity {
    use bevy_lsp::LspServerCapabilities as Caps;
    record_requests(app);
    let service = app.world_mut().spawn(LspClient::new()).id();
    app.world_mut()
        .get_mut::<Caps>(service)
        .unwrap()
        .set(ServerCapabilities {
            completion_provider: Some(lsp_types::CompletionOptions {
                resolve_provider: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
    let (editor, _) = attach_to(app, service, text, "complete.rs");
    let end = text.chars().count();
    app.world_mut()
        .get_mut::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap()
        .selections = bevy_code_editor::types::SelectionCollection::with_cursor(end);
    app.world_mut()
        .get_mut::<bevy_code_editor::types::CursorState>(editor)
        .unwrap()
        .position
        .0 = end;
    app.update();
    editor
}

fn last_completion_id(app: &App) -> bevy_lsp::LspRequestId {
    app.world()
        .resource::<Requested>()
        .0
        .iter()
        .rev()
        .find_map(|p| match p {
            bevy_lsp::LspOutbound::Completion { id, .. } => Some(*id),
            _ => None,
        })
        .expect("completion requested")
}

fn resolve_ids(app: &App) -> Vec<(String, bevy_lsp::LspRequestId)> {
    app.world()
        .resource::<Requested>()
        .0
        .iter()
        .filter_map(|p| match p {
            bevy_lsp::LspOutbound::ResolveCompletionItem { item, id } => {
                Some((item.label.clone(), *id))
            }
            _ => None,
        })
        .collect()
}

/// Open completion at the caret and answer it with `items`.
fn complete_with(
    app: &mut App,
    editor: Entity,
    items: Vec<lsp_types::CompletionItem>,
    incomplete: bool,
) {
    app.world_mut()
        .trigger(bevy_code_editor::input::commands::RequestCompletion { entity: editor });
    app.update();
    let id = last_completion_id(app);
    app.world_mut().trigger(bevy_lsp::LspCompletionResponse {
        entity: editor,
        id,
        items,
        is_incomplete: incomplete,
    });
    app.update();
}

fn item(label: &str) -> lsp_types::CompletionItem {
    lsp_types::CompletionItem {
        label: label.into(),
        ..Default::default()
    }
}

fn type_text(app: &mut App, editor: Entity, text: &str) {
    app.world_mut()
        .get_mut::<bevy_instanced_text_editor::TextEditQueue>(editor)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::Insert(text.into()));
    app.update();
}

fn menu_labels(app: &App, editor: Entity) -> Vec<String> {
    let menu = app
        .world()
        .get::<bevy_code_editor::completion::CompletionMenu>(editor)
        .unwrap();
    menu.visible()
        .iter()
        .map(|&i| menu.entries()[i].label.clone())
        .collect()
}

fn lsp_range(line: u32, start: u32, end: u32) -> lsp_types::Range {
    lsp_types::Range::new(
        lsp_types::Position::new(line, start),
        lsp_types::Position::new(line, end),
    )
}

/// Accepting applies the server's `textEdit` as a snippet, with its
/// `additionalTextEdits`, as one undo step, and selects the first tabstop.
#[test]
fn accept_applies_text_edit_snippet_and_additional_edits_as_one_step() {
    use bevy_code_editor::input::commands::ApplyCompletion;
    use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};

    let mut app = make_editor_lsp_app();
    let text = "use std;\nfn main() { pri";
    let editor = completion_editor(&mut app, text);
    let println = lsp_types::CompletionItem {
        text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
            range: lsp_range(1, 12, 15),
            new_text: "println!(\"${1:msg}\")$0".into(),
        })),
        insert_text_format: Some(lsp_types::InsertTextFormat::SNIPPET),
        additional_text_edits: Some(vec![lsp_types::TextEdit {
            range: lsp_range(0, 0, 0),
            new_text: "use fmt;\n".into(),
        }]),
        ..item("println!")
    };
    complete_with(&mut app, editor, vec![println], false);
    assert_eq!(menu_labels(&app, editor), vec!["println!"]);

    app.world_mut().trigger(ApplyCompletion {
        entity: editor,
        item_index: 0,
    });
    app.update();
    let done = "use fmt;\nuse std;\nfn main() { println!(\"msg\")";
    assert_eq!(editor_text(&app, editor), done);
    let selection = app
        .world()
        .get::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap();
    let primary = selection.selections.primary();
    let msg = done.find("msg").unwrap();
    assert_eq!(
        (primary.anchor_offset().0, primary.head_offset().0),
        (msg, msg + 3),
        "the first tabstop's placeholder is selected"
    );
    assert!(!app
        .world()
        .get::<bevy_code_editor::completion::CompletionMenu>(editor)
        .unwrap()
        .is_open());

    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::Undo);
    app.update();
    assert_eq!(editor_text(&app, editor), text, "one undo reverts it all");
}

/// Entries keep the server's `sortText` order, filtered by what is typed;
/// `preselect` picks the selection.
#[test]
fn typing_filters_in_sort_order_and_preselect_selects() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "pr");
    let sorted = |label: &str, sort: &str| lsp_types::CompletionItem {
        sort_text: Some(sort.into()),
        ..item(label)
    };
    let preselected = lsp_types::CompletionItem {
        preselect: Some(true),
        ..sorted("print", "b")
    };
    complete_with(
        &mut app,
        editor,
        vec![preselected, sorted("println", "a"), sorted("format", "c")],
        false,
    );
    assert_eq!(menu_labels(&app, editor), vec!["println", "print"]);
    let menu = app
        .world()
        .get::<bevy_code_editor::completion::CompletionMenu>(editor)
        .unwrap();
    assert_eq!(menu.active_entry().unwrap().label, "print");

    type_text(&mut app, editor, "l");
    assert_eq!(menu_labels(&app, editor), vec!["println"]);
}

/// Enter accepts instead of breaking the line; a commit character accepts
/// and is still typed.
#[test]
fn enter_and_commit_characters_accept() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "fo");
    complete_with(&mut app, editor, vec![item("foo")], false);
    type_text(&mut app, editor, "\n");
    assert_eq!(editor_text(&app, editor), "foo");

    let editor = completion_editor(&mut app, "ba");
    let committing = lsp_types::CompletionItem {
        commit_characters: Some(vec!["(".into()]),
        ..item("bar")
    };
    complete_with(&mut app, editor, vec![committing], false);
    type_text(&mut app, editor, "(");
    // `(` is still typed (and auto-closed).
    assert_eq!(editor_text(&app, editor), "bar()");
}

/// A menu nobody draws takes no keys: without `LspPopupsPresented`, Enter
/// breaks the line under a shown completion menu.
#[test]
fn undrawn_popups_take_no_keys() {
    let mut app = make_editor_lsp_app();
    app.world_mut()
        .remove_resource::<bevy_code_editor_lsp::lsp_ui::LspPopupsPresented>();
    let editor = completion_editor(&mut app, "fo");
    complete_with(&mut app, editor, vec![item("foo")], false);
    assert!(!menu_labels(&app, editor).is_empty());
    type_text(&mut app, editor, "\n");
    assert_eq!(editor_text(&app, editor), "fo\n");
}

/// While the server says its list is incomplete, typing asks again.
#[test]
fn incomplete_lists_are_requested_again_as_you_type() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "fo");
    complete_with(&mut app, editor, vec![item("foo")], true);
    let first = last_completion_id(&app);
    type_text(&mut app, editor, "o");
    app.update();
    assert_ne!(last_completion_id(&app), first, "asked again");
}

/// The selected entry is resolved once, and its documentation shows.
#[test]
fn the_selected_entry_is_resolved_once() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "x");
    complete_with(&mut app, editor, vec![item("xa"), item("xb")], false);
    let asked = resolve_ids(&app);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "xa");
    app.world_mut()
        .trigger(bevy_lsp::LspCompletionItemResolveResponse {
            entity: editor,
            id: asked[0].1,
            item: Box::new(lsp_types::CompletionItem {
                documentation: Some(lsp_types::Documentation::String("docs".into())),
                ..item("xa")
            }),
        });
    app.update();
    app.update();
    let menu = app
        .world()
        .get::<bevy_code_editor::completion::CompletionMenu>(editor)
        .unwrap();
    assert_eq!(
        menu.active_entry().unwrap().documentation.as_deref(),
        Some("docs")
    );
    assert_eq!(resolve_ids(&app).len(), 1, "not resolved again");
}

/// An entry accepted before it was resolved still gets the import the
/// server sends only on resolve.
#[test]
fn additional_edits_that_come_on_resolve_apply_after_accept() {
    use bevy_code_editor::input::commands::ApplyCompletion;

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "\nHashM");
    complete_with(&mut app, editor, vec![item("HashMap")], false);
    let (_, id) = resolve_ids(&app)[0].clone();
    app.world_mut().trigger(ApplyCompletion {
        entity: editor,
        item_index: 0,
    });
    app.update();
    assert_eq!(editor_text(&app, editor), "\nHashMap");
    app.world_mut()
        .trigger(bevy_lsp::LspCompletionItemResolveResponse {
            entity: editor,
            id,
            item: Box::new(lsp_types::CompletionItem {
                additional_text_edits: Some(vec![lsp_types::TextEdit {
                    range: lsp_range(0, 0, 0),
                    new_text: "use std::collections::HashMap;".into(),
                }]),
                ..item("HashMap")
            }),
        });
    app.update();
    assert_eq!(
        editor_text(&app, editor),
        "use std::collections::HashMap;\nHashMap"
    );
}

/// Buffer words complete only in an editor that opts in.
#[test]
fn buffer_words_are_opt_in() {
    use bevy_code_editor::completion::WordCompletion;

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "foobar fo");
    complete_with(&mut app, editor, vec![], false);
    assert!(menu_labels(&app, editor).is_empty());

    app.world_mut()
        .entity_mut(editor)
        .insert(WordCompletion::default());
    complete_with(&mut app, editor, vec![], false);
    assert_eq!(menu_labels(&app, editor), vec!["foobar"]);
    complete_with(&mut app, editor, vec![item("format")], false);
    assert_eq!(
        menu_labels(&app, editor),
        vec!["format"],
        "words are a fallback by default"
    );
}

/// The word just typed reaches the server before the completion request
/// for it, without waiting out the change debounce.
#[test]
fn completion_requests_follow_the_typed_change() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "fo");
    app.world_mut().resource_mut::<Requested>().0.clear();
    type_text(&mut app, editor, "o");
    app.world_mut()
        .trigger(bevy_code_editor::input::commands::RequestCompletion { entity: editor });
    app.update();
    let seen = &app.world().resource::<Requested>().0;
    let change = seen
        .iter()
        .position(|p| matches!(p, bevy_lsp::LspOutbound::DidChange { .. }));
    let completion = seen
        .iter()
        .position(|p| matches!(p, bevy_lsp::LspOutbound::Completion { .. }));
    assert!(change.is_some() && completion.is_some(), "{seen:?}");
    assert!(change < completion, "{seen:?}");
}

/// Buffer words work in an editor with no language server.
#[test]
fn buffer_words_complete_without_a_server() {
    use bevy_code_editor::completion::WordCompletion;

    let mut app = make_editor_lsp_app();
    let editor = spawn_focused_code_editor(&mut app, "foobar fo");
    app.world_mut()
        .entity_mut(editor)
        .insert(WordCompletion::default());
    app.world_mut()
        .get_mut::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap()
        .selections = bevy_code_editor::types::SelectionCollection::with_cursor(9);
    app.update();
    app.world_mut()
        .trigger(bevy_code_editor::input::commands::RequestCompletion { entity: editor });
    app.update();
    assert_eq!(menu_labels(&app, editor), vec!["foobar"]);
    type_text(&mut app, editor, "\n");
    assert_eq!(editor_text(&app, editor), "foobar foobar");
}

/// Backspacing the typed word away closes the menu, so Enter breaks the
/// line again.
#[test]
fn backspacing_the_word_away_closes_the_menu() {
    use bevy_code_editor::completion::CompletionMenu;

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "f");
    complete_with(&mut app, editor, vec![item("foo")], false);
    assert!(app
        .world()
        .get::<CompletionMenu>(editor)
        .unwrap()
        .is_shown());
    app.world_mut()
        .get_mut::<bevy_instanced_text_editor::TextEditQueue>(editor)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::Backspace);
    app.update();
    assert!(!app.world().get::<CompletionMenu>(editor).unwrap().is_open());
}

/// A snippet accepted by a commit character still starts its tabstops.
#[test]
fn a_snippet_accepted_by_a_commit_character_keeps_its_tabstops() {
    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "ve");
    let snippet = lsp_types::CompletionItem {
        insert_text: Some("vec![${1:x}]".into()),
        insert_text_format: Some(lsp_types::InsertTextFormat::SNIPPET),
        commit_characters: Some(vec![";".into()]),
        ..item("vec!")
    };
    complete_with(&mut app, editor, vec![snippet], false);
    type_text(&mut app, editor, ";");
    assert_eq!(editor_text(&app, editor), "vec![x];");
    let selection = app
        .world()
        .get::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap();
    let primary = selection.selections.primary();
    assert_eq!((primary.anchor_offset().0, primary.head_offset().0), (5, 6));
}

/// Positions in an answer are read in the text the request saw, and carried
/// over the edits made while it was out.
#[test]
fn answers_are_mapped_over_edits_made_while_waiting() {
    use bevy_code_editor::input::commands::ApplyCompletion;
    use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "fo");
    app.world_mut()
        .trigger(bevy_code_editor::input::commands::RequestCompletion { entity: editor });
    app.update();
    let id = last_completion_id(&app);
    let at = app
        .world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap()
        .revision();
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .push(CodeEdit::ReplaceMany {
            at,
            edits: vec![(0..0, "// c\n".into())],
        });
    app.update();
    let foobar = lsp_types::CompletionItem {
        text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
            range: lsp_range(0, 0, 2),
            new_text: "foobar".into(),
        })),
        additional_text_edits: Some(vec![lsp_types::TextEdit {
            range: lsp_range(0, 0, 0),
            new_text: "use a;\n".into(),
        }]),
        ..item("foobar")
    };
    app.world_mut().trigger(bevy_lsp::LspCompletionResponse {
        entity: editor,
        id,
        items: vec![foobar],
        is_incomplete: false,
    });
    app.update();
    app.world_mut().trigger(ApplyCompletion {
        entity: editor,
        item_index: 0,
    });
    app.update();
    assert_eq!(editor_text(&app, editor), "use a;\n// c\nfoobar");
}

// ---- 14d: code actions, navigation, formatting, hover, signature help ----

/// An editor on a server with `capabilities`, caret at `caret`.
fn lsp_editor(
    app: &mut App,
    capabilities: ServerCapabilities,
    text: &str,
    caret: usize,
) -> (Entity, Url) {
    let service = app.world_mut().spawn(LspClient::new()).id();
    app.world_mut()
        .get_mut::<bevy_lsp::LspServerCapabilities>(service)
        .unwrap()
        .set(capabilities);
    let (editor, uri) = attach_to(app, service, text, "wired.rs");
    set_caret(app, editor, caret);
    (editor, uri)
}

fn set_caret(app: &mut App, editor: Entity, at: usize) {
    app.world_mut()
        .get_mut::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap()
        .selections = bevy_code_editor::types::SelectionCollection::with_cursor(at);
    app.world_mut()
        .get_mut::<bevy_code_editor::types::CursorState>(editor)
        .unwrap()
        .position
        .0 = at;
    app.update();
}

fn caret(app: &App, editor: Entity) -> usize {
    app.world()
        .get::<bevy_code_editor::types::CursorState>(editor)
        .unwrap()
        .position
        .0
}

fn all_capabilities() -> ServerCapabilities {
    use lsp_types::OneOf;
    ServerCapabilities {
        definition_provider: Some(OneOf::Left(true)),
        references_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        code_action_provider: Some(lsp_types::CodeActionProviderCapability::Options(
            lsp_types::CodeActionOptions {
                resolve_provider: Some(true),
                ..Default::default()
            },
        )),
        signature_help_provider: Some(lsp_types::SignatureHelpOptions {
            trigger_characters: Some(vec!["(".into()]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// `GotoDefinition` asks at the caret (or the given char), and a same-file
/// answer moves the caret and collapses the selection there.
#[test]
fn goto_definition_asks_at_the_caret_and_moves_it() {
    use bevy_code_editor_lsp::commands::{FindReferences, GotoDefinition};
    use bevy_lsp::{LspDefinitionResponse, LspOutbound};
    use lsp_types::{Location, Position};

    let mut app = make_editor_lsp_app();
    let (editor, uri) = lsp_editor(&mut app, all_capabilities(), "fn foo() {}\nfoo();", 13);
    app.world_mut().trigger(GotoDefinition {
        entity: editor,
        char_index: None,
    });
    let asked = sent(&app).into_iter().find_map(|p| match p {
        LspOutbound::GotoDefinition { position, id, .. } => Some((position, id)),
        _ => None,
    });
    let (position, id) = asked.expect("definition requested");
    assert_eq!(position, Position::new(1, 1));

    app.world_mut().trigger(FindReferences {
        entity: editor,
        char_index: Some(3),
    });
    assert!(sent(&app).iter().any(|p| matches!(
        p,
        LspOutbound::References { position, .. } if *position == Position::new(0, 3)
    )));

    app.world_mut().trigger(LspDefinitionResponse {
        entity: editor,
        id,
        locations: vec![Location {
            uri,
            range: lsp_range(0, 3, 6),
        }],
    });
    app.update();
    assert_eq!(caret(&app, editor), 3);
    let selection = app
        .world()
        .get::<bevy_code_editor::types::SelectionState>(editor)
        .unwrap();
    assert_eq!(selection.selections.len(), 1);
    assert_eq!(selection.selections.cursor_pos().0, 3);
}

/// `FormatDocument` sends the editor's indentation, after the edits still
/// waiting out the change debounce, and does nothing read-only.
#[test]
fn format_document_follows_pending_edits_and_respects_read_only() {
    use bevy_code_editor_lsp::commands::FormatDocument;
    use bevy_lsp::{LspDocument, LspOutbound};

    let mut app = make_editor_lsp_app();
    let (editor, _) = lsp_editor(&mut app, all_capabilities(), "fn a() {}", 9);
    app.world_mut()
        .get_mut::<bevy_code_editor::settings::Indentation>(editor)
        .unwrap()
        .tab_size = 2;
    type_text(&mut app, editor, " ");
    assert!(!app
        .world()
        .get::<LspDocument>(editor)
        .unwrap()
        .has_pending_changes());
    app.world_mut().trigger(FormatDocument { entity: editor });
    let outbound = sent(&app);
    let change = outbound
        .iter()
        .position(|p| matches!(p, LspOutbound::DidChange { .. }));
    let format = outbound
        .iter()
        .position(|p| matches!(p, LspOutbound::Formatting { .. }));
    assert!(
        change.is_some() && change < format,
        "the typed edit goes out before the request: {outbound:?}"
    );
    let options = outbound.into_iter().find_map(|p| match p {
        LspOutbound::Formatting { options, .. } => Some(options),
        _ => None,
    });
    assert_eq!(options.expect("formatting requested").tab_size, 2);

    app.update();
    app.world_mut()
        .get_mut::<bevy_code_editor::settings::Misc>(editor)
        .unwrap()
        .read_only = true;
    app.world_mut().trigger(FormatDocument { entity: editor });
    assert!(!sent(&app)
        .iter()
        .any(|p| matches!(p, LspOutbound::Formatting { .. })));
}

fn quick_fix(
    title: &str,
    uri: &Url,
    edit: Option<lsp_types::TextEdit>,
) -> bevy_lsp::CodeActionOrCommand {
    bevy_lsp::CodeActionOrCommand::Action(Box::new(lsp_types::CodeAction {
        title: title.into(),
        edit: edit.map(|e| lsp_types::WorkspaceEdit {
            changes: Some([(uri.clone(), vec![e])].into_iter().collect()),
            ..Default::default()
        }),
        ..Default::default()
    }))
}

/// Code actions are asked with the diagnostics under the caret; Down then
/// Enter applies the second one; one without an edit is resolved first.
#[test]
fn code_actions_are_asked_with_diagnostics_picked_with_keys_and_resolved() {
    use bevy_code_editor_lsp::commands::RequestCodeActions;
    use bevy_code_editor_lsp::lsp_ui::LspCodeActionsPopup;
    use bevy_lsp::{
        LspCodeActionResolveResponse, LspCodeActionsResponse, LspDiagnosticsUpdated, LspOutbound,
    };

    let mut app = make_editor_lsp_app();
    let (editor, uri) = lsp_editor(&mut app, all_capabilities(), "let x = 1;", 4);
    app.world_mut().write_message(LspDiagnosticsUpdated {
        entity: editor,
        uri: uri.clone(),
        version: None,
        diagnostics: vec![
            lsp_types::Diagnostic {
                range: lsp_range(0, 4, 5),
                message: "under".into(),
                ..Default::default()
            },
            lsp_types::Diagnostic {
                range: lsp_range(0, 8, 9),
                message: "elsewhere".into(),
                ..Default::default()
            },
        ],
    });
    app.update();

    app.world_mut()
        .trigger(RequestCodeActions { entity: editor });
    let (diagnostics, id) = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::CodeAction {
                diagnostics, id, ..
            } => Some((diagnostics, id)),
            _ => None,
        })
        .expect("code actions requested");
    let messages: Vec<_> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages, ["under"]);

    app.world_mut().trigger(LspCodeActionsResponse {
        entity: editor,
        id,
        actions: vec![
            quick_fix("first", &uri, Some(edit((0, 3), "const"))),
            quick_fix("second", &uri, Some(edit((4, 5), "y"))),
        ],
    });
    app.update();
    send_key(
        &mut app,
        editor,
        KeyCode::ArrowDown,
        bevy::input::keyboard::Key::ArrowDown,
    );
    app.update();
    assert_eq!(
        app.world()
            .get::<LspCodeActionsPopup>(editor)
            .unwrap()
            .selected_index,
        1
    );
    assert_eq!(caret(&app, editor), 4, "the popup took the key");
    send_key(
        &mut app,
        editor,
        KeyCode::Enter,
        bevy::input::keyboard::Key::Enter,
    );
    app.update();
    app.update();
    assert_eq!(editor_text(&app, editor), "let y = 1;");
    assert!(!app
        .world()
        .get::<LspCodeActionsPopup>(editor)
        .unwrap()
        .is_visible());

    // An action that comes without its edit is resolved, then applied.
    set_caret(&mut app, editor, 4);
    app.world_mut()
        .trigger(RequestCodeActions { entity: editor });
    let id = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::CodeAction { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    app.world_mut().trigger(LspCodeActionsResponse {
        entity: editor,
        id,
        actions: vec![quick_fix("lazy", &uri, None)],
    });
    app.update();
    app.world_mut()
        .trigger(bevy_code_editor_lsp::commands::ApplyCodeAction {
            entity: editor,
            index: 0,
        });
    let resolve = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::CodeActionResolve { action, id } => Some((action, id)),
            _ => None,
        })
        .expect("resolve requested");
    app.world_mut().flush();
    let mut resolved = resolve.0;
    resolved.edit = Some(lsp_types::WorkspaceEdit {
        changes: Some(
            [(uri.clone(), vec![edit((4, 5), "z")])]
                .into_iter()
                .collect(),
        ),
        ..Default::default()
    });
    app.world_mut().trigger(LspCodeActionResolveResponse {
        entity: editor,
        id: resolve.1,
        action: resolved,
    });
    app.update();
    assert_eq!(editor_text(&app, editor), "let z = 1;");
}

/// The code actions popup closes when the caret moves away.
#[test]
fn code_actions_close_when_the_caret_moves() {
    use bevy_code_editor_lsp::commands::RequestCodeActions;
    use bevy_code_editor_lsp::lsp_ui::LspCodeActionsPopup;
    use bevy_lsp::{LspCodeActionsResponse, LspOutbound};

    let mut app = make_editor_lsp_app();
    let (editor, uri) = lsp_editor(&mut app, all_capabilities(), "let x = 1;", 4);
    app.world_mut()
        .trigger(RequestCodeActions { entity: editor });
    let id = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::CodeAction { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    app.world_mut().trigger(LspCodeActionsResponse {
        entity: editor,
        id,
        actions: vec![quick_fix("fix", &uri, None)],
    });
    app.update();
    assert!(app
        .world()
        .get::<LspCodeActionsPopup>(editor)
        .unwrap()
        .is_visible());
    app.world_mut()
        .get_mut::<bevy_instanced_text_editor::TextEditQueue>(editor)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::Right(false));
    app.update();
    assert!(!app
        .world()
        .get::<LspCodeActionsPopup>(editor)
        .unwrap()
        .is_visible());
}

fn signature(label: &str) -> lsp_types::SignatureInformation {
    lsp_types::SignatureInformation {
        label: label.into(),
        documentation: None,
        parameters: None,
        active_parameter: None,
    }
}

fn last_signature_id(app: &App) -> Option<bevy_lsp::LspRequestId> {
    sent(app).into_iter().rev().find_map(|p| match p {
        bevy_lsp::LspOutbound::SignatureHelp { id, .. } => Some(id),
        _ => None,
    })
}

/// Signature help follows the typing inside the call, and closes when the
/// caret goes before where it opened, or on Escape.
#[test]
fn signature_help_follows_typing_and_closes_outside_the_call() {
    use bevy_code_editor_lsp::commands::RequestSignatureHelp;
    use bevy_code_editor_lsp::lsp_ui::LspSignatureHelpPopup;
    use bevy_lsp::LspSignatureHelpResponse;

    let mut app = make_editor_lsp_app();
    let (editor, _) = lsp_editor(&mut app, all_capabilities(), "foo(", 4);
    app.world_mut().trigger(RequestSignatureHelp {
        entity: editor,
        char_index: 4,
    });
    let id = last_signature_id(&app).expect("signature help requested");
    app.world_mut().trigger(LspSignatureHelpResponse {
        entity: editor,
        id,
        signatures: vec![signature("foo(a, b)")],
        active_signature: None,
        active_parameter: None,
    });
    app.update();
    let shown = |app: &App| {
        app.world()
            .get::<LspSignatureHelpPopup>(editor)
            .unwrap()
            .is_visible()
    };
    assert!(shown(&app));

    // Typing inside the call asks again (in the frame that applies the
    // edit) and keeps the popup up meanwhile.
    type_text(&mut app, editor, "1");
    assert!(last_signature_id(&app).is_some_and(|again| again > id));
    assert!(shown(&app));

    // Escape closes it.
    send_key(
        &mut app,
        editor,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    app.update();
    assert!(!shown(&app));

    // Reopened, moving before the call closes it.
    app.world_mut().trigger(RequestSignatureHelp {
        entity: editor,
        char_index: 5,
    });
    let id = last_signature_id(&app).unwrap();
    app.world_mut().trigger(LspSignatureHelpResponse {
        entity: editor,
        id,
        signatures: vec![signature("foo(a, b)")],
        active_signature: None,
        active_parameter: None,
    });
    app.update();
    assert!(shown(&app));
    set_caret(&mut app, editor, 2);
    assert!(!shown(&app));
}

/// A hover asked past the end of a line asks at the line's last char.
#[test]
fn hover_past_the_end_of_a_line_asks_at_its_last_char() {
    use bevy_code_editor_lsp::commands::RequestHover;
    use bevy_lsp::LspOutbound;

    let mut app = make_editor_lsp_app();
    let (editor, _) = lsp_editor(&mut app, all_capabilities(), "ab\ncd", 0);
    app.world_mut()
        .get_mut::<bevy_code_editor_lsp::settings::LspConfig>(editor)
        .unwrap()
        .hover
        .delay_ms = 0;
    record_requests(&mut app);
    app.world_mut().trigger(RequestHover {
        entity: editor,
        char_index: 2,
    });
    app.update();
    app.update();
    let position = app
        .world()
        .resource::<Requested>()
        .0
        .iter()
        .find_map(|p| match p {
            LspOutbound::Hover { position, .. } => Some(*position),
            _ => None,
        })
        .expect("hover requested");
    assert_eq!(position, lsp_types::Position::new(0, 1));
}

/// Review fixes for 14d: a long answer is cut to what the popup shows, a
/// failed resolve is forgotten, and focusing another editor closes the
/// popups whose keys no longer reach it.
#[test]
fn code_actions_are_capped_resolves_forgotten_and_closed_on_blur() {
    use bevy_code_editor_lsp::commands::{ApplyCodeAction, RequestCodeActions};
    use bevy_code_editor_lsp::lsp_ui::commands::PendingCodeActionResolve;
    use bevy_code_editor_lsp::lsp_ui::state::CODE_ACTIONS_MAX;
    use bevy_code_editor_lsp::lsp_ui::LspCodeActionsPopup;
    use bevy_lsp::{LspCodeActionsResponse, LspMethod, LspOutbound, LspRequestFailed};

    let mut app = make_editor_lsp_app();
    let (editor, uri) = lsp_editor(&mut app, all_capabilities(), "let x = 1;", 4);
    let ask = |app: &mut App| {
        app.world_mut()
            .trigger(RequestCodeActions { entity: editor });
        sent(app)
            .into_iter()
            .find_map(|p| match p {
                LspOutbound::CodeAction { id, .. } => Some(id),
                _ => None,
            })
            .unwrap()
    };
    let id = ask(&mut app);
    app.world_mut().trigger(LspCodeActionsResponse {
        entity: editor,
        id,
        actions: (0..15)
            .map(|i| quick_fix(&format!("fix {i}"), &uri, None))
            .collect(),
    });
    app.update();
    let actions = |app: &App| {
        app.world()
            .get::<LspCodeActionsPopup>(editor)
            .unwrap()
            .actions
            .len()
    };
    assert_eq!(actions(&app), CODE_ACTIONS_MAX);

    // A resolve that fails leaves nothing behind to apply later.
    app.world_mut().trigger(ApplyCodeAction {
        entity: editor,
        index: 0,
    });
    app.world_mut().flush();
    let resolve_id = sent(&app)
        .into_iter()
        .find_map(|p| match p {
            LspOutbound::CodeActionResolve { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: resolve_id,
        method: LspMethod::CodeActionResolve,
        error: rpc_error("no"),
    });
    app.world_mut().flush();
    assert!(app
        .world()
        .get::<PendingCodeActionResolve>(editor)
        .is_none());

    // Focusing another editor closes this one's popup.
    let id = ask(&mut app);
    app.world_mut().trigger(LspCodeActionsResponse {
        entity: editor,
        id,
        actions: vec![quick_fix("fix", &uri, None)],
    });
    app.update();
    assert_eq!(actions(&app), 1);
    let other = spawn_focused_code_editor(&mut app, "other");
    app.update();
    assert_ne!(other, editor);
    assert_eq!(actions(&app), 0);
}

/// Without a signature help provider nothing is asked, and typing doesn't
/// keep asking.
#[test]
fn signature_help_needs_the_server_capability() {
    use bevy_code_editor_lsp::commands::RequestSignatureHelp;

    let mut app = make_editor_lsp_app();
    let (editor, _) = lsp_editor(&mut app, ServerCapabilities::default(), "foo(", 4);
    app.world_mut().trigger(RequestSignatureHelp {
        entity: editor,
        char_index: 4,
    });
    assert!(last_signature_id(&app).is_none());
    type_text(&mut app, editor, "1");
    assert!(last_signature_id(&app).is_none());
}

/// 14e: the popups take their keys in their own system before the
/// editor's filter. Escape taken by the menu leaves go-to-line open, the
/// caret motion of Ctrl+Alt+Down (add a cursor) isn't the menu's, and a
/// shown rename field drops the editor's keys.
#[test]
fn popup_keys_hand_off_to_the_editor_filter() {
    use bevy_code_editor::completion::CompletionMenu;
    use bevy_code_editor::types::{GotoLineState, ModalOpen};
    use bevy_code_editor_lsp::lsp_ui::LspRenamePopup;

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "f");
    complete_with(&mut app, editor, vec![item("foo"), item("far")], false);
    let menu = |app: &App| {
        let menu = app.world().get::<CompletionMenu>(editor).unwrap();
        (menu.is_shown(), menu.active())
    };
    assert_eq!(menu(&app), (true, 0));

    // Ctrl+Alt+Down: not the menu's.
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::SuperLeft);
    }
    app.world_mut()
        .get_mut::<bevy_instanced_text_editor::TextEditQueue>(editor)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::Down(false));
    app.update();
    assert_eq!(menu(&app), (true, 0));
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
    }

    // Escape closes the menu and nothing else.
    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .active = true;
    send_key(
        &mut app,
        editor,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    app.update();
    assert!(!menu(&app).0);
    assert!(app.world().get::<GotoLineState>(editor).unwrap().active);
    // The next Escape, with no popup, closes go-to-line.
    send_key(
        &mut app,
        editor,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    app.update();
    assert!(!app.world().get::<GotoLineState>(editor).unwrap().active);

    // A shown rename field marks the editor modal; its keys are dropped.
    *app.world_mut().get_mut::<LspRenamePopup>(editor).unwrap() = LspRenamePopup::Editing {
        position: lsp_types::Position::new(0, 0),
        range: lsp_range(0, 0, 1),
        original_text: "f".into(),
        new_name: "f".into(),
    };
    app.update();
    assert!(app.world().get::<ModalOpen>(editor).is_some());
    let before = editor_text(&app, editor);
    type_text(&mut app, editor, "x");
    assert_eq!(editor_text(&app, editor), before);
    app.world_mut()
        .get_mut::<LspRenamePopup>(editor)
        .unwrap()
        .dismiss();
    app.update();
    assert!(app.world().get::<ModalOpen>(editor).is_none());
}

/// What bevy_lsp sends, in the order it sends it.
#[derive(Resource, Default)]
struct Sent(Vec<String>);

fn record_sent(mut requests: MessageReader<LspRequest>, mut sent: ResMut<Sent>) {
    for request in requests.read() {
        sent.0.push(match &request.payload {
            LspOutbound::DidChange { changes, .. } => changes
                .iter()
                .map(|c| match c.range {
                    Some(_) => format!("insert {:?}", c.text),
                    None => format!("whole {:?}", c.text),
                })
                .collect::<Vec<_>>()
                .join(", "),
            LspOutbound::SignatureHelp { .. } => "signatureHelp".into(),
            _ => continue,
        });
    }
}

/// Typing `(` asks for signature help after the edits it's about: the
/// server has the `(` when it answers. (The request went out first, and the
/// server, without the `(`, had nothing to show.) Opening a file into the
/// editor as it attaches doesn't put its text in twice either.
#[test]
fn typing_a_trigger_character_sends_the_edit_before_signature_help() {
    use bevy_code_editor_lsp::lsp_ui::attach_lsp;
    use bevy_lsp::LspServerCapabilities as BevyLspCaps;
    use lsp_types::{SignatureHelpOptions, SignatureHelpParams};

    let mut app = make_editor_lsp_app();
    app.init_resource::<Sent>().add_systems(
        Update,
        record_sent
            .after(bevy_lsp::LspSystems::FlushDocumentChanges)
            .before(bevy_lsp::LspSystems::DispatchRequests),
    );
    let caps = ServerCapabilities {
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".into()]),
            ..Default::default()
        }),
        text_document_sync: Some(lsp_types::TextDocumentSyncCapability::Kind(
            lsp_types::TextDocumentSyncKind::INCREMENTAL,
        )),
        ..Default::default()
    };
    let (transport, fake) = FakeLanguageServer::new(caps);
    fake.set_request_handler::<lsp_types::request::SignatureHelpRequest, _, _>(
        |_: SignatureHelpParams| async move { Ok(None) },
    );
    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    // Opened as a host opens a file: its text queued, and the document
    // attached with that text, in one frame.
    let editor = spawn_focused_code_editor(&mut app, "");
    let text = "fn main() { f }";
    app.world_mut()
        .entity_mut(editor)
        .get_mut::<bevy_code_editor::prelude::CodeEditQueue>()
        .unwrap()
        .push(bevy_code_editor::prelude::CodeEdit::SetText(text.into()));
    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
    {
        let mut state =
            bevy::ecs::system::SystemState::<(Commands, MessageWriter<LspRequest>)>::new(
                app.world_mut(),
            );
        let (mut commands, mut requests) = state.get_mut(app.world_mut()).unwrap();
        let uri = Url::parse("file:///tmp/lsp_integration/sig.rs").unwrap();
        attach_lsp(
            &mut commands,
            &mut requests,
            editor,
            service,
            uri,
            "rust",
            text.into(),
        );
        state.apply(app.world_mut());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline
        && !app
            .world()
            .get::<BevyLspCaps>(editor)
            .is_some_and(|c| c.supports_signature_help())
    {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    // Edits go out on the next frame, so nothing's waiting when `(` is
    // typed: the opened text went out long before, as in a real session.
    app.world_mut()
        .get_mut::<bevy_code_editor_lsp::settings::LspConfig>(editor)
        .unwrap()
        .did_change_delay_ms = 0;
    for _ in 0..30 {
        app.update();
    }
    // The caret after `f`, then `(`.
    {
        let mut selection = app
            .world_mut()
            .get_mut::<bevy_code_editor::types::SelectionState>(editor)
            .unwrap();
        selection.selections.set_cursor(13);
    }
    app.update();
    send_key(
        &mut app,
        editor,
        KeyCode::Digit9,
        bevy::input::keyboard::Key::Character("(".into()),
    );
    for _ in 0..10 {
        app.update();
    }
    let sent = &app.world().resource::<Sent>().0;
    let signature = sent
        .iter()
        .position(|s| s == "signatureHelp")
        .unwrap_or_else(|| panic!("no signature help asked for: {sent:?}"));
    assert!(
        sent[..signature].iter().any(|s| s.contains('(')),
        "the `(` goes out before signature help: {sent:?}"
    );
    // And only then: asked for before the edit was emitted, the request
    // went out with a whole-document flush that already had the `(`, and
    // the edit followed as an insertion, putting it in twice.
    assert_eq!(signature, sent.len() - 1, "nothing after: {sent:?}");
    // The `didOpen` had the text: the queued edit that put it in the
    // editor goes out as the whole document, not as an insertion of it.
    assert!(
        !sent.iter().any(|s| s.contains("insert \"fn main")),
        "the text inserted again: {sent:?}"
    );
}

/// What Bevy's `TextInput` does with the keys a field doesn't take (its
/// plugin needs the whole UI stack): Enter and Escape keep bubbling, and
/// Escape blurs the field.
fn text_input_lets_keys_bubble(
    mut input: On<bevy::input_focus::FocusedInput<bevy::input::keyboard::KeyboardInput>>,
    fields: Query<(), With<bevy::text::EditableText>>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
) {
    use bevy::input::keyboard::Key;
    if !fields.contains(input.event().focused_entity) {
        return;
    }
    if input.event().input.logical_key == Key::Escape {
        focus.clear();
    }
    input.propagate(true);
}

/// A go-to-line field under `editor`, with `text` in it, as the app spawns
/// it; the app has a stand-in for `TextInput`'s key observer.
fn go_to_line_field(text: &str) -> (App, Entity, Entity) {
    use bevy_code_editor::types::{GotoLineField, GotoLineState};
    let mut app = make_editor_lsp_app_with(|app| {
        app.add_observer(text_input_lets_keys_bubble);
    });
    let editor = spawn_focused_code_editor(&mut app, "a\nb\nc\n");
    app.update();
    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .active = true;
    // In a box, as the app draws it.
    let frame = app.world_mut().spawn(ChildOf(editor)).id();
    let field = app
        .world_mut()
        .spawn((
            bevy::text::EditableText::new(text),
            GotoLineField { editor },
            ChildOf(frame),
        ))
        .id();
    app.update();
    (app, editor, field)
}

fn focused(app: &App) -> Option<Entity> {
    app.world()
        .resource::<bevy::input_focus::InputFocus>()
        .get()
}

/// 32d: Enter in the go-to-line field moves the caret and gives the editor
/// focus back, without also reaching the editor as a newline (the key
/// bubbled up to it, and Bevy retargets a bubbling event).
#[test]
fn enter_in_the_go_to_line_field_goes_to_the_line_and_types_nothing() {
    use bevy::input::keyboard::Key;
    use bevy_code_editor::types::GotoLineState;

    let (mut app, editor, field) = go_to_line_field("2");
    assert_eq!(focused(&app), Some(field), "the field takes focus");

    send_key(&mut app, editor, KeyCode::Enter, Key::Enter);
    app.update();
    app.update();
    assert_eq!(focused(&app), Some(editor));
    assert!(!app.world().get::<GotoLineState>(editor).unwrap().active);
    assert_eq!(editor_text(&app, editor), "a\nb\nc\n");
    assert_eq!(
        app.world()
            .get::<bevy_code_editor::types::CursorState>(editor)
            .unwrap()
            .position
            .0,
        2
    );
}

/// 32d: Escape closes the field and the editor keeps focus (`TextInput`
/// blurs the field on Escape).
#[test]
fn escape_in_the_go_to_line_field_closes_it_and_refocuses_the_editor() {
    use bevy::input::keyboard::Key;
    use bevy_code_editor::types::GotoLineState;

    let (mut app, editor, _) = go_to_line_field("2");
    send_key(&mut app, editor, KeyCode::Escape, Key::Escape);
    app.update();
    app.update();
    assert_eq!(focused(&app), Some(editor));
    assert!(!app.world().get::<GotoLineState>(editor).unwrap().active);
    assert_eq!(
        app.world()
            .get::<bevy_code_editor::types::CursorState>(editor)
            .unwrap()
            .position
            .0,
        0,
        "the caret stays"
    );
}

/// Review of #79: a field closed from outside (its state cleared by a
/// command, the host despawning it) took focus with it; the editor gets it.
#[test]
fn a_field_closed_from_outside_gives_the_editor_focus() {
    use bevy_code_editor::types::GotoLineState;

    let (mut app, editor, field) = go_to_line_field("2");
    assert_eq!(focused(&app), Some(field));
    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .clear();
    // The host takes the field down with its state.
    let frame = app.world().get::<ChildOf>(field).unwrap().parent();
    app.world_mut().entity_mut(frame).despawn();
    app.update();
    assert_eq!(focused(&app), Some(editor));
}

/// Review of #79: with no field drawn for it, a rename popup kept the
/// editor's keys and nothing could close it; Escape in the editor does.
#[test]
fn escape_closes_a_rename_popup_with_no_field() {
    use bevy::input::keyboard::Key;
    use bevy_code_editor::types::ModalOpen;
    use bevy_code_editor_lsp::lsp_ui::LspRenamePopup;

    let mut app = make_editor_lsp_app();
    let editor = completion_editor(&mut app, "f");
    *app.world_mut().get_mut::<LspRenamePopup>(editor).unwrap() = LspRenamePopup::Editing {
        position: lsp_types::Position::new(0, 0),
        range: lsp_range(0, 0, 1),
        original_text: "f".into(),
        new_name: "f".into(),
    };
    app.update();
    assert!(app.world().get::<ModalOpen>(editor).is_some());
    send_key(&mut app, editor, KeyCode::Escape, Key::Escape);
    app.update();
    app.update();
    assert!(!app
        .world()
        .get::<LspRenamePopup>(editor)
        .unwrap()
        .is_visible());
    assert!(app.world().get::<ModalOpen>(editor).is_none());
}

/// The adapter adds VS Code's language-server entries to the editor's
/// context menu, before its Cut, Copy and Paste, each triggering the
/// adapter's command for the editor.
#[test]
fn the_context_menu_has_the_language_server_entries() {
    use bevy_code_editor::context_menu::{groups, EditorContextMenuEntries};
    use bevy_code_editor_lsp::commands::{FindReferences, RenameSymbol};

    #[derive(Resource, Default)]
    struct Triggered(Vec<String>);

    let mut app = make_editor_lsp_app_with(|app| {
        app.init_resource::<Triggered>()
            .add_observer(|r: On<RenameSymbol>, mut t: ResMut<Triggered>| {
                t.0.push(format!("rename {}", r.entity));
            })
            .add_observer(|r: On<FindReferences>, mut t: ResMut<Triggered>| {
                t.0.push(format!("references {} {:?}", r.entity, r.char_index));
            });
    });
    let entries = app.world().resource::<EditorContextMenuEntries>();
    let menu: Vec<(&str, u32)> = entries
        .in_order()
        .into_iter()
        .map(|(_, e)| (e.id, e.group))
        .collect();
    assert_eq!(
        menu,
        [
            ("lsp.goto_definition", groups::NAVIGATE),
            ("lsp.find_references", groups::NAVIGATE),
            ("lsp.rename", groups::MODIFY),
            ("lsp.format_document", groups::MODIFY),
            ("lsp.quick_fix", groups::MODIFY),
            ("editor.cut", groups::CLIPBOARD),
            ("editor.copy", groups::CLIPBOARD),
            ("editor.paste", groups::CLIPBOARD),
        ]
    );
    let action = |id: &str| {
        let entries = app.world().resource::<EditorContextMenuEntries>();
        entries.0.iter().find(|e| e.id == id).unwrap().action
    };
    let (rename, references) = (action("lsp.rename"), action("lsp.find_references"));
    let editor = spawn_focused_code_editor(&mut app, "fn f() {}");
    app.world_mut().run_system_with(rename, editor).unwrap();
    app.world_mut().run_system_with(references, editor).unwrap();
    assert_eq!(
        app.world().resource::<Triggered>().0,
        [
            format!("rename {editor}"),
            format!("references {editor} None")
        ]
    );
}

/// The server's entries are listed for an editor whose server has them, and
/// those that change the text not in a read-only one.
#[test]
fn the_context_menu_lists_what_the_server_can_do() {
    use bevy_code_editor::context_menu::{
        EditorContextMenuEntries, OpenContextMenu, ShownContextMenuEntries,
    };
    use bevy_lsp::LspServerCapabilities as Caps;
    use lsp_types::{OneOf, ServerCapabilities};

    let mut app = make_editor_lsp_app();
    let (service, editor, _) = attach_editor_with_encoding(&mut app, "fn f() {}", None);
    let listed = |app: &mut App| -> Vec<&'static str> {
        app.world_mut().trigger(OpenContextMenu { entity: editor });
        app.update();
        let entries = app.world().resource::<EditorContextMenuEntries>();
        let shown = app.world().get::<ShownContextMenuEntries>(editor).unwrap();
        shown.0.iter().map(|&i| entries.0[i].id).collect()
    };
    let clipboard = ["editor.cut", "editor.copy", "editor.paste"];
    let set = |app: &mut App, change: fn(&mut Caps)| {
        change(&mut app.world_mut().get_mut::<Caps>(service).unwrap());
        app.update();
    };
    assert_eq!(listed(&mut app), clipboard, "not initialized");

    set(&mut app, |caps| {
        caps.set(ServerCapabilities {
            definition_provider: Some(OneOf::Left(true)),
            rename_provider: Some(OneOf::Left(true)),
            document_formatting_provider: Some(OneOf::Left(true)),
            ..Default::default()
        })
    });
    let edits = ["lsp.goto_definition", "lsp.rename", "lsp.format_document"];
    assert_eq!(listed(&mut app), [&edits[..], &clipboard[..]].concat());

    app.world_mut()
        .get_mut::<bevy_code_editor::settings::Misc>(editor)
        .unwrap()
        .read_only = true;
    assert_eq!(listed(&mut app), ["lsp.goto_definition", "editor.copy"]);
    // What a server that stopped leaves its editors with.
    set(&mut app, Caps::clear);
    assert_eq!(listed(&mut app), ["editor.copy"]);
}

/// Any press on the text closes the hover: a right-click opens the context
/// menu where the hover was (it stayed open over the menu).
#[test]
fn a_right_click_closes_the_hover() {
    use bevy::picking::backend::HitData;
    use bevy::picking::events::{Pointer, PointerPress};
    use bevy::picking::pointer::{Location, PointerButton, PointerId};
    use bevy_code_editor_lsp::lsp_ui::LspHoverPopup;
    use bevy_lsp::HoverContent;

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "fn main() {}", None);
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(
            HoverContent {
                content: "fn main()".into(),
                kind: lsp_types::MarkupKind::PlainText,
                range: None,
            }
            .into(),
        );
    let target = bevy::window::WindowRef::Primary
        .normalize(Some(Entity::PLACEHOLDER))
        .unwrap();
    app.world_mut().trigger(PointerPress {
        entity: editor,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Secondary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        count: 1,
    });
    app.world_mut().flush();
    assert!(!app
        .world()
        .get::<LspHoverPopup>(editor)
        .unwrap()
        .is_visible());
}

/// A hover on its way when the context menu opens (waiting out its delay, or
/// for the server's answer) doesn't come up beside it.
#[test]
fn an_open_context_menu_keeps_the_hover_away() {
    use bevy_code_editor::context_menu::OpenContextMenu;
    use bevy_code_editor_lsp::commands::RequestHover;
    use bevy_code_editor_lsp::lsp_ui::{HoverLifecycle, LspDebounceTimers, LspHoverPopup};
    use bevy_lsp::{HoverContent, LspHoverResponse};

    let mut app = make_editor_lsp_app();
    let (_, editor, _) = attach_editor_with_encoding(&mut app, "fn main() {}", None);
    let id = app
        .world_mut()
        .get_mut::<HoverLifecycle>(editor)
        .unwrap()
        .new_request();
    app.world_mut().trigger(RequestHover {
        entity: editor,
        char_index: 4,
    });
    let waiting = |app: &App| {
        let timers = app.world().get::<LspDebounceTimers>(editor).unwrap();
        timers.hover.is_some()
    };
    assert!(waiting(&app));

    app.world_mut().trigger(OpenContextMenu { entity: editor });
    app.update();
    assert!(!waiting(&app));
    app.world_mut().trigger(LspHoverResponse {
        entity: editor,
        id,
        hover: Some(HoverContent {
            content: "fn main()".into(),
            kind: lsp_types::MarkupKind::PlainText,
            range: None,
        }),
    });
    assert!(!app
        .world()
        .get::<LspHoverPopup>(editor)
        .unwrap()
        .is_visible());
}
