# bevy_tree_sitter

[![crates.io](https://img.shields.io/crates/v/bevy_tree_sitter.svg)](https://crates.io/crates/bevy_tree_sitter)
[![docs.rs](https://docs.rs/bevy_tree_sitter/badge.svg)](https://docs.rs/bevy_tree_sitter)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/PoHsuanLai/bevscode/blob/main/LICENSE-MIT)
[![Bevy](https://img.shields.io/badge/Bevy-0.20-blue)](https://bevyengine.org)

Component-driven tree-sitter integration for Bevy. Returns capture names, not colors.

What this crate is for: code editors mapping captures to a theme, code-outline panels, AI agents reasoning about syntactic structure, structural search tools, log viewers highlighting stack traces — anything that wants tree-sitter parsing without dragging in a renderer.

What this crate is **not** for: deciding what color a `keyword` should be (that's a theme decision, lives in the consumer), shaping or rendering glyphs, owning a buffer.

## Architecture

The integration is per-entity components. Put a `TreeSitterGrammar` and a `ParseInput` on an entity (it brings a `SyntaxTree`); `TreeSitterPlugin` parses it off the main thread and triggers `SyntaxTreeUpdated` on the entity each time a new tree lands.

| Item | What it is |
|---|---|
| **`TreeSitterGrammar`** | Grammar + highlight query. |
| **`ParseInput(Rope)`** | The text to parse. Immutable: insert a new one per change (a `Rope` clone shares its chunks). Each insert is one input version and asks for a parse. |
| **`SyntaxTree`** | The latest tree (`tree()`), the input version it was parsed from (`content_version()`, `None` before the first parse), the latest input version (`input_version()`) and a counter bumped per landed tree (`tree_version()`). Report edits with `edit(InputEdit)`. Not `Reflect` (`tree_sitter::Tree` doesn't implement it). |
| **`SyntaxTreeUpdated { entity, changed_rows }`** | `EntityEvent` triggered when a parse lands. `changed_rows` is the rows its edits touched (end exclusive), or `None` for a full parse. |
| **`Parsing`** | Marker on an entity while its parse runs. |
| **`SyntaxParseSystems`** | The `Update` set parses start and land in. Insert inputs `.before(SyntaxParseSystems)` to parse them that frame. |

One parse runs per entity at a time; entities parse concurrently. The plugin adds no other plugin; it needs Bevy's `TaskPoolPlugin` (part of `MinimalPlugins` and `DefaultPlugins`).

## Quick start

```rust
use bevy::prelude::*;
use bevy_tree_sitter::prelude::*;
use ropey::Rope;

fn setup(mut commands: Commands) {
    commands.spawn((
        // A bundled grammar by name; or a `TreeSitterGrammar` of your own.
        GrammarName::from("rust"),
        ParseInput(Rope::from_str("fn main() {}")),
    ));
}

// On every change: report the edit (without flagging the tree as changed;
// new trees are announced by `SyntaxTreeUpdated`), then hand over the text.
fn on_change(
    commands: &mut Commands,
    entity: Entity,
    tree: &mut Mut<SyntaxTree>,
    edit: ts::InputEdit,
    text: Rope,
) {
    tree.bypass_change_detection().edit(edit);
    commands.entity(entity).insert(ParseInput(text));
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

Report every change to the text with `SyntaxTree::edit(InputEdit)`, in order, in the same step that inserts the new `ParseInput` (through `bypass_change_detection`). The tree is shifted at once, so highlight queries stay roughly aligned while the re-parse runs, and the next parse reuses it. Edits reported while a parse runs are replayed onto its result. A new input with no edits reported gets a full parse, and so does an edit of more than 64 KiB. `byte_to_point` builds the `ts::Point`s of an `InputEdit` from a rope.

## Capture names, not colors

`HighlightRange { byte_range, capture_name: Arc<str> }` — the capture name is the raw tree-sitter query capture (e.g. `"keyword"`, `"function.method"`, `"string"`). Mapping that to a `Color` is the consumer's job.

`Arc<str>` so emitting one highlight per token doesn't allocate — the same `"keyword"` string is shared across thousands of ranges in a typical file.

The editor's syntax-highlighting plugin (`bevy_code_editor`, `src/plugin/syntax_highlighting.rs`) is a worked example: it holds a `Theme` HashMap from capture name to `Color` and converts `HighlightRange` runs into engine `StyleRun`s on the fly.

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

Grammars come from [arborium](https://crates.io/crates/arborium). Each `lang-*` feature (`lang-rust`, `lang-python`, ...) adds a module under `bevy_tree_sitter::grammars` (`grammars::rust`, `grammars::python`, ...) with `language()` and `HIGHLIGHTS_QUERY` (a `&str`, or a lazily built `String` for `typescript`, `tsx` and `cpp`: use `.as_str()`). `grammars::by_name("rust")` builds the `TreeSitterGrammar` of a bundled one (`grammars::NAMES` lists them), and a `GrammarName("rust")` component sets it on its entity, which is how a `bsn!` scene names a grammar. Build a `TreeSitterGrammar` from any `tree_sitter::Language` and highlight query for one of your own.

## What's not here

- **Themes.** The crate emits capture names; theming is the consumer's job. `bevy_code_editor` ships a default theme; AI / outline consumers can ignore colors entirely.
- **Buffer storage.** Consumers hand over snapshots as `ParseInput`; the crate owns no buffer.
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
