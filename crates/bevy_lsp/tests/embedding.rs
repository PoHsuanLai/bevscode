//! Embedding harness (design D2): a host adds `LspPlugin` to a headless app
//! before its prerequisite, builds the app the way `App::run` does, and
//! talks to two servers at once. The crate must add no plugin itself and
//! keep every server's traffic on its own client entity.

#![cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]

use std::time::{Duration, Instant};

use bevy_app::{App, TaskPoolPlugin};
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_lsp::test_support::FakeLanguageServer;
use bevy_lsp::{LspClient, LspDiagnosticsUpdated, LspOutbound, LspPlugin, LspRequest};
use lsp_types::notification::PublishDiagnostics;
use lsp_types::{
    ClientCapabilities, Diagnostic, PublishDiagnosticsParams, ServerCapabilities, Url,
};

/// `LspPlugin` first, then its prerequisite, then `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(LspPlugin);
    app.add_plugins(TaskPoolPlugin::default());
    app.finish();
    app.cleanup();
    app
}

fn update_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn start_server(app: &mut App) -> (Entity, FakeLanguageServer) {
    let (transport, fake) = FakeLanguageServer::new(ServerCapabilities::default());
    let mut client = LspClient::new();
    client.start_with(transport);
    let entity = app.world_mut().spawn(client).id();
    app.world_mut().write_message(LspRequest::direct(
        entity,
        LspOutbound::Initialize {
            root_uri: Url::parse("file:///tmp/embedding").unwrap(),
            capabilities: Box::new(ClientCapabilities::default()),
        },
    ));
    (entity, fake)
}

fn is_ready(app: &App, client: Entity) -> bool {
    app.world()
        .get::<LspClient>(client)
        .is_some_and(LspClient::is_ready)
}

fn publish(fake: &FakeLanguageServer, uri: &Url, message: &str) {
    fake.notify::<PublishDiagnostics>(PublishDiagnosticsParams {
        uri: uri.clone(),
        diagnostics: vec![Diagnostic {
            message: message.into(),
            ..Default::default()
        }],
        version: None,
    });
}

#[test]
fn two_servers_keep_their_traffic_apart() {
    let mut app = host_app();
    let (a, fake_a) = start_server(&mut app);
    let (b, fake_b) = start_server(&mut app);
    update_until(&mut app, "both servers ready", |app| {
        is_ready(app, a) && is_ready(app, b)
    });

    let uri = Url::parse("file:///tmp/embedding/main.rs").unwrap();
    publish(&fake_a, &uri, "from a");
    publish(&fake_b, &uri, "from b");

    let mut seen: Vec<(Entity, String)> = Vec::new();
    let mut cursor = app
        .world()
        .resource::<Messages<LspDiagnosticsUpdated>>()
        .get_cursor();
    update_until(&mut app, "both servers' diagnostics", |app| {
        let messages = app.world().resource::<Messages<LspDiagnosticsUpdated>>();
        for m in cursor.read(messages) {
            for d in &m.diagnostics {
                seen.push((m.entity, d.message.clone()));
            }
        }
        [a, b].iter().all(|c| seen.iter().any(|(e, _)| e == c))
    });
    seen.sort_by_key(|(_, m)| m.clone());
    seen.dedup();
    assert_eq!(seen, vec![(a, "from a".into()), (b, "from b".into())]);
}

#[test]
fn shutting_one_server_down_leaves_the_other_running() {
    let mut app = host_app();
    let (a, _fake_a) = start_server(&mut app);
    let (b, _fake_b) = start_server(&mut app);
    update_until(&mut app, "both servers ready", |app| {
        is_ready(app, a) && is_ready(app, b)
    });

    app.world_mut().get_mut::<LspClient>(a).unwrap().shutdown();
    update_until(&mut app, "server a to stop", |app| !is_ready(app, a));
    for _ in 0..10 {
        app.update();
    }
    assert!(is_ready(&app, b));
}
