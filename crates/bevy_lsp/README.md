# bevy_lsp

[![crates.io](https://img.shields.io/crates/v/bevy_lsp.svg)](https://crates.io/crates/bevy_lsp)
[![docs.rs](https://docs.rs/bevy_lsp/badge.svg)](https://docs.rs/bevy_lsp)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/PoHsuanLai/bevscode/blob/main/LICENSE-MIT)
[![Bevy](https://img.shields.io/badge/Bevy-0.19-blue)](https://bevyengine.org)

Per-entity Language Server Protocol transport for Bevy. Just the protocol — no popups, no completion filtering, no debouncing, no UI state.

What this crate is for: editors, debugger UIs, hot-reload tooling, AI panels asking an LSP for completions, code-search consumers. Anything that wants to talk JSON-RPC to a language server on native (`stdio`) or `wasm32` (`WebSocket`).

What this crate is **not** for: rendering completion popups, tracking selection state, or fuzzy matching — those live in the consumer.

## Architecture

The protocol layer lives as **per-entity Components** and **Bevy `Relationship`s**, not global resources:

| Type | Kind | What it carries |
|---|---|---|
| **`LspClient`** | `Component` | One running language-server peer (`async-lsp 0.2` over Bevy's `AsyncComputeTaskPool`). Automatically `#[require]`s `LspServerCapabilities` and `LspRequestOrigins`, and cleans up on removal / despawn. |
| **`LspDocument`** | `Component` | One open document (`{ uri, version, language_id }`). Bumped automatically when `LspPlugin` flushes pending changes. |
| **`LspDocumentOf`** | `Component` (`Relationship`) | Points a document/editor entity at its `LspClient` entity; Bevy automatically maintains `LspAttachedDocuments` on the client entity. |
| **`LspServerCapabilities`** | `Component` | Parsed capabilities from the `initialize` response, populated automatically when `LspServerInitialized` arrives. |
| **`LspRequestOrigins`** | `Component` | Tracks `(request_id -> origin)` so shared `LspClient` entities route reply `EntityEvent`s back to the requesting entity. |

`LspPlugin` schedules three chained sets in `Update`:
`LspSystems::DrainResponses -> LspSystems::FlushDocumentChanges -> LspSystems::DispatchRequests`.

- **Buffered `Message` streams** (`MessageReader<T>`): `LspDiagnosticsUpdated`, `LspLogReceived`, `LspShowMessageReceived`, `LspProgressUpdated`, `LspTelemetryReceived`, `LspLogTraceReceived`, and outbound `LspRequest`.
- **Targeted `EntityEvent`s** (`On<E>` observers): discrete request replies (`LspHoverResponse`, `LspCompletionResponse`, `LspRequestFailed`, …), lifecycle events (`LspServerInitialized`, `LspServerInitFailed`, `LspServerCrashed`, `LspServerShutdown`), and inbound server requests (`LspConfigurationRequested`, `LspApplyEditRequested`, …).

## Quick start

```rust
use bevy::prelude::*;
use bevy_lsp::prelude::*;

fn main() {
    App::new()
        .add_plugins(MinimalPlugins)
        .add_plugins(LspPlugin)
        .add_systems(Startup, setup)
        .add_observer(on_hover)
        .run();
}

fn setup(mut commands: Commands, mut lsp_w: MessageWriter<LspRequest>) {
    let uri = lsp_types::Url::parse("file:///tmp/main.rs").unwrap();
    let root_uri = lsp_types::Url::parse("file:///tmp/").unwrap();

    let mut client = LspClient::new();
    client.start("rust-analyzer", &[]);

    let service = commands.spawn(client).id();
    let doc = commands.spawn((LspDocument::new(uri.clone(), "rust"), LspDocumentOf(service))).id();

    lsp_w.write(LspRequest::routed(
        doc,
        Some(&LspDocumentOf(service)),
        LspOutbound::Initialize {
            root_uri,
            capabilities: Box::new(lsp_types::ClientCapabilities::default()),
        },
    ));
}

fn on_hover(trigger: On<LspHoverResponse>) {
    if let Some(hover) = &trigger.hover {
        info!("Hover for {:?}: {}", trigger.entity, hover.content);
    }
}
```

## Position helpers

LSP measures positions in **code units of a negotiated encoding** (UTF-16 by spec default). `bevy_lsp::pos` provides conversions between `ropey::Rope` offsets and `lsp_types::Position` for UTF-8, UTF-16, and UTF-32:

```rust
use bevy_lsp::{rope_char_to_lsp_position, lsp_position_to_rope_char, CharOffset, PositionEncoding};

let pos = rope_char_to_lsp_position(&rope, CharOffset(cursor_char), PositionEncoding::Utf16);
let back = lsp_position_to_rope_char(&rope, pos, PositionEncoding::Utf16);
```

## Capability-aware sending

Before sending a feature-specific request, check `LspServerCapabilities`:

```rust
if capabilities.supports_hover() {
    lsp_w.write(LspRequest::direct(
        service,
        LspOutbound::Hover { uri, position, id: LspRequestId::next() },
    ));
}
```

## Bevy compatibility

| `bevy_lsp` | Bevy |
|---|---|
| 0.1 | 0.18 |
| 0.2–0.3 | 0.19 |

## License

MIT OR Apache-2.0
