#![cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy_app::App;
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_lsp::test_support::FakeLanguageServer;
use bevy_lsp::{
    LspAttachedDocuments, LspClient, LspConfigurationRequested, LspDiagnosticsUpdated, LspDocument,
    LspHoverResponse, LspMessage, LspPlugin, LspRequest, LspRequestFailed, LspRequestOrigins,
    LspServerCrashed, LspServerInitFailed, LspServerInitialized, LspServiceRef, LspShutdownAck,
    ServerCapabilities,
};
use lsp_types::notification::{
    Cancel, DidChangeTextDocument, DidOpenTextDocument, Exit, Notification, PublishDiagnostics,
};
use lsp_types::request::{
    GotoDefinition, HoverRequest, Initialize, Request, Shutdown, WorkspaceConfiguration,
};
use lsp_types::{
    ClientCapabilities, ConfigurationItem, ConfigurationParams, Position, PublishDiagnosticsParams,
    Range, ServerCapabilities as LspServerCaps, TextDocumentContentChangeEvent, Url,
};

fn setup_app() -> App {
    let mut app = App::new();
    app.add_plugins((bevy_app::TaskPoolPlugin::default(), LspPlugin));
    app
}

fn run_until(app: &mut App, timeout: Duration, mut pred: impl FnMut(&App) -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        app.update();
        if pred(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn init_service(app: &mut App, service: Entity) {
    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    });
    let ready = run_until(app, Duration::from_secs(5), |app| {
        app.world()
            .get::<LspClient>(service)
            .is_some_and(|c| c.is_ready())
    });
    assert!(ready, "LspClient never became ready");
}

#[test]
fn shutdown_sends_shutdown_before_exit_and_emits_ack() {
    #[derive(Resource, Default)]
    struct Acked(bool);

    let mut app = setup_app();
    app.init_resource::<Acked>();
    app.add_observer(|_trigger: On<LspShutdownAck>, mut acked: ResMut<Acked>| {
        acked.0 = true;
    });

    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    let order: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let order_clone = order.clone();
    fake.set_request_handler::<Shutdown, _, _>(move |_| {
        let order = order_clone.clone();
        async move {
            order.lock().unwrap().push("shutdown");
            Ok(())
        }
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    init_service(&mut app, service);

    // Drain any prior notifications (like `initialized`).
    while fake.try_recv_notification().is_some() {}

    app.world_mut()
        .get_mut::<LspClient>(service)
        .unwrap()
        .shutdown();

    let got_ack = run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<Acked>().0
    });
    assert!(got_ack, "LspShutdownAck never fired");

    let got_exit = run_until(&mut app, Duration::from_secs(5), |_| {
        while let Some(n) = fake.try_recv_notification() {
            if n.method == lsp_types::notification::Exit::METHOD {
                order.lock().unwrap().push("exit");
                return true;
            }
        }
        false
    });
    assert!(got_exit, "exit notification never reached server");
    assert_eq!(*order.lock().unwrap(), vec!["shutdown", "exit"]);
}

#[test]
fn initialize_failure_emits_init_failed_and_clears_pre_init_queue() {
    #[derive(Resource, Default)]
    struct InitFailedMsg(Option<String>);

    let mut app = setup_app();
    app.init_resource::<InitFailedMsg>();
    app.add_observer(
        |trigger: On<LspServerInitFailed>, mut out: ResMut<InitFailedMsg>| {
            out.0 = Some(trigger.event().message.clone());
        },
    );

    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    fake.set_request_handler::<Initialize, _, _>(|_| async move {
        Err(async_lsp::ResponseError::new(
            async_lsp::ErrorCode::INTERNAL_ERROR,
            "init rejected",
        ))
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();

    let uri = Url::parse("file:///tmp/test/main.rs").unwrap();
    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    });
    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::DidOpen {
            uri,
            language_id: "rust".into(),
            version: 1,
            text: "fn main() {}".into(),
        },
    });

    let failed = run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<InitFailedMsg>().0.is_some()
    });
    assert!(failed, "LspServerInitFailed never fired");
    assert!(fake
        .try_recv_notification()
        .is_none_or(|n| n.method != DidOpenTextDocument::METHOD));
}

#[test]
fn initialize_can_be_retried_after_failure() {
    #[derive(Resource, Default)]
    struct FailCount(usize);

    let mut app = setup_app();
    app.init_resource::<FailCount>();
    app.add_observer(|_: On<LspServerInitFailed>, mut n: ResMut<FailCount>| n.0 += 1);

    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_h = calls.clone();
    fake.set_request_handler::<Initialize, _, _>(move |_| {
        let first = calls_h.fetch_add(1, Ordering::SeqCst) == 0;
        async move {
            if first {
                Err(async_lsp::ResponseError::new(
                    async_lsp::ErrorCode::INTERNAL_ERROR,
                    "init rejected",
                ))
            } else {
                Ok(lsp_types::InitializeResult::default())
            }
        }
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();

    let send_init = |app: &mut App| {
        app.world_mut().write_message(LspRequest {
            entity: service,
            origin: None,
            msg: LspMessage::Initialize {
                root_uri: Url::parse("file:///tmp/test").unwrap(),
                capabilities: Box::new(ClientCapabilities::default()),
            },
        });
    };

    send_init(&mut app);
    assert!(
        run_until(&mut app, Duration::from_secs(5), |app| {
            app.world().resource::<FailCount>().0 == 1
        }),
        "first initialize should fail"
    );

    send_init(&mut app);
    assert!(
        run_until(&mut app, Duration::from_secs(5), |app| {
            app.world()
                .get::<LspClient>(service)
                .is_some_and(|c| c.is_ready())
        }),
        "retried initialize never completed"
    );
}

#[test]
fn empty_hover_and_error_responses_route_to_origin_and_clear_tracking() {
    #[derive(Resource, Default)]
    struct Seen {
        hovers: Vec<(Entity, u64, String)>,
        failures: Vec<(Entity, u64, &'static str)>,
    }

    let mut app = setup_app();
    app.init_resource::<Seen>();
    app.add_observer(|trigger: On<LspHoverResponse>, mut seen: ResMut<Seen>| {
        let ev = trigger.event();
        seen.hovers.push((ev.entity, ev.id, ev.content.clone()));
    });
    app.add_observer(|trigger: On<LspRequestFailed>, mut seen: ResMut<Seen>| {
        let ev = trigger.event();
        seen.failures.push((ev.entity, ev.id, ev.method));
    });

    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    fake.set_request_handler::<HoverRequest, _, _>(|_| async move { Ok(None) });
    fake.set_request_handler::<GotoDefinition, _, _>(|_| async move {
        Err(async_lsp::ResponseError::new(
            async_lsp::ErrorCode::INTERNAL_ERROR,
            "definition failed",
        ))
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    let uri = Url::parse("file:///tmp/test/a.rs").unwrap();
    let editor = app
        .world_mut()
        .spawn((
            LspDocument::new(uri.clone(), "rust"),
            LspServiceRef(service),
        ))
        .id();
    init_service(&mut app, service);

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: Some(editor),
        msg: LspMessage::Hover {
            uri: uri.clone(),
            position: Position::new(0, 0),
            id: 42,
        },
    });
    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: Some(editor),
        msg: LspMessage::GotoDefinition {
            uri,
            position: Position::new(0, 0),
            id: 43,
        },
    });

    let done = run_until(&mut app, Duration::from_secs(5), |app| {
        let seen = app.world().resource::<Seen>();
        seen.hovers.len() == 1 && seen.failures.len() == 1
    });
    assert!(done, "expected empty hover and request failure events");

    let seen = app.world().resource::<Seen>();
    assert_eq!(seen.hovers, vec![(editor, 42, String::new())]);
    assert_eq!(seen.failures, vec![(editor, 43, GotoDefinition::METHOD)]);

    // Origin map must have cleared both IDs.
    let origins = app
        .world_mut()
        .get_mut::<LspRequestOrigins>(service)
        .unwrap();
    let mut origins = origins;
    assert_eq!(origins.resolve(42), None);
    assert_eq!(origins.resolve(43), None);
}

#[test]
fn cancel_request_aborts_inflight_and_clears_origin() {
    #[derive(Resource, Default)]
    struct GotHover(bool);

    let mut app = setup_app();
    app.init_resource::<GotHover>();
    app.add_observer(
        |_trigger: On<LspHoverResponse>, mut got: ResMut<GotHover>| {
            got.0 = true;
        },
    );

    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    fake.set_request_handler::<HoverRequest, _, _>(|_| async move {
        std::future::pending::<()>().await;
        Ok(None)
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    let uri = Url::parse("file:///tmp/test/c.rs").unwrap();
    let editor = app
        .world_mut()
        .spawn((
            LspDocument::new(uri.clone(), "rust"),
            LspServiceRef(service),
        ))
        .id();
    init_service(&mut app, service);

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: Some(editor),
        msg: LspMessage::Hover {
            uri,
            position: Position::new(0, 0),
            id: 99,
        },
    });
    app.update();

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::CancelRequest { id: 99 },
    });
    app.update();

    let mut origins = app
        .world_mut()
        .get_mut::<LspRequestOrigins>(service)
        .unwrap();
    assert_eq!(origins.resolve(99), None);
    assert!(!app.world().resource::<GotHover>().0);
}

#[test]
fn relationship_routes_init_diagnostics_and_clean_despawn() {
    #[derive(Resource, Default)]
    struct Events {
        inits: Vec<Entity>,
        crashes: Vec<Entity>,
    }

    let mut app = setup_app();
    app.init_resource::<Events>();
    app.add_observer(
        |trigger: On<LspServerInitialized>, mut evs: ResMut<Events>| {
            evs.inits.push(trigger.event().entity);
        },
    );
    app.add_observer(|trigger: On<LspServerCrashed>, mut evs: ResMut<Events>| {
        evs.crashes.push(trigger.event().entity);
    });

    let caps = LspServerCaps {
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        ..Default::default()
    };
    let (transport, fake) = FakeLanguageServer::new(caps);
    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();

    let uri_a = Url::parse("file:///tmp/test/a.rs").unwrap();
    let uri_b = Url::parse("file:///tmp/test/b.rs").unwrap();
    let doc_a = app
        .world_mut()
        .spawn((
            LspDocument::new(uri_a.clone(), "rust"),
            LspServiceRef(service),
        ))
        .id();
    let doc_b = app
        .world_mut()
        .spawn((LspDocument::new(uri_b, "rust"), LspServiceRef(service)))
        .id();

    assert_eq!(
        app.world()
            .get::<LspAttachedDocuments>(service)
            .unwrap()
            .len(),
        2
    );

    init_service(&mut app, service);
    assert!(app
        .world()
        .get::<ServerCapabilities>(service)
        .unwrap()
        .supports_hover());

    let evs = app.world().resource::<Events>();
    assert!(evs.inits.contains(&service));
    assert!(evs.inits.contains(&doc_a));
    assert!(evs.inits.contains(&doc_b));

    fake.notify::<PublishDiagnostics>(PublishDiagnosticsParams {
        uri: uri_a.clone(),
        diagnostics: vec![],
        version: Some(1),
    });

    let got_diag = run_until(&mut app, Duration::from_secs(5), |app| {
        let msgs = app.world().resource::<Messages<LspDiagnosticsUpdated>>();
        let mut cursor = msgs.get_cursor();
        cursor
            .read(msgs)
            .any(|m| m.entity == doc_a && m.uri == uri_a)
    });
    assert!(
        got_diag,
        "diagnostics did not route to matching LspDocument"
    );

    // Despawning the service entity triggers on_remove without spurious crashes.
    app.world_mut().despawn(service);
    app.update();
    assert!(app.world().resource::<Events>().crashes.is_empty());
}

#[test]
fn flush_document_changes_dispatches_in_single_frame() {
    let mut app = setup_app();
    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    let uri = Url::parse("file:///tmp/test/sync.rs").unwrap();
    let doc = app
        .world_mut()
        .spawn((LspDocument::new(uri, "rust"), LspServiceRef(service)))
        .id();
    init_service(&mut app, service);

    while fake.try_recv_notification().is_some() {}

    app.world_mut()
        .get_mut::<LspDocument>(doc)
        .unwrap()
        .push_change(TextDocumentContentChangeEvent {
            range: Some(Range::new(Position::new(0, 0), Position::new(0, 0))),
            range_length: None,
            text: "x".into(),
        });

    // Single update runs FlushDocumentChanges -> DispatchRequests in order.
    app.update();

    let saw_did_change = run_until(&mut app, Duration::from_secs(5), |_| {
        while let Some(n) = fake.try_recv_notification() {
            if n.method == DidChangeTextDocument::METHOD {
                return true;
            }
        }
        false
    });
    assert!(saw_did_change, "didChange never arrived");
}

#[test]
fn manual_shutdown_and_exit_does_not_emit_crash() {
    #[derive(Resource, Default)]
    struct State {
        acks: usize,
        crashes: usize,
    }

    let mut app = setup_app();
    app.init_resource::<State>();
    app.add_observer(|_t: On<LspShutdownAck>, mut s: ResMut<State>| {
        s.acks += 1;
    });
    app.add_observer(|_t: On<LspServerCrashed>, mut s: ResMut<State>| {
        s.crashes += 1;
    });

    let (transport, mut fake) = FakeLanguageServer::new(LspServerCaps::default());
    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    init_service(&mut app, service);

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::Shutdown,
    });
    assert!(run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<State>().acks == 1
    }));

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::Exit,
    });
    let saw_exit = run_until(&mut app, Duration::from_secs(5), |_| {
        while let Some(n) = fake.try_recv_notification() {
            if n.method == Exit::METHOD {
                return true;
            }
        }
        false
    });
    assert!(saw_exit, "exit notification never arrived");

    fake.simulate_exit();
    for _ in 0..10 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.world().resource::<State>().crashes, 0);
}

#[test]
fn pre_init_cancel_request_drops_queued_item_without_sending() {
    let mut app = setup_app();
    let (transport, fake) = FakeLanguageServer::new(LspServerCaps {
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        ..Default::default()
    });
    let hover_hits = Arc::new(AtomicUsize::new(0));
    let hover_hits_clone = hover_hits.clone();
    fake.set_request_handler::<HoverRequest, _, _>(move |_| {
        hover_hits_clone.fetch_add(1, Ordering::SeqCst);
        async move { Ok(None) }
    });

    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();
    let uri = Url::parse("file:///tmp/test/pre_cancel.rs").unwrap();
    let editor = app
        .world_mut()
        .spawn((
            LspDocument::new(uri.clone(), "rust"),
            LspServiceRef(service),
        ))
        .id();

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: Some(editor),
        msg: LspMessage::Hover {
            uri,
            position: Position::new(0, 0),
            id: 42,
        },
    });
    app.update();

    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::CancelRequest { id: 42 },
    });
    app.update();

    init_service(&mut app, service);
    for _ in 0..10 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(hover_hits.load(Ordering::SeqCst), 0);
    let mut origins = app
        .world_mut()
        .get_mut::<LspRequestOrigins>(service)
        .unwrap();
    assert_eq!(origins.resolve(42), None);
    while let Some(n) = fake.try_recv_notification() {
        assert_ne!(
            n.method,
            Cancel::METHOD,
            "should not send $/cancelRequest for un-sent item"
        );
    }
}

#[test]
fn double_start_with_and_double_initialize_are_clean() {
    #[derive(Resource, Default)]
    struct Counts {
        inits: usize,
        crashes: usize,
    }

    let mut app = setup_app();
    app.init_resource::<Counts>();
    app.add_observer(|_t: On<LspServerInitialized>, mut c: ResMut<Counts>| {
        c.inits += 1;
    });
    app.add_observer(|_t: On<LspServerCrashed>, mut c: ResMut<Counts>| {
        c.crashes += 1;
    });

    let (transport1, _fake1) = FakeLanguageServer::new(LspServerCaps::default());
    let (transport2, _fake2) = FakeLanguageServer::new(LspServerCaps {
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        ..Default::default()
    });

    let mut client = LspClient::new();
    client.start_with(transport1);
    let service = app.world_mut().spawn(client).id();
    app.update();

    app.world_mut()
        .get_mut::<LspClient>(service)
        .unwrap()
        .start_with(transport2);
    for _ in 0..5 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        app.world().resource::<Counts>().crashes,
        0,
        "replacing transport cleanly must not emit LspServerCrashed"
    );

    init_service(&mut app, service);
    app.world_mut().write_message(LspRequest {
        entity: service,
        origin: None,
        msg: LspMessage::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    });
    for _ in 0..5 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }

    let counts = app.world().resource::<Counts>();
    assert_eq!(counts.inits, 1, "duplicate initialize should be ignored");
    assert_eq!(counts.crashes, 0);
    assert!(app.world().get::<LspClient>(service).unwrap().is_ready());
}

#[test]
fn inbound_workspace_configuration_roundtrips_response() {
    let mut app = setup_app();
    let (transport, fake) = FakeLanguageServer::new(LspServerCaps::default());
    let mut client = LspClient::new();
    client.start_with(transport);
    let service = app.world_mut().spawn(client).id();

    app.add_observer(
        |trigger: On<LspConfigurationRequested>, mut lsp_w: MessageWriter<LspRequest>| {
            let ev = trigger.event();
            lsp_w.write(LspRequest {
                entity: ev.entity,
                origin: None,
                msg: LspMessage::RespondConfiguration {
                    request_id: ev.request_id,
                    items: vec![serde_json::json!({"tabSize": 4})],
                },
            });
        },
    );

    init_service(&mut app, service);

    let reply_rx = fake.send_request::<WorkspaceConfiguration>(ConfigurationParams {
        items: vec![ConfigurationItem {
            scope_uri: None,
            section: Some("editor".into()),
        }],
    });

    let mut response = None;
    assert!(run_until(&mut app, Duration::from_secs(5), |_| {
        if let Ok(res) = reply_rx.try_recv() {
            response = Some(res);
            return true;
        }
        false
    }));
    let values = response
        .unwrap()
        .expect("workspace/configuration response should succeed");
    assert_eq!(values, vec![serde_json::json!({"tabSize": 4})]);
}
