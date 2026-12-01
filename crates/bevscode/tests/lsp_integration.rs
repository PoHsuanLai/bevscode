//! Integration tests for the `bevy_lsp` → `bevscode` LSP pipeline.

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

    ctx.run_until_parked();

    let mut methods = Vec::new();
    while let Some(n) = ctx.fake.try_recv_notification() {
        methods.push(n.method);
    }
    assert!(
        methods
            .iter()
            .any(|m| m == lsp_types::notification::DidOpenTextDocument::METHOD),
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
}

// ─── Full EditorLspPlugin + CodeEditor Pipeline Tests ───────────────────────

fn make_editor_lsp_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
    app.add_plugins(TimePlugin);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::input_focus::InputFocusPlugin);
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin::without_typing_observer());
    app.add_plugins(bevscode::plugin::CodeEditorPlugin);
    app.add_plugins(bevscode::plugin::EditorLspPlugin);
    app.world_mut()
        .spawn((bevy::window::Window::default(), bevy::window::PrimaryWindow));
    app
}

fn spawn_focused_code_editor(app: &mut App, text: &str) -> Entity {
    let editor = app
        .world_mut()
        .spawn((
            bevscode::prelude::CodeEditor,
            bevscode::types::CursorState::default(),
            bevscode::types::SelectionState::default(),
            bevscode::types::GotoLineState::default(),
            bevscode::settings::Misc::default(),
            bevscode::settings::AutoEdit::default(),
            bevscode::settings::Indentation::default(),
            bevscode::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                bevy_instanced_text_editor::RopeBuffer::new(text),
            ),
        ))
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

    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key,
        state: ButtonState::Pressed,
        text: None,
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
        .get::<bevscode::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(editor)
        .unwrap()
        .rope()
        .to_string();
    assert_eq!(text, "a");
}

#[test]
fn attach_lsp_wires_service_routing_and_unique_request_ids() {
    use bevscode::lsp_ui::{attach_lsp, LspCompletionPopup, LspRenamePopup};
    use bevy_lsp::LspServerCapabilities as BevyLspCaps;
    use lsp_types::request::{Completion, PrepareRenameRequest};
    use lsp_types::{
        CompletionItem, CompletionOptions, CompletionResponse, PrepareRenameResponse, Range,
    };
    use std::sync::{Arc, Mutex};

    let mut app = make_editor_lsp_app();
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
        app.world().get::<LspCompletionPopup>(editor).is_some(),
        "On<Add, LspDocumentOf> observer must insert LSP UI state components"
    );
    assert!(
        app.world()
            .get::<BevyLspCaps>(editor)
            .is_some_and(|c| c.supports_prepare_rename()),
        "sync_capabilities_from_service must copy capabilities onto editor"
    );

    app.world_mut()
        .write_message(bevscode::input::action_events::RequestCompletionRequested);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .get::<LspCompletionPopup>(editor)
            .is_some_and(|p| p.items.iter().any(|i| i.label == "demo_fn"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.world()
            .get::<LspCompletionPopup>(editor)
            .is_some_and(|p| p.items.iter().any(|i| i.label == "demo_fn")),
        "Completion response should route back to the editor popup"
    );

    app.world_mut()
        .write_message(bevscode::input::action_events::RenameSymbolRequested);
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
}

/// `on_lsp_request_failed` must hide visible popups, clear in-flight highlights/inlays,
/// and fail active popup lifecycles for the matching request id.
#[test]
fn lsp_request_failed_clears_inflight_popup_and_highlight_state() {
    use bevscode::lsp_ui::state::InlayHintsCache;
    use bevscode::lsp_ui::{HoverLifecycle, LspDocumentHighlights, LspHoverPopup, LspInlayHints};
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
    assert!(hints.needs_refresh);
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
            .get::<bevscode::types::CursorState>(editor)
            .unwrap()
            .cursor_pos,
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
        .get::<bevscode::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(editor)
        .unwrap()
        .rope()
        .to_string();
    assert_eq!(updated, "let 😀 = 42;\nfoo();");
}

#[test]
fn diagnostics_are_scoped_per_editor_with_same_uri() {
    use bevscode::lsp_ui::DiagnosticMarker;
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

    let markers: Vec<(Entity, String)> = app
        .world_mut()
        .query::<&DiagnosticMarker>()
        .iter(app.world())
        .map(|m| (m.editor, m.message.clone()))
        .collect();
    assert_eq!(markers.len(), 2);
    assert!(markers.contains(&(editor_a, "diag for a".into())));
    assert!(markers.contains(&(editor_b, "diag for b".into())));
}
