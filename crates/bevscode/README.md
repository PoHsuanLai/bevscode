# bevscode

[![crates.io](https://img.shields.io/crates/v/bevscode.svg)](https://crates.io/crates/bevscode)
[![docs.rs](https://docs.rs/bevscode/badge.svg)](https://docs.rs/bevscode)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/PoHsuanLai/bevscode/blob/main/LICENSE-MIT)
[![Bevy](https://img.shields.io/badge/Bevy-0.18-blue)](https://bevyengine.org)

Embeddable code editor for Bevy. Spawn `CodeEditor` into any app and it runs as a normal ECS entity.

![Demo](https://raw.githubusercontent.com/PoHsuanLai/bevscode/main/assets/demo.gif)

**Scope:** `bevscode` is a widget, not a standalone IDE. Window management, project trees, debugger UIs, and similar IDE-level concerns are left to the host application.

## Quick start

```rust
use bevy::prelude::*;
use bevscode::deps::{bevy_resvg::plugin::SvgPlugin, tempera::TemperaPlugins};
use bevscode::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        // bevscode adds no other crate's plugins; the app adds what it
        // needs, and a missing one is named when the app starts.
        .add_plugins(bevy_instanced_text::InstancedTextPlugins)
        .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
        .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
        .add_plugins((TemperaPlugins, SvgPlugin))
        // With the `lsp` feature, also `bevy_lsp::LspPlugin` and
        // `bevy_markdown::BevyMarkdownPlugin`.
        .add_plugins(CodeEditorPlugins)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
            // A row of gutter parts and the editor; size the row like any
            // other UI node.
            spawn_code_editor(
                &mut commands,
                Node { width: percent(100), height: percent(100), ..default() },
                CodeEditor,
            );
        })
        .run();
}
```

The editor never reads the window: the host lays its `Node` out. A fixed-size pane just sets explicit sizes:

```rust
spawn_code_editor(
    &mut commands,
    Node { width: Val::Px(800.0), height: Val::Px(600.0), ..default() },
    CodeEditor,
);
```

The gutter is a set of parts (`LineNumbers`, `FoldGutter`, `GlyphMargin`, `ChangeBars`, `GutterSeparator` in `bevscode::gutter`), each a UI node linked to its editor by `EditorPartOf(editor)`. `spawn_code_editor` places the standard set left of the text; spawn them yourself to reorder, drop or move them. A bare `CodeEditor` has no gutter.

## Features

Multi-cursor, folding, bracket matching, line numbers, scrollbar, syntax highlighting (via `bevy_tree_sitter`), LSP UI (via `bevy_lsp`).

## Reading state

All state is plain ECS — query it from any system:

```rust
use bevy_instanced_text_editor::RopeBuffer;

fn status_bar(
    editors: Query<(&InstancedText<RopeBuffer>, &CursorState, &FoldState), With<CodeEditor>>,
) {
    for (buffer, cursor, folds) in &editors { /* … */ }
}
```

## Keys and commands

The editor maps only the keys it can't work without: typing, motion, copy/paste, undo/redo, Tab/Shift+Tab, PageUp/PageDown and Escape. Bind everything else in your app by triggering a command on the editor, or by queueing a `CodeEdit`:

```rust
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevscode::prelude::*;

App::new()
    .add_plugins(CodeEditorPlugins)
    .add_observer(keymap)
    .run();

fn keymap(
    input: On<FocusedInput<KeyboardInput>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
) {
    let (entity, key) = (input.event().focused_entity, &input.event().input);
    if key.state.is_pressed() && keys.pressed(KeyCode::ControlLeft) && key.key_code == KeyCode::KeyG {
        commands.trigger(ToggleGotoLine { entity });
    }
}
```

Save and open are your app's: read the buffer (`InstancedText<RopeBuffer>`) when your own shortcut fires. The repository's `examples/support/editor_keymap.rs` is a fuller keymap.

## Embedding in a larger app

Disable sub-plugins your host already provides:

```rust
CodeEditorPlugins.build().disable::<EditorUiPlugin>()
```

Override components at spawn. Settings cascade onto `CodeEditor` via `#[require]`, so any explicit component on the spawn replaces the default:

```rust
commands.spawn((
    CodeEditor,
    Indentation { use_spaces: true, tab_width: 2, auto_indent: true },
));
```

## Feature flags

- `tree-sitter` (default) — syntax highlighting
- `lsp` — language server integration
- `clipboard` (default) — system clipboard

## Bevy compatibility

| `bevscode` | Bevy |
|---|---|
| 0.1 | 0.18 |

## License

MIT OR Apache-2.0
