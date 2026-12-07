# bevy_code_editor_lsp

Language-server adapter for [`bevy_code_editor`](../bevy_code_editor) (design
D14). [`bevy_lsp`](../bevy_lsp) speaks the protocol. This crate connects it
to editors:

- Edits are sent as `didChange`, batched and debounced.
- Responses fill the editor's models: `Diagnostics`, `InlineAnnotations`
  (inlay hints), `RangeHighlights` (document highlights), the editor's
  completion menu (`bevy_code_editor::completion`), and the hover,
  signature-help, code-action and rename popups.
- Formatting, rename and code-action results come back as workspace edits
  and go through the editor's edit queue.

```rust,no_run
use bevy::prelude::*;
use bevy_code_editor::prelude::*;

App::new()
    .add_plugins(DefaultPlugins)
    .add_plugins(bevy_instanced_text::InstancedTextPlugins)
    .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
    .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
    .add_plugins(CodeEditorPlugins)
    .add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
    .run();
```

Attach an editor to a server's document with `lsp_ui::attach_lsp`. The app
spawns the server; this crate has no process or file policy. The commands
the app's keymap triggers (`RequestHover`, `GotoDefinition`, `RenameSymbol`,
`FormatDocument`, `RequestCodeActions`, ...) are in `commands`; completion's
(`RequestCompletion`, `ApplyCompletion`) are the editor's. This crate
opens the menu after typing, fills it from the server, gives it its keys,
and runs a snippet's tabstops. Per-editor settings are `settings::LspConfig` and
`settings::Suggest`.

The popups are models with no views. bevscode's styled layer draws them
(its `lsp` feature).

## Features

- `fuzzy`: turns on `bevy_code_editor/fuzzy`
  (`bevy_code_editor::completion::FuzzyMatcher`, which ranks completions by
  fuzzy score instead of keeping the server's order).
