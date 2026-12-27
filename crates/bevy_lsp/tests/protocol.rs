#![cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy_app::App;
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_lsp::test_support::FakeLanguageServer;
use bevy_lsp::{
    HoverContent, LspAttachedDocuments, LspClient, LspConfigurationRequested,
    LspDiagnosticsUpdated, LspDocument, LspDocumentOf, LspDocumentVersion, LspHoverResponse,
    LspMethod, LspOutbound, LspPlugin, LspProtocolError, LspRequest, LspRequestFailed,
    LspRequestId, LspRequestOrigins, LspServerCapabilities, LspServerCrashed, LspServerInitFailed,
    LspServerInitialized, LspServerShutdown,
};
use lsp_types::notification::{
    Cancel, DidChangeTextDocument, DidOpenTextDocument, Exit, Notification, PublishDiagnostics,
};
use lsp_types::request::{
    GotoDefinition, HoverRequest, Initialize, Shutdown, WorkspaceConfiguration,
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
    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
    let ready = run_until(app, Duration::from_secs(5), |app| {
        app.world()
            .get::<LspClient>(service)
            .is_some_and(|c| c.is_ready())
    });
    assert!(ready, "LspClient never became ready");
}

#[test]
fn shutdown_sends_shutdown_before_exit_and_emits_event() {
    #[derive(Resource, Default)]
    struct Acked(bool);

    let mut app = setup_app();
    app.init_resource::<Acked>();
    app.add_observer(
        |_trigger: On<LspServerShutdown>, mut acked: ResMut<Acked>| {
            acked.0 = true;
        },
    );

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

    while fake.try_recv_notification().is_some() {}

    app.world_mut()
        .get_mut::<LspClient>(service)
        .unwrap()
        .shutdown();

    let got_ack = run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<Acked>().0
    });
    assert!(got_ack, "LspServerShutdown never fired");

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
fn initialize_failure_emits_init_failed_and_allows_retry() {
    #[derive(Resource, Default)]
    struct InitEvents {
        failed: Option<LspProtocolError>,
        ready: bool,
    }

    let mut app = setup_app();
    app.init_resource::<InitEvents>();
    app.add_observer(
        |trigger: On<LspServerInitFailed>, mut out: ResMut<InitEvents>| {
            out.failed = Some(trigger.event().error.clone());
        },
    );
    app.add_observer(
        |_trigger: On<LspServerInitialized>, mut out: ResMut<InitEvents>| {
            out.ready = true;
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
    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::DidOpen {
            uri,
            language_id: "rust".into(),
            version: LspDocumentVersion::INITIAL,
            text: "fn main() {}".into(),
        },
    ));

    let failed = run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<InitEvents>().failed.is_some()
    });
    assert!(failed, "LspServerInitFailed never fired");
    assert!(fake
        .try_recv_notification()
        .is_none_or(|n| n.method != DidOpenTextDocument::METHOD));

    // Retry initialize now that the handler succeeds; shared `connect_pid` lets retry proceed.
    fake.set_request_handler::<Initialize, _, _>(|_| async move {
        Ok(lsp_types::InitializeResult {
            capabilities: LspServerCaps::default(),
            server_info: None,
        })
    });
    init_service(&mut app, service);
    assert!(app.world().resource::<InitEvents>().ready);
}

#[test]
fn empty_hover_and_error_responses_route_to_origin_and_clear_tracking() {
    #[derive(Resource, Default)]
    struct Seen {
        hovers: Vec<(Entity, LspRequestId, Option<HoverContent>)>,
        failures: Vec<(Entity, LspRequestId, LspMethod)>,
    }

    let mut app = setup_app();
    app.init_resource::<Seen>();
    app.add_observer(|trigger: On<LspHoverResponse>, mut seen: ResMut<Seen>| {
        let ev = trigger.event();
        seen.hovers.push((ev.entity, ev.id, ev.hover.clone()));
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
            LspDocumentOf(service),
        ))
        .id();
    init_service(&mut app, service);

    let hover_id = LspRequestId::next();
    let def_id = LspRequestId::next();

    app.world_mut().write_message(LspRequest::routed(
        editor,
        Some(&LspDocumentOf(service)),
        LspOutbound::Hover {
            uri: uri.clone(),
            position: Position::new(0, 0),
            id: hover_id,
        },
    ));
    app.world_mut().write_message(LspRequest::routed(
        editor,
        Some(&LspDocumentOf(service)),
        LspOutbound::GotoDefinition {
            uri,
            position: Position::new(0, 0),
            id: def_id,
        },
    ));

    let done = run_until(&mut app, Duration::from_secs(5), |app| {
        let seen = app.world().resource::<Seen>();
        seen.hovers.len() == 1 && seen.failures.len() == 1
    });
    assert!(done, "expected empty hover and request failure events");

    let seen = app.world().resource::<Seen>();
    assert_eq!(seen.hovers, vec![(editor, hover_id, None)]);
    assert_eq!(
        seen.failures,
        vec![(editor, def_id, LspMethod::GotoDefinition)]
    );

    let mut origins = app
        .world_mut()
        .get_mut::<LspRequestOrigins>(service)
        .unwrap();
    assert_eq!(origins.resolve(hover_id), None);
    assert_eq!(origins.resolve(def_id), None);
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
            LspDocumentOf(service),
        ))
        .id();
    init_service(&mut app, service);

    let hover_id = LspRequestId::next();
    app.world_mut().write_message(LspRequest::routed(
        editor,
        Some(&LspDocumentOf(service)),
        LspOutbound::Hover {
            uri,
            position: Position::new(0, 0),
            id: hover_id,
        },
    ));
    app.update();

    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::CancelRequest { id: hover_id },
    ));
    app.update();

    let mut origins = app
        .world_mut()
        .get_mut::<LspRequestOrigins>(service)
        .unwrap();
    assert_eq!(origins.resolve(hover_id), None);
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
            LspDocumentOf(service),
        ))
        .id();
    let doc_b = app
        .world_mut()
        .spawn((LspDocument::new(uri_b, "rust"), LspDocumentOf(service)))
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
        .get::<LspServerCapabilities>(service)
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
        .spawn((LspDocument::new(uri, "rust"), LspDocumentOf(service)))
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
    app.add_observer(|_t: On<LspServerShutdown>, mut s: ResMut<State>| {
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

    app.world_mut()
        .write_message(LspRequest::direct(service, LspOutbound::Shutdown));
    assert!(run_until(&mut app, Duration::from_secs(5), |app| {
        app.world().resource::<State>().acks == 1
    }));
    let caps = app.world().get::<bevy_lsp::LspServerCapabilities>(service);
    assert!(caps.unwrap().get().is_none(), "it can do nothing now");

    app.world_mut()
        .write_message(LspRequest::direct(service, LspOutbound::Exit));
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
            LspDocumentOf(service),
        ))
        .id();

    let id = LspRequestId::next();
    app.world_mut().write_message(LspRequest::routed(
        editor,
        Some(&LspDocumentOf(service)),
        LspOutbound::Hover {
            uri,
            position: Position::new(0, 0),
            id,
        },
    ));
    app.update();

    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::CancelRequest { id },
    ));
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
    assert_eq!(origins.resolve(id), None);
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
    app.world_mut().write_message(LspRequest::direct(
        service,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/test").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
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
            lsp_w.write(LspRequest::direct(
                ev.entity,
                LspOutbound::RespondConfiguration {
                    request_id: ev.request_id,
                    items: vec![serde_json::json!({"tabSize": 4})],
                },
            ));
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

/// A server that prints why it can't run and exits (a rustup proxy for a
/// toolchain without rust-analyzer does) is reported with that line: the
/// crash said only "exited unexpectedly", and the line went to the debug
/// log.
#[cfg(unix)]
#[test]
fn a_crash_carries_the_servers_last_stderr_lines() {
    #[derive(Resource, Default)]
    struct Crashes(Vec<Vec<String>>);
    let mut app = setup_app();
    app.init_resource::<Crashes>();
    app.add_observer(|crash: On<LspServerCrashed>, mut seen: ResMut<Crashes>| {
        seen.0.push(crash.stderr.clone());
    });
    let mut client = LspClient::new();
    client.start(
        "sh",
        &[
            "-c",
            "echo starting >&2; echo \"error: Unknown binary 'rust-analyzer'\" >&2; exit 1",
        ],
    );
    app.world_mut().spawn(client);
    let crashed = run_until(&mut app, Duration::from_secs(10), |app| {
        !app.world().resource::<Crashes>().0.is_empty()
    });
    assert!(crashed, "no crash reported");
    assert_eq!(
        app.world().resource::<Crashes>().0,
        [vec![
            "starting".to_string(),
            "error: Unknown binary 'rust-analyzer'".to_string()
        ]]
    );
}

/// A line on stderr that lands after the server's exit status (here, from
/// a child that outlives it, as a launcher's can) still reaches the crash.
#[test]
fn a_crash_waits_for_the_rest_of_stderr() {
    #[derive(Resource, Default)]
    struct Crashes(Vec<Vec<String>>);
    let mut app = setup_app();
    app.init_resource::<Crashes>();
    app.add_observer(|crash: On<LspServerCrashed>, mut seen: ResMut<Crashes>| {
        seen.0.push(crash.stderr.clone());
    });
    let mut client = LspClient::new();
    client.start(
        "sh",
        &[
            "-c",
            "(sleep 0.2; echo 'error: late' >&2) </dev/null >/dev/null & exit 1",
        ],
    );
    app.world_mut().spawn(client);
    let crashed = run_until(&mut app, Duration::from_secs(10), |app| {
        !app.world().resource::<Crashes>().0.is_empty()
    });
    assert!(crashed, "no crash reported");
    assert_eq!(
        app.world().resource::<Crashes>().0,
        [vec!["error: late".to_string()]]
    );
}
