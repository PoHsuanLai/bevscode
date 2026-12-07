# bevy_tree_sitter

[![crates.io](https://img.shields.io/crates/v/bevy_tree_sitter.svg)](https://crates.io/crates/bevy_tree_sitter)
[![docs.rs](https://docs.rs/bevy_tree_sitter/badge.svg)](https://docs.rs/bevy_tree_sitter)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/PoHsuanLai/bevscode/blob/main/LICENSE-MIT)
[![Bevy](https://img.shields.io/badge/Bevy-0.20-blue)](https://bevyengine.org)

Component-driven tree-sitter integration for Bevy. Returns capture names, not colors.

What this crate is for: code editors mapping captures to a theme, code-outline panels, AI agents reasoning about syntactic structure, structural search tools, log viewers highlighting stack traces — anything that wants tree-sitter parsing without dragging in a renderer.

What this crate is **not** for: deciding what color a `keyword` should be (that's a theme decision, lives in the consumer), shaping or rendering glyphs, owning a buffer.

## Architecture

The integration is per-entity components. Put a `TreeSitterGrammar`, a `ParseSourceComp` and a `SyntaxTree` on an entity; `TreeSitterPlugin` parses it off the main thread and triggers `SyntaxTreeUpdated` on the entity each time a new tree lands.

| Item | What it is |
|---|---|
| **`TreeSitterGrammar`** | Grammar + highlight query. |
| **`ParseSourceComp(Arc<dyn ParseSource>)`** | Your buffer: `content_version() -> u64` and `snapshot() -> Rope`. A version bump starts a parse. |
| **`SyntaxTree`** | The latest tree (`tree()`), the source version it was parsed from (`content_version()`) and a counter bumped per landed tree (`tree_version()`). Report edits with `edit(InputEdit)`. Not `Reflect` (`tree_sitter::Tree` doesn't implement it). |
| **`SyntaxTreeUpdated { entity, changed_rows }`** | `EntityEvent` triggered when a parse lands. `changed_rows` is the rows its edits touched (end exclusive), or `None` for a full parse. |
| **`Parsing`** | Marker on an entity while its parse runs. |
| **`SyntaxParseSystems`** | The `Update` set parses start and land in. Order source edits `.before(SyntaxParseSystems)`. |

One parse runs per entity at a time; entities parse concurrently. The plugin adds no other plugin; it needs Bevy's `TaskPoolPlugin` (part of `MinimalPlugins` and `DefaultPlugins`).

## Quick start

```rust
use std::sync::{Arc, RwLock};
use bevy::prelude::*;
use bevy_tree_sitter::prelude::*;
use ropey::Rope;

struct MyBuffer { rope: Rope, version: u64 }

struct MyParseSource(Arc<RwLock<MyBuffer>>);
impl ParseSource for MyParseSource {
    fn content_version(&self) -> u64 { self.0.read().unwrap().version }
    fn snapshot(&self) -> Rope { self.0.read().unwrap().rope.clone() }
}

fn setup(mut commands: Commands) {
    let buf = Arc::new(RwLock::new(MyBuffer {
        rope: Rope::from_str("fn main() {}"),
        version: 1,
    }));
    commands.spawn((
        TreeSitterGrammar::new(
            arborium::lang_rust::language().into(),
            arborium::lang_rust::HIGHLIGHTS_QUERY,
        ),
        SyntaxTree::default(),
        ParseSourceComp::new(MyParseSource(buf)),
    ));
}

fn main() {
    App::new()
        .add_plugins(MinimalPlugins)
        .add_plugins(TreeSitterPlugin)
        .add_systems(Startup, setup)
        .add_observer(|updated: On<SyntaxTreeUpdated>, trees: Query<&SyntaxTree>| {
            let tree = trees.get(updated.entity).unwrap().tree();
            // Walk the tree, query highlights, restyle `updated.changed_rows`.
        })
        .run();
}
```

## Incremental parsing

Report every change to the text with `SyntaxTree::edit(InputEdit)`, in order, in the same step that bumps the source's version (through `bypass_change_detection`). The tree is shifted at once, so highlight queries stay roughly aligned while the re-parse runs, and the next parse reuses it. Edits reported while a parse runs are replayed onto its result. A version bump with no edits reported gets a full parse, and so does an edit of more than 64 KiB. `byte_to_point` builds the `ts::Point`s of an `InputEdit` from a rope.

## Capture names, not colors

`HighlightRange { byte_range, capture_name: Arc<str> }` — the capture name is the raw tree-sitter query capture (e.g. `"keyword"`, `"function.method"`, `"string"`). Mapping that to a `Color` is the consumer's job.

`Arc<str>` so emitting one highlight per token doesn't allocate — the same `"keyword"` string is shared across thousands of ranges in a typical file.

The editor's `bevscode::syntax_highlighting` module is a worked example: it holds a `Theme` HashMap from capture name to `Color` and converts `HighlightRange` runs into engine `StyleRun`s on the fly.

## Querying highlights from a tree

`SyntaxTree` carries the parsed tree; running a highlight query is the consumer's responsibility (since the consumer owns the `TreeSitterProvider` that holds the compiled query). Pattern in the editor:

```rust
fn run_highlights(
    q: Query<(&SyntaxTree, &TreeSitterProvider)>,
) {
    for (tree, provider) in &q {
        if tree.tree().is_some() {
            let ranges: Vec<Vec<HighlightRange>> =
                provider.highlight_range(/* text, lines, start_byte */);
            // map ranges -> StyleRuns
        }
    }
}
```

## Languages

Grammars come from [arborium](https://crates.io/crates/arborium); each `lang-*` feature enables one (`lang-rust`, `lang-python`, ...). Build a `TreeSitterGrammar` from any `tree_sitter::Language` and highlight query, bundled or your own.

## What's not here

- **Themes.** The crate emits capture names; theming is the consumer's job. `bevscode` ships a default theme; AI / outline consumers can ignore colors entirely.
- **Buffer storage.** Consumers expose their buffer via `ParseSource`. The crate doesn't own a `Rope` or `String` itself.
- **Bevy reflection on `Tree` / `Parser` / `Task`.** Tree-sitter's C-binding types don't implement `Reflect`. The capture-name `Arc<str>` strings are reachable via the consumer's own reflected types.

## Re-export

The crate re-exports the underlying `tree-sitter` crate as `bevy_tree_sitter::ts` so consumers can name `ts::Tree`, `ts::InputEdit`, etc. without taking a direct dep on the C-binding crate.

## Bevy compatibility

| `bevy_tree_sitter` | Bevy |
|---|---|
| 0.2 | 0.20 |
| 0.1 | 0.18 |

## License

MIT OR Apache-2.0
