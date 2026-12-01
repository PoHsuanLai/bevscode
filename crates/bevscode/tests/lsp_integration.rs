//! Integration tests for the `bevy_lsp` → `bevscode` LSP pipeline.
//!
//! These tests pair a [`bevy_lsp::test_support::FakeLanguageServer`] with a
//! headless Bevy `App` that runs `LspPlugin` plus a minimal slice of the
//! bevscode editor systems. Each test issues an LSP request via the standard
//! [`bevy_lsp::LspRequest`] event channel, drives the app for a bounded
//! number of frames with [`LspTestContext::run_until_parked`], then asserts
//! on per-entity components and outbound messages.
//!
//! Why this shape: every system involved (`dispatch_lsp_requests`,
//! `drain_lsp_responses`, `on_lsp_completion`, etc.) runs in the same
//! schedule order production uses. If a regression hits anywhere along that
//! chain, the corresponding test fires.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimePlugin;
use bevy_lsp::messages::{LspMessage, LspRequest};
use bevy_lsp::test_support::FakeLanguageServer;
use bevy_lsp::{LspClient, LspPlugin};
use lsp_types::notification::Notification;
use lsp_types::{ClientCapabilities, ServerCapabilities, Url};

/// Headless Bevy `App` + a single LSP entity + the fake server it talks to.
/// The fake handler API mirrors zed's `FakeLanguageServer` — register typed
/// callbacks per LSP request method, observe client notifications via
/// `fake.try_recv_notification()`.
pub struct LspTestContext {
    pub app: App,
    pub editor: Entity,
    pub fake: FakeLanguageServer,
    pub uri: Url,
}

impl LspTestContext {
    /// Build a context wired through the public `bevy_lsp` API. `LspPlugin`
    /// gives us the message types and the per-frame drain system; we attach
    /// a single editor entity carrying a `LspClient` that's started against
    /// the fake transport.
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

    /// Convenience: kick off `initialize` and pump frames until the server
    /// capabilities have propagated. Returns once `LspClient::is_ready()`.
    pub fn initialize(&mut self) {
        self.app.world_mut().write_message(LspRequest {
            entity: self.editor,
            origin: None,
            msg: LspMessage::Initialize {
                root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
                capabilities: Box::new(ClientCapabilities::default()),
            },
        });
        let ready = self.run_until(Duration::from_secs(5), |app, editor| {
            app.world()
                .get::<LspClient>(editor)
                .map(|c| c.is_ready())
                .unwrap_or(false)
        });
        assert!(ready, "fake server never returned initialize");
    }

    /// Pump `app.update()` until `predicate(&app, editor)` returns true, or
    /// the deadline passes. Yields between frames so smol-pool worker
    /// threads can drive in-flight LSP traffic.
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

    /// Bounded heuristic for "all LSP traffic has settled." Stops once two
    /// consecutive frames see no new client→server notifications and no new
    /// frame counter changes. Caps at 100 frames so a stalled handler
    /// surfaces as a test panic, not an infinite hang.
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

// ─── Tests ──────────────────────────────────────────────────────────────

/// Sanity: the fake's `initialize` response lands on the editor's
/// `LspClient`. If this fails, the whole harness is broken.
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

/// Client → server: a `DidOpen` notification flowing through
/// `dispatch_lsp_requests` should land on the fake's notification queue.
#[test]
fn client_didopen_reaches_server() {
    let mut ctx = LspTestContext::new(ServerCapabilities::default());
    ctx.initialize();

    let uri = ctx.uri.clone();
    ctx.app.world_mut().write_message(LspRequest {
        entity: ctx.editor,
        origin: None,
        msg: LspMessage::DidOpen {
            uri: uri.clone(),
            language_id: "rust".into(),
            version: 1,
            text: "fn main() {}".into(),
        },
    });
    ctx.run_until_parked();

    // The handshake itself sends an `initialized` notification; consume any
    // queued notifications and assert that `textDocument/didOpen` appears.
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

/// Server → client: a `publishDiagnostics` notification from the fake
/// should reach the client and emit an `LspDiagnosticsUpdated` message.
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

/// Pre-init queue: a notification sent BEFORE `initialize` completes should
/// be buffered, then drained once the handshake finishes — the fake should
/// see exactly one `didOpen` after both messages are written in this order.
#[test]
fn pre_init_didopen_drains_after_initialize() {
    let mut ctx = LspTestContext::new(ServerCapabilities::default());

    // Write Initialize *and* DidOpen before any frame runs. The plugin will
    // process them in order: Initialize starts the handshake, DidOpen lands
    // in `LspClient::pre_init_queue` until `LspServerInitialized` arrives.
    ctx.app.world_mut().write_message(LspRequest {
        entity: ctx.editor,
        origin: None,
        msg: LspMessage::Initialize {
            root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    });
    let uri = ctx.uri.clone();
    ctx.app.world_mut().write_message(LspRequest {
        entity: ctx.editor,
        origin: None,
        msg: LspMessage::DidOpen {
            uri: uri.clone(),
            language_id: "rust".into(),
            version: 1,
            text: "fn main() {}".into(),
        },
    });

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

/// Completion roundtrip: client sends `textDocument/completion`, fake
/// handler returns a single item, the response surfaces as an
/// `LspCompletionResponse` `EntityEvent` targeted at the editor entity.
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
    ctx.app.world_mut().write_message(LspRequest {
        entity: ctx.editor,
        origin: None,
        msg: LspMessage::Completion {
            uri: uri.clone(),
            position: Position {
                line: 0,
                character: 0,
            },
            id: 1,
        },
    });

    let saw_completion = ctx.run_until(Duration::from_secs(5), |app, editor| {
        app.world().resource::<SeenCompletion>().0.contains(&editor)
    });
    assert!(saw_completion, "LspCompletionResponse never emitted");
}

/// Simulated server crash: tripping the fake's exit signal should surface
/// as an `LspServerCrashed` `EntityEvent` targeted at the editor entity.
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

// ─── Full bevscode::plugin::LspPlugin + CodeEditor Pipeline Tests ──────────

fn make_editor_lsp_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
    app.add_plugins(TimePlugin);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::input_focus::InputFocusPlugin);
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin::without_typing_observer());
    app.add_plugins(bevscode::plugin::CodeEditorPlugin);
    app.add_plugins(bevscode::plugin::LspPlugin);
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

/// Regression guard: a focused CodeEditor without `attach_lsp` must still accept
/// typing even when `bevscode::plugin::LspPlugin` is enabled.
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

/// Full separated-service wiring: `attach_lsp` populates editor LSP state
/// components, `sync_capabilities_from_service` copies capabilities, and
/// `RequestCompletionRequested` / `RenameSymbolRequested` route through
/// `LspServiceRef` back to the editor's popups with unique request IDs.
#[test]
fn attach_lsp_wires_service_routing_and_unique_request_ids() {
    use bevscode::lsp_ui::{attach_lsp, LspCompletionPopup, LspRenamePopup};
    use bevy_lsp::ServerCapabilities as BevyLspCaps;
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
        world.write_message(LspRequest {
            entity: service,
            origin: None,
            msg: LspMessage::Initialize {
                root_uri: Url::parse("file:///tmp/lsp_integration").unwrap(),
                capabilities: Box::new(ClientCapabilities::default()),
            },
        });
    });
    // Use `attach_lsp` directly inside an exclusive world command.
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
        "On<Add, LspServiceRef> observer must insert LSP UI state components"
    );
    assert!(
        app.world()
            .get::<BevyLspCaps>(editor)
            .is_some_and(|c| c.supports_prepare_rename()),
        "sync_capabilities_from_service must copy capabilities onto editor"
    );

    // Trigger completion via editor action message.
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

    // Trigger prepareRename via editor action message.
    app.world_mut()
        .write_message(bevscode::input::action_events::RenameSymbolRequested);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if app
            .world()
            .get::<LspRenamePopup>(editor)
            .is_some_and(|r| r.visible)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(*seen_prepare.lock().unwrap() >= 1);
    assert!(app.world().get::<LspRenamePopup>(editor).unwrap().visible);
}

/// `on_lsp_request_failed` must clear in-flight highlights, cached inlay
/// hints, and fail active popup lifecycles for the matching request id.
#[test]
fn lsp_request_failed_clears_inflight_popup_and_highlight_state() {
    use bevscode::lsp_ui::{HoverLifecycle, LspDocumentHighlights, LspInlayHints};
    use bevy_lsp::{LspRequestFailed, LspServiceRef};

    let mut app = make_editor_lsp_app();
    let service = app.world_mut().spawn(LspClient::new()).id();
    let editor = spawn_focused_code_editor(&mut app, "fn main() {}");
    app.world_mut()
        .entity_mut(editor)
        .insert(LspServiceRef(service));
    app.update();

    let hover_id = {
        let mut entity = app.world_mut().entity_mut(editor);
        entity
            .get_mut::<LspDocumentHighlights>()
            .unwrap()
            .in_flight_position = Some(3);
        let mut hints = entity.get_mut::<LspInlayHints>().unwrap();
        hints.cached_range = Some(lsp_types::Range::default());
        hints.needs_refresh = false;
        entity.get_mut::<HoverLifecycle>().unwrap().new_request()
    };

    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: hover_id,
        method: "textDocument/hover",
        code: Some(-32603),
        message: "hover failed".into(),
    });
    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: 2,
        method: "textDocument/documentHighlight",
        code: Some(-32603),
        message: "highlight failed".into(),
    });
    app.world_mut().trigger(LspRequestFailed {
        entity: editor,
        id: 3,
        method: "textDocument/inlayHint",
        code: Some(-32603),
        message: "inlay failed".into(),
    });

    let entity = app.world().entity(editor);
    assert_eq!(
        entity.get::<HoverLifecycle>().unwrap().last_accepted_id,
        entity.get::<HoverLifecycle>().unwrap().request_id
    );
    assert_eq!(
        entity
            .get::<LspDocumentHighlights>()
            .unwrap()
            .in_flight_position,
        None
    );
    let hints = entity.get::<LspInlayHints>().unwrap();
    assert_eq!(hints.cached_range, None);
    assert!(hints.needs_refresh);
}

/// Non-BMP (emoji) UTF-16 LSP positions for goto-definition and text edits
/// must map through `lsp_position_to_rope_char` cleanly.
#[test]
fn utf16_emoji_edit_and_goto_definition_land_at_exact_rope_char() {
    use bevy_lsp::{LspDefinitionResponse, LspDocument, LspFormatResponse, LspServiceRef};
    use lsp_types::{Location, Position, Range, TextEdit};

    let mut app = make_editor_lsp_app();
    let initial = "let 😀 = 1;\nfoo();";
    let service = app.world_mut().spawn(LspClient::new()).id();
    let editor = spawn_focused_code_editor(&mut app, initial);
    let uri = Url::parse("file:///tmp/lsp_integration/emoji.rs").unwrap();
    app.world_mut().entity_mut(editor).insert((
        LspDocument::new(uri.clone(), "rust"),
        LspServiceRef(service),
    ));
    app.update();

    // `"let 😀"` = 4 ASCII chars + 1 surrogate-pair emoji (2 UTF-16 code units).
    // UTF-16 character 6 points right after `😀` -> rope char index 5.
    app.world_mut().trigger(LspDefinitionResponse {
        entity: editor,
        id: 1,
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

    // `"let 😀 = 1;"` -> `'1'` is at UTF-16 column 9..10 (rope char 8..9).
    app.world_mut().trigger(LspFormatResponse {
        entity: editor,
        id: 2,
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
