# bevscode

[![CI](https://github.com/PoHsuanLai/bevscode/actions/workflows/ci.yml/badge.svg)](https://github.com/PoHsuanLai/bevscode/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

Embeddable text editing and rendering plugins for Bevy. Drop them into any app and they coexist with your existing ECS world.

![Demo](https://raw.githubusercontent.com/PoHsuanLai/bevscode/main/assets/demo.gif)

**Scope:** the crates are a component library: a capable code-editing widget you can embed inside a Bevy application, with no app policy (keymap beyond the essentials, file I/O, which language server to run, window). [`apps/bevscode`](apps/bevscode) is an IDE built from them that makes those choices; see [The app](#the-app).

| Crate | What it does | |
|---|---|---|
| **[`bevy_instanced_text`](https://github.com/PoHsuanLai/bevy_instanced_text)** *(separate repo)* | GPU-instanced text rendering: glyph atlas, soft-wrap layout, overlays. | [![crates.io](https://img.shields.io/crates/v/bevy_instanced_text.svg)](https://crates.io/crates/bevy_instanced_text) [![docs.rs](https://docs.rs/bevy_instanced_text/badge.svg)](https://docs.rs/bevy_instanced_text) |
| **[`bevy_instanced_text_interaction`](https://github.com/PoHsuanLai/bevy_instanced_text)** *(separate repo)* | Shared UI primitives: clipboard, selection, caret rendering, picking observers. No ropey dep. | [![crates.io](https://img.shields.io/crates/v/bevy_instanced_text_interaction.svg)](https://crates.io/crates/bevy_instanced_text_interaction) [![docs.rs](https://docs.rs/bevy_instanced_text_interaction/badge.svg)](https://docs.rs/bevy_instanced_text_interaction) |
| **[`bevy_instanced_text_editor`](crates/bevy_instanced_text_editor)** | Rope-backed editable text: edit history, undo/redo, typed-char insertion, anchors. | [![crates.io](https://img.shields.io/crates/v/bevy_instanced_text_editor.svg)](https://crates.io/crates/bevy_instanced_text_editor) [![docs.rs](https://docs.rs/bevy_instanced_text_editor/badge.svg)](https://docs.rs/bevy_instanced_text_editor) |
| **[`bevy_tree_sitter`](crates/bevy_tree_sitter)** | Tree-sitter incremental syntax highlighting. | [![crates.io](https://img.shields.io/crates/v/bevy_tree_sitter.svg)](https://crates.io/crates/bevy_tree_sitter) [![docs.rs](https://docs.rs/bevy_tree_sitter/badge.svg)](https://docs.rs/bevy_tree_sitter) |
| **[`bevy_lsp`](crates/bevy_lsp)** | Async LSP transport. Responses arrive as Bevy messages. | [![crates.io](https://img.shields.io/crates/v/bevy_lsp.svg)](https://crates.io/crates/bevy_lsp) [![docs.rs](https://docs.rs/bevy_lsp/badge.svg)](https://docs.rs/bevy_lsp) |
| **[`bevy_code_editor`](crates/bevy_code_editor)** | Code editor (unstyled): multi-cursor, folding, brackets, line numbers. | [![crates.io](https://img.shields.io/crates/v/bevy_code_editor.svg)](https://crates.io/crates/bevy_code_editor) [![docs.rs](https://docs.rs/bevy_code_editor/badge.svg)](https://docs.rs/bevy_code_editor) |
| **[`bevy_code_editor_lsp`](crates/bevy_code_editor_lsp)** | Language-server adapter: `bevy_lsp` responses become the editor's diagnostics, completion, hover, inlay hints and edits. | [![crates.io](https://img.shields.io/crates/v/bevy_code_editor_lsp.svg)](https://crates.io/crates/bevy_code_editor_lsp) [![docs.rs](https://docs.rs/bevy_code_editor_lsp/badge.svg)](https://docs.rs/bevy_code_editor_lsp) |
| **[`bevscode`](crates/bevscode)** | Styled layer on Feathers: theme tokens, a dark-theme extension and scene functions for the editor and markdown views. | [![crates.io](https://img.shields.io/crates/v/bevscode.svg)](https://crates.io/crates/bevscode) [![docs.rs](https://docs.rs/bevscode/badge.svg)](https://docs.rs/bevscode) |
| **[`bevy_terminal_emulator`](crates/bevy_terminal_emulator)** | PTY-backed terminal widget. | *(not published — wezterm deps not on crates.io)* |
| **[`bevscode_terminal`](crates/bevscode_terminal)** | The terminal styled by bevscode: theme colours (`ThemedTerminal`) and a `terminal(config)` scene. | *(not published, for the same reason)* |

## Bevy compatibility

| bevy_code_editor | Bevy |
|---|---|
| 0.2 | 0.20 |

## Quick start

```rust
use bevy::prelude::*;
use bevy_code_editor::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        // bevy_code_editor adds no other crate's plugins; the app adds what it
        // needs, and a missing one is named when the app starts.
        .add_plugins(bevy_instanced_text::InstancedTextPlugins)
        .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
        .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
        // For a language server: `bevy_lsp::LspPlugin` and
        // `bevy_code_editor_lsp::EditorLspPlugin`.
        .add_plugins(CodeEditorPlugins)
        // The styled layer: draws the gutter's icons and fold chevrons. It
        // draws markdown too (hover cards), with bevy_markdown's view.
        .add_plugins(bevy_markdown::BevyMarkdownPlugin)
        .add_plugins(bevscode::BevscodePlugin)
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

The editor never reads the window: the host lays its `Node` out. A fixed-size pane (e.g. a split layout) just sets explicit sizes:

```rust
spawn_code_editor(
    &mut commands,
    Node { width: Val::Px(800.0), height: Val::Px(600.0), ..default() },
    CodeEditor,
);
```

The gutter is a set of parts (`LineNumbers`, `FoldGutter`, `GlyphMargin`, `ChangeBars`, `GutterSeparator` in `bevy_code_editor::gutter`), each a UI node linked to its editor by `EditorPartOf(editor)`. `spawn_code_editor` places the standard set left of the text; spawn them yourself to reorder, drop or move them. A bare `CodeEditor` has no gutter.

Every widget is also a scene entry. `bevy_code_editor::gutter::code_editor(editor)` is the same assembly as a `bsn!` scene (`bevscode::code_editor(editor)` is it themed), with `TextSource` and `GrammarName` giving the editor its text and grammar:

```rust
commands.spawn_scene(bsn! {
    Node { width: percent(100), height: percent(100), flex_direction: FlexDirection::Column }
    Children [
        @bevscode::code_editor(bsn! { TextSource("fn main() {}\n") GrammarName("rust") })
        Node { flex_grow: 1.0 }
        --
        @bevscode_terminal::terminal(TerminalConfig { shell: Some("bash".into()), ..default() })
        Node { height: px(200) }
    ]
});
```

The editor asks for an I-beam with a required `EntityCursor` (a hand over a Ctrl/Cmd-held link). Bevy shows it when the app adds `bevy::picking::cursor::CursorIconPlugin`, which `DefaultPlugins` leaves out; Feathers adds it.

## Composition

Pick the plugin set that matches your use case:

```rust
// Just GPU text rendering (labels, HUDs)
.add_plugins(InstancedTextPlugins)

// Plus an editable, rope-backed text view
.add_plugins((InstancedTextPlugins, InstancedTextEditPlugin))

// Full code editor (cursor, edits, syntax, folding): the above,
// its prerequisites (see Quick start), then
.add_plugins(CodeEditorPlugins)

// Language server: the adapter, next to bevy_lsp's transport
.add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
```

State is plain ECS — query it from any system:

```rust
use bevy_instanced_text_editor::RopeBuffer;

fn status_bar(
    editors: Query<(&InstancedText<RopeBuffer>, &CursorState), With<CodeEditor>>,
) {
    for (buffer, cursor) in &editors { /* … */ }
}
```

The editor maps only the keys it can't work without: typing, motion, copy/paste, undo/redo, Tab/Shift+Tab, PageUp/PageDown and Escape. Bind everything else in your app by triggering a command on the editor, or by queueing a `CodeEdit`:

```rust
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevy_code_editor::prelude::*;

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

Save and open are your app's: read the buffer (`InstancedText<RopeBuffer>`) when your own shortcut fires. `examples/common/src/keymap.rs` is a fuller keymap, and `apps/bevscode` binds every command with leafwing-input-manager.

## Examples

`cargo run --example NAME` (add `--features lsp` for the language-server ones):

| Example | Shows |
|---|---|
| `editor_min` / `terminal_min` | The smallest editor / terminal, with the plugins each needs listed |
| `panel` | An editor over a terminal inside a host's flex layout; F6 moves focus between them |
| `two_windows` | An editor per window; nothing assumes a primary window |
| `render_to_texture` | An editor drawn into an image shown on a sprite |
| `host_input` | The host's own keys next to an editor, gated on `InputFocus` |
| `feathers_host` | bevscode's scene next to Feathers controls under one `UiTheme` |
| `light_host` | A light Feathers theme that gives the editor only its background and text; the rest is derived |
| `editor`, `editor_syntax`, `editor_multi`, `editor_perf`, `editor_lsp` | Editor features, several editors, a 150k-line file, a language server |
| `terminal`, `terminal_editor` | Terminal events and command blocks; editor and terminal side by side |

`examples/common` is what they share.

Screenshots without a display: `BEVSCODE_SCREENSHOT=out.png BEVY_ASSET_ROOT=examples target/debug/examples/NAME` renders the example headlessly, saves the frame after `BEVSCODE_SCREENSHOT_FRAMES` frames (default 120) and exits.

## On the web

`apps/bevscode_web` builds the editor for a web page, used like CodeMirror or Monaco: `new BevscodeEditor(element, { text, language })`, then `text`, `onChange`, `setLanguage`. See its README for building it, the measurements and what's missing.

## The app

`apps/bevscode` assembles the widgets into an editor over a terminal, and holds the policy the crates leave out: a leafwing-input-manager keymap with VS Code's keys, opening and saving files, applying language servers' edits to files on disk, starting a server per language, the shell and the theme.

```sh
cargo run -p bevscode_app -- path/to/project   # or a file
```

Ctrl+` (Cmd stands in for Ctrl on macOS, except here and for Ctrl+Space) moves focus between the editor and the terminal; Ctrl+S saves; F12 goes to a definition, opening its file. Language servers are found on `PATH`: rust-analyzer, clangd, pyright-langserver.

## License

MIT OR Apache-2.0
