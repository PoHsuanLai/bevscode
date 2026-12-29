# Changelog

## Unreleased

### Bevy 0.20 and `bevy_instanced_text` 0.1.1

The workspace moves to Bevy 0.20 and to `bevy_instanced_text` 0.1.1 from
crates.io (previously a git dependency). `bevy_instanced_text_interaction` is
gone: its pointer, selection and clipboard behaviour is `bevy_instanced_text`'s
widgets layer now. Every crate declares `rust-version = "1.97.1"`, Bevy 0.20's
MSRV.

`bevy_instanced_text` is a `default-features = false` workspace dependency;
`bevy_instanced_text_editor` enables `widgets`, and `bevscode` / `bevsterm`
enable `render` and `widgets`.

### Behaviour changes

- **Default line height is Bevy's 1.2 (was 1.5).** The widgets no longer pick
  a line height; the `LineHeight` component's Bevy default applies. To keep the
  old spacing, add `LineHeight::RelativeToFont(1.5)` to the editor or terminal
  entity.
- **Mouse-wheel scrolling is `bevy_instanced_text`'s.** `ScrollConfig`'s
  `mouse_wheel_scroll_sensitivity`, `fast_scroll_sensitivity` and
  `mouse_wheel_zoom` (Ctrl+wheel zoom) are no longer applied; a wheel line
  scrolls Bevy's `MouseScrollPixelsPerLine`. The fields stay on `ScrollConfig`.
- **Caret blink follows `CursorSettings`.** The blink period is
  `CursorSettings::blink_period` (default 1 s). `CursorBlinkingMode`,
  `SmoothCaretAnimation` and `SurroundingLinesStyle` are removed.
- **LSP document highlights draw under the text** (in `TextUnderlays`) instead
  of over it.
- **No soft wrap unless asked for.** `bevy_instanced_text` 0.1.1 wraps text to
  its node like Bevy's `Text`. The code editor, its gutter and the terminal
  require `TextLayout::no_wrap()`, and the editor maps `Wrapping::word_wrap`
  onto `TextLayout`'s line breaking.
- **Terminal default background.** The color the terminal's default background
  resolves to is `bevsterm::TerminalDefaultBackground` (default black). Bevy's
  `TextBackgroundColor`, which it used before, is now painted behind every run.
- **Clipboard.** Copy and paste use Bevy's `Clipboard` resource. On the web a
  paste may arrive a frame later. Copy-with-highlighting (HTML) in `bevscode`
  uses `arboard` directly behind the `clipboard` feature.
- **Web:** Ctrl/Cmd+click on a link does nothing on `wasm32` (it failed to
  compile there before).

### Row geometry from the display layout

Everything that maps between buffer lines and screen rows now reads
`bevy_instanced_text`'s `DisplayLayout`, which accounts for folds, soft wrap
and per-row heights, instead of counting folded lines × line height. With
`Wrapping::word_wrap` on, lines after a wrapped line used to get their indent
guides, rulers, fold highlight, whitespace markers and alt/ctrl-click targets
on the wrong row.

- Clicks (alt-click, ctrl-click, LSP hover) use upstream's
  `local_pos_to_char_offset`; the caret uses upstream's `caret_position`, so
  it follows an IME composition.
- Rulers and indent guides are drawn on every laid-out row, including wrap
  continuation rows.
- The fold highlight sits on the folded line's last display row.
- Auto-scroll to the cursor counts folded and wrapped rows. A cursor outside
  the laid-out rows is approached by estimate and settled the next frame.
- LSP inlay hints are requested for the buffer lines the layout holds (plus
  10 lines), so folds no longer shrink the requested range.
- The LSP event types (`CompletionRequested`, `HoverRequested`, …) and
  `LspConfig` / `Suggest` are registered for reflection by `EditorLspPlugin`,
  so only with the `lsp` feature. Every other type is registered by the plugin
  that owns it rather than all by `CursorPlugin`.

### Editor core on `bevy_instanced_text` 0.1.2's input

`bevy_instanced_text_editor` no longer maps keys or runs its own `*Requested`
handlers. A `TextEditor` is upstream's `TextEditable`: keys, IME and the
pointer queue Bevy `TextEdit`s on its `TextEditQueue`. The editor applies
them, together with its own `CodeEditQueue` (undo, redo, indent, outdent,
delete line, page motion, host replacements), to every selection, then
reports everything that changed in one `OnEdit` per editor per frame.
bevscode's auto-close, auto-surround, overtype, auto-indent and smart
backspace moved into the editor's typing rewrite (`AutoEdits`), which
bevscode fills from `AutoEdit`.

Fixed:

- Typing, deleting and moving apply to every cursor, not only the primary
  (B16).
- Auto-surround is undoable, and tree-sitter, folds and LSP hear of it (B17).
- Every edit in a frame reaches tree-sitter and folds, not only the last
  (B18).
- Edits reach only the editor they happened in (B3).

Behaviour changes:

- **Edits apply in `PostUpdate`** (`EditorSystems::Apply`, before upstream's
  `TextEditSystems::ApplyEdits`), not in `Update`. `Update` systems that read
  the text or the selection see a frame's edits on the next frame.
- **Keys are upstream's.** Typing, Enter, Backspace/Delete, arrows, Home/End,
  their Ctrl and Shift forms, Ctrl+A and Ctrl+C/X/V come from
  `bevy_instanced_text`'s `TextInteractionBindings` (platform-aware: Alt for
  word motion on macOS), are no longer in `default_input_map`, and repeat with
  the OS key repeat rather than `KeyRepeatSettings`. A key event must carry
  `KeyboardInput::text` to type (winit always fills it in).
- `AutoEdit::auto_closing_delete` is honoured (it was ignored).
- With several selections, copy and cut join them with newlines. Pasting that
  copy back onto as many carets puts each caret's piece back.
- `CodeEdit::SetText` (formerly `SetTextRequested`) clears the undo history.
- `Misc::read_only` maps onto Bevy's `TextReadWriteMode`. It gates the
  user's edits only: host commands (`CodeEdit::SetText`, `CodeEdit::Replace`,
  so LSP formatting and rename too) still apply.
- Escape with several carets leaves only the primary one.
- Word motion and word delete (Ctrl+Left/Right, Ctrl+Backspace/Delete) use
  upstream's Unicode word boundaries, not `SelectionConfig::word_separators`,
  which still drives double-click, word highlight and add-cursor-at-next-
  occurrence.
- Typing `}` on a blank line removes one indent unit (one tab with tab
  indentation; it used to need `tab_width` tabs and remove that many).

### Plugin assembly is the app's job

bevscode no longer adds any other crate's plugins. Adding `CodeEditorPlugins`
together with a plugin it used to add itself (or `TerminalPlugin`'s text
stack) no longer panics, and the order of the adds no longer matters. Each
plugin checks its prerequisites in `finish()` and panics with the plugin to add
if one is missing.

The app now adds:

```rust
App::new()
    .add_plugins(DefaultPlugins)
    .add_plugins(bevy_instanced_text::InstancedTextPlugins)
    .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
    .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
    .add_plugins((
        bevscode::deps::tempera::TemperaPlugins,
        bevscode::deps::bevy_resvg::plugin::SvgPlugin,
    ))
    // `lsp` feature:
    .add_plugins((bevy_lsp::LspPlugin, bevy_markdown::BevyMarkdownPlugin))
    .add_plugins(CodeEditorPlugins)
```

- `CodeEditorPlugins` no longer contains `GlyphAtlasPlugin`,
  `InstancedTextRenderPlugin`, `InstancedTextPlugin` or
  `InstancedTextEditPlugin`.
- `CodeEditorPlugin` no longer adds `InputFocusPlugin` / `InputDispatchPlugin`
  (both are in `DefaultPlugins`), and no longer registers the `LspRequest`
  message itself: with the `lsp` feature it needs `bevy_lsp::LspPlugin`.
- `SyntaxPlugin` no longer adds `TreeSitterPlugin`; `EditorLspPlugin` no longer
  adds `LspPlugin`; `LspUiTemperaPlugin` no longer adds `BevyMarkdownPlugin`;
  `BevscodePalettePlugin` no longer adds tempera's `ThemePlugin`;
  `EditorUiPlugin` no longer adds `SvgPlugin` (needed when `ImagePlugin` is
  present).
- `EditorTemperaPlugin` is removed: add `TemperaPlugins` yourself.
- `bevscode::deps` re-exports `tempera` and `bevy_resvg`, so the app adds the
  versions bevscode was built against.
- The prerequisite checks run in `finish()`, which `App::run` calls. A headless
  app or test that drives `app.update()` itself should call
  `app.finish(); app.cleanup();` first to get them.

### The editor never reads the window

The editor is a UI node the host lays out. Nothing in bevscode queries the
`PrimaryWindow` any more.

- `AutoResizeViewport` is removed, along with the system that sized marked
  editors to 100vw × 100vh and `Misc::automatic_layout`, which inserted it. Give
  the editor a size like any other node:
  `(CodeEditor, Node { width: percent(100), height: percent(100), ..default() })`.
- The cursor icon is a required `EntityCursor` on the editor. It is an I-beam,
  an arrow over the gutter, a hand over a link while Ctrl/Cmd is held, and
  otherwise `Misc::mouse_style`. Bevy copies the hovered entity's
  `EntityCursor` to the window when the app adds
  `bevy::picking::cursor::CursorIconPlugin`. `DefaultPlugins` leaves that
  plugin out and Feathers adds it. Before, the editor set the primary window's
  cursor from whichever editor had focus, even when the pointer was elsewhere.
  That fought Feathers' cursor handling.
- The gutter separator is a `Separator` UI child of each editor at the
  gutter's right edge, coloured `EditorTheme::separator`. Before, a single
  world-space `Sprite` was spawned at `Startup` and followed only the first
  editor. Editors spawned later had none, and it ignored the editor's layout.
- `ScrollConfig::scroll_beyond_last_line` is no longer forced to `false` when an
  editor is spawned.

### The app owns the keymap

bevscode no longer has a keymap or depends on leafwing. The `leafwing`
feature and `default = ["clipboard", "leafwing"]` are gone (default is
`["clipboard"]`).

- **The editor's own keys.** Like Bevy's text input, the editor maps only
  what it can't work without. `bevy_instanced_text` maps typing, motion,
  copy/paste and select-all. New in `bevy_instanced_text_editor`:
  Ctrl/Cmd+Z undo, Ctrl/Cmd+Shift+Z and Ctrl+Y redo, Tab / Shift+Tab
  indent/outdent, PageUp/PageDown (with Shift to select), and Escape, which
  drops extra carets and keeps focus. Tab is left to focus navigation on a
  read-only view and on a `TextEditor` with `TabMovesFocus`. On a
  `CodeEditor` the switch is `Misc::tab_focus_mode`. Undo and redo also
  match the physical Z/Y keys on non-Latin layouts. Key repeat is the OS's.
- **Commands are `EntityEvent`s on the editor** (`bevscode::input::commands`,
  also in the prelude): `ToggleFold`, `Fold`, `Unfold`, `FoldAll`, `UnfoldAll`,
  `AddCursorAtNextOccurrence`, `AddCursorAbove`, `AddCursorBelow`,
  `ClearSecondaryCursors`, `ToggleGotoLine`, and with `lsp`
  `RequestCompletion` and `RenameSymbol`. The app's keymap triggers them:
  `commands.trigger(ToggleFold { entity })`. A command acts on the editor it
  names. Before, every handler acted on whichever entity had focus (B11).
  Text commands go on the editor's queues as before (`TextEditQueue`,
  `CodeEditQueue`).
- **Removed:**
  - `EditorAction`, `default_input_map`, `EditorDispatchPlugin`,
    `EditorInputManager`, `execute_editor_action`, `dispatch_action_events`,
    `editing_command`, `QueuedCommand`, `DispatchParams`.
  - `EditorAppExt`, `ActionDispatchSet`, `KeyRepeatSettings`,
    `KeyRepeatState`, and the leafwing re-exports.
  - The `*Requested` IDE messages (`GotoLineRequested`, `ToggleFoldRequested`,
    …). Use the command events instead.
  - `SaveRequested` and `OpenRequested`. Save and open are the app's: read the
    editor's `InstancedText<RopeBuffer>` when your shortcut fires.
  - `GotoDefinitionRequested`, which had no reader. Ctrl+click still goes to
    the definition.
- `input::action_events::CopyRequested` → `input::CopyRequested`.
- `completion_popup_intercept` takes a `PopupKey` (`Up`, `Down`, `Enter`,
  `Tab`, `Escape`) instead of an `EditorAction`. `goto_line_intercept` is
  removed: Escape closing go-to-line happens in the queue filter.
- While the LSP rename field is open, the commands that open UI or add carets
  (completion, go-to-line, add cursor) do nothing. Completion also does
  nothing on a read-only editor.
- Escape closes the completion popup, then go-to-line, and leaves tab focus
  mode, keyed on the Escape press itself (`input::queue_filter::EscapePressed`).
  A `CollapseSelection` queued by other code no longer does any of that.
- The examples bind the old default keys with a plain Bevy observer
  (`examples/support/editor_keymap.rs`, `editor_lsp_keymap.rs`). Completion
  is Ctrl+Space on every platform, since Cmd+Space is Spotlight.
- `CodeEditor` no longer requires `TabIndex`. `bevy_instanced_text` gives
  every selectable view one.
- Gutter and link hover state reset when the pointer leaves the editor (B12).
- Systems that read `ButtonInput<KeyCode>` treat a missing resource as no
  keys held, instead of failing.

### No `macro_rules!`

Declarative macros are replaced by derives and generics:

- The command events in `bevscode::input::commands` are written out as plain
  `#[derive(EntityEvent)]` structs. They are unchanged for callers.
- The LSP popup lifecycle components are one generic component,
  `lsp_ui::PopupLifecycle<P>`, keyed by the popup's state component.
  `HoverLifecycle`, `CompletionLifecycle`, `SignatureLifecycle`,
  `CodeActionsLifecycle` and `RenameLifecycle` are aliases of it. Each still
  derefs to `PopupLifecycleData`; the inner value is the field `data` (was `.0`), and
  `HoverLifecycle::new(data)` replaces `HoverLifecycle(data)`.
- `tick_popup_dismiss` takes only the popup type:
  `tick_popup_dismiss::<LspHoverPopup>` (was `::<HoverLifecycle, LspHoverPopup>`).
- `bevy_lsp::LspServerCapabilities`' predicates are plain methods; their
  names and behaviour are unchanged.

### Editor events target an editor

The editor's messages become `EntityEvent`s that name the editor. Observe them
with `app.add_observer(|ev: On<NavigateToFile>| …)`. Before, the inbound ones
acted on whichever editor had focus, and the outbound ones didn't say which
editor they came from.

- **Outbound, triggered on the editor** (each has an `entity` field):
  `FoldStateChanged`, `GlyphMarginClicked` (its `editor` field is now
  `entity`), and with `lsp` `NavigateToFile`, `MultipleLocations` and
  `WorkspaceEditRequested`. `lsp_ui::execute_code_action` takes `&mut Commands`
  in place of a `MessageWriter<WorkspaceEditRequested>`.
- **Inbound, with `lsp`**, in `input::commands` beside `RequestCompletion`:
  - `HoverRequested { cursor_char }` → `RequestHover { entity, char_index }`.
  - `SignatureHelpRequested { cursor_char }` →
    `RequestSignatureHelp { entity, char_index }`.
  - `CompletionApplied { item_index }` → `ApplyCompletion { entity, item_index }`.
  - `CompletionDismissed` → `DismissCompletion { entity }`.
- **Removed:**
  - `CompletionRequested` and `RenameRequested`: use `RequestCompletion` and
    `RenameSymbol`. The `editor_lsp` example no longer requests completion on
    every buffer change. Typing already opens it.
  - `SetLanguageRequested`: insert or remove the editor's `TreeSitterGrammar`.
  - The `listen_*` systems those messages fed. The new observers are
    `on_request_hover`, `on_request_signature_help`, `on_apply_completion` and
    `on_dismiss_completion`.
- Signature help opens after typing one of the server's signature-help
  trigger characters. Before, nothing requested it.
- `CompletionConfig::delay_ms`, `LspDebounceTimers::completion` and
  `arm_completion` are removed: only `CompletionRequested` used them.
- `input::CopyRequested` is internal now and names the editor it copied from.
  The syntax-highlighted copy no longer reads focus.
- `EditorUiPlugin`'s missing-`CursorIconPlugin` warning fires when the app has
  a `Window`, not on `WinitPlugin`, so `bevscode` builds without Bevy's
  `bevy_winit` feature.

### Server edits take one path

- **One undo step per server edit.** New `CodeEdit::ReplaceMany { at, edits }`
  in `bevy_instanced_text_editor` replaces several ranges of the text as it
  was at revision `at` (`RopeBuffer::revision`, a new `TextRevision`) as one
  undoable step. Edits applied in between, such as keys typed in the same
  frame, are mapped through; a revision whose journal was already drained
  is dropped with a warning. Rename, formatting, code actions and the
  server's edits use it: a rename across ten sites undoes with one undo.
- **Every open editor gets its part.** `lsp_ui::WorkspaceEdits` applies an
  LSP `WorkspaceEdit` to each open editor whose `LspDocument` holds an edited
  file. Only the rest (files no editor holds, creating, renaming or deleting
  files) is triggered as `WorkspaceEditRequested`, and only when something
  is left. Before, a rename changed only the editor it started in.
  `WorkspaceEditRequested` moved to `lsp_ui::workspace_edit` and gained
  `reply`. Only editors attached to the server the edit came from take part.
  `documentChanges` wins over `changes` when an edit has both. Versioned
  edits for a document the editor has since changed (including changes not
  yet sent to the server), and edits past its end, are refused, and then
  nothing is applied.
- **The server's `workspace/applyEdit` is applied and answered.** When it
  touches only open documents the editor replies `applied: true`; otherwise
  the rest goes to the app with `reply` set, and the app answers with
  `WorkspaceEditRequested::respond`. The open editors have applied their
  part by then, so an app that refuses the rest leaves the edit half done
  and should say so in `failure_reason`.
- **Answers to the server's other requests.** `workspace/configuration` is
  answered from the new `lsp_ui::LspWorkspaceSettings` component on the
  `LspClient` (`null` items without it). `client/registerCapability`,
  `client/unregisterCapability` and `window/workDoneProgress/create` are
  acknowledged, `workspace/workspaceFolders` gets `null`. Before, each timed
  out with an error. `window/showMessageRequest` and `window/showDocument`
  remain the app's.
- `workspace/inlayHint/refresh` makes the editors request their hints again.
- **Document lifecycle.** Removing or replacing an editor's `LspDocumentOf`,
  or despawning the editor, sends `textDocument/didClose`, unless another
  editor still holds the document on the same server. The app triggers the
  new `lsp_ui::DocumentSaved` after writing a file, which sends
  `textDocument/didSave` (with the text when the server asks for it,
  `LspServerCapabilities::save_includes_text`) right after any edits still
  waiting in the change debounce.
- `LspDocument::has_pending_changes` says whether changes are queued that
  the server hasn't been sent yet.
- `execute_code_action` takes a `&mut WorkspaceEdits`.
- Formatting edits are applied all or nothing: one edit past the end of the
  document drops the response instead of skipping that edit.

### Completion end to end

- **One model, any provider.** The new `bevscode::completion` module holds
  the editor's `CompletionMenu` (open state, the typed query, entries, the
  visible entries in order, the selection) and `CompletionEntry` (label,
  detail, documentation, kind, filter and sort text, `preselect`, the edit
  with its snippet tabstops, additional edits, commit characters). It reads
  no LSP types. The language server fills it through `lsp_ui`; buffer words
  through the opt-in `WordCompletion` component (a fallback by default).
  `LspCompletionPopup`, `UnifiedCompletionItem`, `WordCompletionItem`,
  `CompletionResolveState` and `COMPLETION_MAX_VISIBLE_DEFAULT` are removed.
- **One accept path.** Enter, Tab, a commit character and a click on a row
  all trigger `ApplyCompletion`, which queues one `CodeEdit::Complete`: the
  server's `textEdit` (or the typed word), its snippet with tabstops, and
  its `additionalTextEdits`, as one undo step. Before, keys inserted the
  item's `insertText` verbatim (snippet syntax included), dropped
  `textEdit` and `additionalTextEdits`, and clicking did nothing.
  `CompletionAccepted` follows each accept. An entry accepted before it was
  resolved is resolved then, and an import the server sends only on
  resolve is applied.
- **Filtering keeps the server's order.** Entries are sorted by `sortText`
  and filtered by the typed chars appearing in order in `filterText`,
  ignoring case (`SubsequenceMatcher`). The new `fuzzy` feature adds
  `FuzzyMatcher`; set an editor's `CompletionFilter` to use it or any
  `CompletionMatcher`. The visible list is computed when the query or the
  entries change, not on every read. `preselect` picks the selection.
- **Incomplete lists are asked again** as the query grows.
- **Completion requests follow the change they complete.** The edits still
  in the `didChange` debounce are sent first; before, the server could
  complete against text without the character just typed.
- **Resolve per item.** The selected entry is resolved once per editor and
  per item (`LspCompletionItems`), not by label through a focus-keyed cache.
- **Nothing keyed on focus.** Every editor's menu follows its own text and
  renders its own popup; a menu closes when its editor loses focus.
- `lsp_ui::client_capabilities()` returns the `initialize` capabilities the
  editor handles (snippets, commit characters, resolve, markdown,
  `applyEdit`, `configuration`, `didSave`, …); the examples use it.
- `LspServerCapabilities::completion_commit_characters` reads
  `allCommitCharacters`.
- `CodeEdit::CompleteWord { start, text }` is replaced by
  `CodeEdit::Complete { at, range, text, additional }`.
- Removed: `Suggest::selection_mode` and `SuggestSelection` (recently-used
  re-ranking), `Suggest::word_based_suggestions` and `WordBasedSuggestions`,
  `CompletionConfig::words_mode` and `WordsCompletionMode` (use
  `WordCompletion`), `input::actions`, `PendingActionFollowup`.
- `CompletionItemData` loses `is_word` and `insert_text`;
  `CompletionKind::icon` moved to the renderer
  (`lsp_ui_tempera::completion::kind_glyph`), which now draws it.
- The `fuzzy-matcher` dependency is only in the `fuzzy` feature.

### The rest of the LSP layer wired

- **New commands** (`bevscode::input::commands`, `lsp` feature):
  `GotoDefinition` and `FindReferences` (at a char, or the primary caret),
  `FormatDocument` (with the editor's `Indentation`), `RequestCodeActions`,
  `ApplyCodeAction` and `DismissCodeActions`. Before, references,
  formatting and code actions had answer handlers but nothing sent the
  requests.
- **Code actions** are asked for the primary selection with the
  diagnostics overlapping it (`DiagnosticMarker::diagnostic` holds the
  server's diagnostic). Up/Down, Enter or Tab and Escape drive the popup; a
  click on a row applies it. An action without an edit is resolved
  (`codeAction/resolve`) first; a resolve that fails, or answers after the
  text changed, is dropped. The popup lists at most `CODE_ACTIONS_MAX`
  actions and closes when the caret moves, the text changes or the editor
  loses focus.
- **Ctrl+click** triggers `GotoDefinition`. A same-file definition moves
  the caret and collapses the selection there; before, only the caret
  moved, leaving the selection behind.
- **One hover path.** Resting the pointer on a char triggers
  `RequestHover`, the same command a key can send; its debounce is
  `LspDebounceTimers`. `tick_lsp_hover_timer` and `LspHoverPopup::timer`
  are removed. Past the end of a line, hover asks at the line's last char
  (before, at the newline). An edit or the pointer leaving cancels a hover
  still waiting out its delay.
- **Signature help follows the call.** Typing inside it asks again
  (keeping the popup up until the answer); it closes on Escape, when the
  caret leaves the line or goes before where it opened, when the editor
  loses focus, or when the server answers with nothing. One request is in
  flight at a time, and none without the server's `signatureHelpProvider`.
- **Requests follow the edits they are about.** Signature help, hover,
  definition, references, formatting and code actions send the changes
  still in the `didChange` debounce first, as completion does.
- **Nothing keyed on focus.** Hover, signature help, code actions and
  rename popups, inlay hints, document highlights and snippet tabstops run
  for every editor, not only the focused one.
- Removed: `lsp_ui::request_code_actions` and
  `lsp_ui::request_signature_help` (trigger the commands).

### Policy out, and the LSP layer in one place

- **Links are the app's to open.** Ctrl/Cmd+clicking a link triggers
  `OpenLinkRequested { entity, url }` on the editor; bevscode no longer
  spawns `xdg-open`/`open`/`start` itself (which also didn't build for the
  web, and on Windows went through `cmd /C start`, which ran what
  followed a `&` in the URL as a command). Observe it to open links; the
  examples' opener is `examples/support/open_link.rs`.
- **Starting a language server is the app's.** `lsp_ui::spawn_language_service`
  is removed; the examples' copy is `examples/support/language_service.rs`
  (spawn an `LspClient`, `start` it, send `Initialize`).
- **The examples bind the LSP commands**, VS Code's keys: Ctrl+Shift+Space
  signature help, Ctrl+Shift+I hover, F12 / Shift+F12 definition /
  references, Shift+Alt+F format, Ctrl+. (Cmd+. on macOS) code actions,
  besides Ctrl+Space completion and F2 rename.
- **The LSP layer registers itself.** `CodeEditorPlugin` no longer wires
  anything LSP; `EditorLspPlugin` adds completion, the LSP keys, the
  pointer observers (now `lsp_ui::pointer`), the rename command
  (`lsp_ui::rename`) and the diagnostics drawing. The popups take their
  keys in their own system (`lsp_ui::interceptors::filter_popup_keys`)
  just before the editor's queue filter, which no longer knows about
  popups. Most `cfg(feature = "lsp")` gates outside `lsp_ui` are gone.
  - `input::keyboard` → `lsp_ui::keyboard`; `input::handlers::lsp` →
    `lsp_ui::rename`; the LSP commands are in `input::commands::lsp`,
    re-exported from `input::commands` as before.
  - A shown rename field puts the new `ModalOpen` marker on its editor;
    the editor drops its queued keys while it is there.
  - `DiagnosticUnderlineRects` and `DocumentHighlightRects` are core
    components (`bevscode::types`), drawn when present with or without the
    `lsp` feature; `DiagnosticColors` moved to the LSP settings.
  - `RenderSettings::render_validation_decorations` exists without the
    `lsp` feature.
  - Escape taken by a popup no longer also leaves tab focus mode.
  - A primary-button press on the text (click, Alt+click, Ctrl+click)
    closes the hover popup (before, only Alt+click).

### ECS idioms

- **Editor state is on the editor.** What an editor needs is required by
  `CodeEditor` (`HiddenLines`, `LineStyles`, the caret and fold trackers)
  instead of inserted by systems polling for editors without it; the
  syntax state is set up by an `On<Add, CodeEditor>` observer. The fold
  transitions behind `FoldStateChanged`, the last caret position behind the
  blink reset, and the stale lines `produce_line_styles` restyles were
  `Local`/resource maps keyed by entity; they are components now, so a
  despawned editor leaves nothing behind.
- **Less work every frame.** The link overlay rescans an editor only when
  its text, scroll, layout, folds, theme, hovered link or the Ctrl key
  changed; a settled `ScrollAnimator` is no longer touched.
- **`InlineDecorationsTheme` is a per-editor component** (optional; the
  default applies without it) rather than a global resource.
- `Reflect` and `register_type` for `CompletionMenu`, `InlineDecorationsTheme`
  and the new tracker components.
- The char-width change and diagnostics logs are `debug!` instead of `info!`.

### Settings pruned

Settings nothing read are gone, so a setting that exists does something.

- **Deleted components:** `Minimap`, `StickyScroll`, `Find`, `Performance`
  (none were implemented) and `Wrapping`. Soft wrap is Bevy's `TextLayout`:
  the editor requires `TextLayout::no_wrap()`; insert `TextLayout::default()`
  (word-boundary breaking) to wrap to the editor's width, and set
  `TextWrap { width, indent_px }` for a fixed width or a continuation indent
  (in pixels). Continuation rows are no longer indented by default (they
  were indented one tab with `Wrapping`'s default `wrapping_indent: Same`);
  set `TextWrap::indent_px` for a hanging indent. Soft-wrapped editors
  still never scroll sideways to reveal the caret.
- **Deleted fields:**
  - `AutoEdit`: `auto_closing_comments`, `auto_indent_on_paste`,
    `format_on_type`, `format_on_paste`, `linked_editing`,
    `trim_auto_whitespace`.
  - `Misc`: `contextmenu`, `drag_and_drop`, `accessibility_support`,
    `mouse_style` (the text area's pointer is the text cursor; other
    cursor policy is the host's `EntityCursor`).
  - `ScrollConfig`: everything but `reveal_horizontal_right_padding`
    (with `ScrollbarConfig`; scrollbars are Bevy's `Scrollbar`).
  - `SelectionConfig`: `multi_cursor_modifier`, `merge_overlapping`,
    `column_selection`, `selection_highlight*`, `paste`
    (`MultiCursorPaste`),
    `occurrences_highlight_delay_ms`, `empty_selection_clipboard`,
    `double_click_selects_block`.
  - `Guides`: all but `indentation`.
  - `RenderSettings`: `render_control_characters`, `color_decorators*`.
  - `Suggest`: `quick_suggestions_delay_ms`, `snippet_suggestions`,
    `inline_suggest` (`InlineSuggest`), `code_lens`, `show_unused`,
    `show_deprecated`; `ParameterHints::cycle`; `Hover::{sticky, above,
    show_long_line_warning}`.
  - `LspConfig`: the completion and hover popup colours and sizes
    (`CompletionConfig::{window_width, window_background,
    selected_background, text_color, selected_text_color}`,
    `HoverConfig::{max_width, background_color, text_color, border_color,
    border_width}`); popup
    appearance is the styled layer's.
  - `EditorUi`: `select_on_line_numbers`, `show_gutter`, `placeholder`;
    `BracketConfig::colorization` (`BracketPairColorization`);
    `Folding::strategy`; `CursorLine::{border_alpha_multiplier,
    border_width}` (`border_thickness` is the one drawn).

### Colours are Bevy components

`EditorTheme` is gone. An editor's colours are the components Bevy already
has, plus one for the editor's own decorations, and everything not set
follows the text and background colours, so a light editor needs two
components.

- **Background:** Bevy's `BackgroundColor` on the editor (the `CodeEditor`
  marker requires a dark default). The editor no longer overwrites it.
- **Default text colour:** Bevy's `TextColor` (default near-white).
- **Caret and selection:** `bevy_instanced_text`'s `TextCursorColor` and
  `TextSelectionColor`; Bevy's `TextCursorStyle` wins when present, with
  its unfocused selection colour while the editor isn't focused.
- **Decorations:** `EditorDecorationColors` (line numbers, active line
  number, separator, indent guides and rulers, bracket match, fold band,
  whitespace, link underline). Each field is `Option<Color>`; `None`
  derives it from `TextColor` and `BackgroundColor` (perceptual mixes), the
  link a fixed blue.
- **Syntax:** `SyntaxColors` is a map from tree-sitter capture name to
  colour (`SyntaxColors(HashMap<String, Color>)`, `.with(capture, color)`;
  `Default` is the dark preset, `SyntaxColors::empty()` has no entries);
  a capture without an entry uses its nearest dotted parent's
  (`keyword.control` → `keyword`), then `TextColor`. It is optional: without
  one the editor uses `SyntaxColors::dark()` or `SyntaxColors::light()`,
  picked by the background's lightness (Oklab, above 0.6 is light).
- `BevscodePalettePlugin` maps tempera's palette onto these
  (`palette_to_editor_colors`): with it, the palette owns each editor's
  background, text colour, separator and line numbers (set on spawn and
  on every palette change). Leave it out to set them per editor.
- `PopupAnchor::theme` is removed.

### Span decorations

Diagnostics, links, the bracket underline and inlay hints are text
attributes now, not rectangles over the text: each is a layer of spans the
editor composes into the `LineStyles` the text view draws, so they follow
wrapping, folding, scaling and virtual text like the text does.

- `LineDecorations` (required by `CodeEditor`) holds an editor's span layers
  (`DecorationLayer::{Links, BracketMatch, Diagnostics, InlayHints,
  Custom(n)}`). A `DecorationSpan { line, bytes, style }` styles bytes of a
  buffer line with a `SpanStyle` (underline or squiggle and its colour,
  strikethrough, text colour, link target); `VirtualText { line, byte,
  span }` inserts text that isn't in the buffer. Write a layer with
  `set_layer_spans` / `set_layer_virtual_text` from a system in
  `DecorationSystems` (PostUpdate); layers compose in that order, a later
  one winning where two overlap. tree-sitter's runs are `SyntaxLineStyles`
  (`by_line`, and `covered`, the window it keeps styled: decorations on
  unhighlighted lines outside it aren't composed);
  `compose_line_styles` writes `LineStyles` from it and the layers.
- **Diagnostics** are `bevy_instanced_text`'s squiggle underline, coloured
  by severity. A zero-width diagnostic underlines its line's text.
- **Links:** the hovered link is an underline span carrying the URL (full
  colour while Ctrl is held).
- **Inlay hints** are the `InlayHints` virtual-text layer. They used to be
  spliced into the line styles in `Update`, before that frame's syntax
  styles were written, and were dropped on lines tree-sitter hadn't
  styled; both are fixed.
- **Bracket match:** `BracketHighlightStyle` is `Underline`, `Box`
  (default) or `Both`. The underline is the `BracketMatch` span layer; the
  box stays a rectangle outline. The filled `Background` style is gone;
  saved settings that say `Background` read as `Box`.
- `DiagnosticTokens::squiggle_alpha` and `squiggle_thickness` are removed
  (the text view draws the squiggle).

### Row decorations

The rectangles drawn behind and over the text are layers of one component,
the way span decorations are.

- `RowDecorations` (required by `CodeEditor`) holds `RowRect`s by
  `RowPlacement` (`Under` the text or `Over` it) and `RowLayer`
  (`CurrentLine`, `IndentGuides`, `Rulers`, `FoldBand`, `Selection`,
  `DocumentHighlights`, `Carets`, `BracketBox`, `Whitespace`, `Custom(n)`;
  later layers draw on top). Write a layer with `set_row_layer` from a
  system in `RenderingSet`; `compose_row_decorations` fills
  `TextUnderlays` and `TextOverlays` from it.
- **Current line:** the band behind the caret's line is drawn
  (`CursorLine::render_line_highlight` `Line` or `All`; it was never drawn
  before), coloured by the new `EditorDecorationColors::line_highlight`
  (default: the text colour at 5%). It covers every row of a wrapped
  line, once however many carets share it, from the text area's edge (not
  over the gutter), and isn't drawn under a selection.
- The selection producer no longer marks its layer changed on every run.

### Visible lines

- `VisibleLines` (required by `CodeEditor`, published after each layout):
  the rows the editor laid out, each with its buffer line, `y` and
  `height` (px from the editor's top edge), whether it continues a wrapped
  line, and whether a fold starts there or is folded. `rows_at(scroll_y)`
  moves them to a scroll newer than the layout; `first_row_of` and
  `line_at_y` look rows up. Parts beside the text draw from it.
- **Line numbers follow wrapping:** the number column has one row per
  visible row (blank where a wrapped line continues), so numbers no longer
  drift below a wrapped line. Before, it held one row per buffer line.
- Fold chevrons, glyph-margin icons and change bars are placed from
  `VisibleLines`; the gutter container spans the editor's full height.
- `GutterLayoutView` holds the editor's `VisibleLines`, `ScrollPosition`
  and `GutterConfig` (was font, line height, padding, layout).
- A plain `cargo run --example <name>` from the workspace root works again:
  `examples/wasm_lsp` (which turns on `bevscode/lsp`) is no longer a
  default member, so examples built without their `lsp` feature don't get
  bevscode's LSP layer without `LspPlugin`.

### Composable gutter

- The gutter is a set of parts the host places, each its own entity linked
  to its editor by `EditorPartOf(editor)` (the editor lists them in
  `EditorParts`): `LineNumbers { mode, min_chars }`, `FoldGutter`,
  `GlyphMargin { min_width }`, `ChangeBars { width }` and
  `GutterSeparator`, in `bevscode::gutter`. A part is a `Node`; put it
  anywhere beside the editor, leave one out, or spawn two. The plugin
  sizes each from its editor's font, line height and line count, gives it
  the editor's `RenderLayers`, and fills it from `VisibleLines`.
- `spawn_code_editor(commands, row, editor)` spawns the standard assembly:
  a row node holding the glyph margin, line numbers, fold gutter, change
  bars and a separator, then the editor filling the rest.
- Parts' tops are assumed level with the editor's (a row of stretched
  nodes, as `spawn_code_editor` builds, keeps them so).
- Pressing a `FoldGutter` toggles the fold beside it; pressing a
  `GlyphMargin` triggers `GlyphMarginClicked` on the editor; hovering any
  part sets the editor's `HoveredGutterLine`.
- An editor spawned without parts has no gutter (before, every
  `CodeEditor` drew one).

### Fold toggles

- Fold chevrons are Bevy `Checkbox`es (`bevy::ui_widgets`): `Checked`
  while the region is expanded, with the checkbox accessibility role. A
  primary click proposes `ValueChange<bool>` (`true` = expanded); the
  editor applies it to its `FoldState`, and the toggle's `Checked` follows
  the state. Other buttons don't fold. A pressed toggle hands focus
  straight back to the editor. Hovering a toggle sets the editor's
  `HoveredGutterLine` to its line.
  Needs Bevy's `CheckboxPlugin` (in `DefaultPlugins` and
  `UiWidgetsPlugins`); without it a press on a toggle still reaches the
  fold gutter, which toggles that line.
- `EditorPartOf` derives `FromTemplate`, so a `bsn!` scene can name the
  editor a part shows: `FoldGutter EditorPartOf(#editor)`.
- bevscode turns on Bevy's `bevy_ui_widgets` feature.

### tempera and resvg dropped

- bevscode no longer depends on `tempera` or `bevy_resvg`, and `bevy_markdown`
  left the `lsp` feature. The app no longer adds `TemperaPlugins`,
  `SvgPlugin` or `BevyMarkdownPlugin` for the editor.
- **LSP popups draw nothing** until the styled layer returns (design item
  20). Their state is unchanged: `CompletionMenu`, `LspHoverPopup`,
  `LspSignatureHelpPopup`, `LspCodeActionsPopup` and `LspRenamePopup` on
  the editor still fill as before, so a host can draw them from that
  state.
- **Popups take keys only while drawn:** a host that draws them inserts
  the `LspPopupsPresented` resource. Then a shown completion menu or code
  actions list takes Up/Down/Enter/Tab/Escape, signature help takes
  Escape and the rename field takes typing, as before. Without it, keys
  reach the editor (a menu nobody can see doesn't swallow Enter).
- A view drawing a popup sets `PopupLifecycleData::pointer_in_popup`
  while the pointer is over it (the deleted renderers did); the dismiss
  timer leaves it open meanwhile. `PopupLifecycleData::popup_entity` is
  removed; sticky hover follows `LspHoverPopup::is_visible`.
- The gutter icons are the same Iconoir icons, now pre-baked white PNGs
  (`assets/icons/*.png`, rebake steps in `assets/icons/README.md`)
  decoded at startup. Bevy's `png` feature is on.
- Editors keep their own colours: tempera's palette no longer overrides
  their background, text, separator and line-number colours.
- Document highlights are drawn by `lsp_ui::document_highlights_view`
  (moved from `lsp_ui_tempera`), in `RenderingSet`.

### Popup behaviours

- New `bevscode::popup` module (added by `CodeEditorPlugins` as
  `PopupBehavioursPlugin`): behaviours a popup needs beyond Bevy's widgets,
  for any provider and with no visuals:
  - `TextAnchor { offset }`: a zero-size node, child of an editor, kept at
    a character's left edge and its row's top, as tall as the row (where a
    caret there is drawn); hidden while the character isn't laid out or
    its parent isn't an editor. Put the popup under it with Bevy's
    `Popover`. Placed after the text is laid out, it moves its popup in the
    same frame as an edit or scroll.
  - `HoverIntent`: `want(bool)` from the owner; opens after `show_delay`,
    closes after `hide_delay`, never while the popup is `Hovered`;
    `HoverIntentChanged` reports each flip.
  - `ListController { list }` on the focused owner: `ListMove` (`Previous`,
    `Next`, `First`, `Last`; wraps, skips disabled rows; several per frame
    add up) moves a Bevy `ListBox`'s `ActiveDescendant` without focusing
    it (a `ListBox` only navigates while focused); `ListAccept` triggers
    Bevy's `Activate` on the active row.
  - `Dismiss` on a popup root: Escape while focus is in the popup or its
    owner editor, a pointer press outside it, or focus leaving both trigger
    Bevy's `RequestClose` on it, which bubbles up to the owner (who decides).
    Popups with `Display::None` or `Visibility::Hidden` are left alone.
- CI: the embedding harness runs an editor and a popup's behaviours with no
  render plugin (design D21).

### Diagnostics model

- New `bevscode::diagnostics`: an editor's `Diagnostics` (a list of
  `Diagnostic { range, severity, message, source, code }`, char ranges and
  bevscode's own `Severity`) is the one input its squiggles and gutter icons
  and bars draw from (design D15). Any provider fills it: the LSP adapter,
  or a host's own linter; underlines and gutter diagnostics now work
  without the `lsp` feature. `CodeEditor` requires `Diagnostics` and
  `DiagnosticColors`; `DiagnosticsPlugin` is in `CodeEditorPlugins`.
- `DiagnosticColors` moved to `bevscode::diagnostics` (still re-exported
  from `bevscode::settings` and the prelude, now without `lsp`), with
  `DiagnosticColors::of(severity)`.
- LSP: a published batch fills `Diagnostics` (converted from the negotiated
  encoding) and keeps the server's originals in `LspDiagnostics` for
  code-action requests; an edit or a server crash clears both. The
  `RenderValidationDecorations` setting now hides diagnostics in the views
  rather than dropping them, so code actions still see them.

### Fold ranges

- New `FoldRanges` (a list of `FoldRange { start_line, end_line, kind }`,
  required by `CodeEditor`): what can fold, as a provider found it,
  separate from `FoldState` (which regions are folded). The editor merges
  each new list into `FoldState`, keeping regions that still exist folded
  (design D15).
- `Folding::strategy` (`FoldingStrategy`, Monaco `editor.foldingStrategy`):
  `Auto` (default) uses tree-sitter for an editor with a grammar and
  indentation otherwise, so plain text and languages without a grammar
  fold now; `Indentation` always uses indentation; `Provided` runs no
  built-in provider, for a host or a language server's `foldingRange`.
  `indentation_fold_ranges` is public.
- Fixed: `Folding::imports_by_default` never applied; imports now start
  folded the first time an editor's ranges arrive.

### Inline annotations and range highlights

- New `bevscode::annotations`: an editor's `InlineAnnotations` (a list of
  `InlineAnnotation { offset, label, kind }`, char offsets,
  `AnnotationKind::{Type, Parameter, Other}`) are drawn as labels inside the
  line, the text after them shifting right, styled by
  `InlineAnnotationStyle` (design D15). The LSP adapter fills them from
  inlay hints; any other provider can.
- New `bevscode::highlights`: an editor's `RangeHighlights` (a list of
  `RangeHighlight { range, kind }`, char ranges,
  `HighlightKind::{Text, Read, Write}`) are drawn as bands under the text,
  coloured by `RangeHighlightColors`. The LSP adapter fills them from
  document highlights; a search or a same-identifier pass can too.
- Both draw without the `lsp` feature. `CodeEditor` requires the four
  components; `InlineAnnotationsPlugin` and `RangeHighlightsPlugin` are in
  `CodeEditorPlugins`.
- Edits move the offsets in `Diagnostics`, `InlineAnnotations` and
  `RangeHighlights` with the text they're on (`bevscode::char_offsets`),
  so a provider's marks stay put between its updates; the LSP adapter
  refreshes annotations and highlights only when the server answers.
- Range highlights are drawn on every row a wrapped line takes, not just
  its first.

### Highlight spans and links as provider inputs

- New `bevy_tree_sitter::HighlightSpans` (capture names over byte ranges,
  re-exported from the bevscode prelude with `HighlightRange`) and
  `overlay_highlights`: a provider's highlights for an editor (a host
  lexer, a language server's semantic tokens) are laid over tree-sitter's
  and coloured by the same `SyntaxColors`; an editor without a grammar is
  coloured by them alone (design D15). Copy-as-HTML uses them too. Edits
  move their byte ranges with the text.
- `LinkRanges` is a provider input: the URL scanner fills it while
  `Misc::links` is on and clears only what it found when turned off; the
  hovered-link underline and the hover/ctrl-click observers read whatever
  is there, so a host or a `documentLink` provider can fill it with the
  scanner off; edits move a provider's links, and turning the scanner
  off leaves links that are no longer the ones it found.

### Embedding harnesses for the headless crates

- `bevy_tree_sitter`, `bevy_markdown`, `bevy_lsp` (with `test-support`) and
  `bevy_instanced_text_editor` each gain `tests/embedding.rs`: the crate's
  plugin goes in first and its prerequisites after it, the app is built the
  way `App::run` builds it, and two instances run side by side (two parse
  targets, two documents with light and dark text, two language servers, two
  editors with light and dark `TextColor`). Each test checks that one
  instance's text, traffic and colour never reach the other.

### Syntax trees take edits

- `SyntaxTree::edit(InputEdit)` records a change to the source text. Call it
  for every edit, in order and through `bypass_change_detection`, before the
  source reports its new version. The next parse reuses the tree only when
  edits were reported; a version bump with none gets a full parse, so a host
  that never reports edits still gets a correct tree.
- Edits reported while a parse is running are replayed onto its result
  instead of being lost.
- `SyntaxTree::dirty_rows` is the rows the latest parse changed. Rows edited
  while that parse ran belong to the next one, and a full parse reports
  `None`.
- An edit of more than 64 KiB forces a full re-parse. The old tree is kept,
  shifted, until the new one lands.
- A grammar the parser can't load, or a parse that fails, logs a warning
  once per version instead of retrying every frame. It keeps the old tree,
  leaves `content_version` alone, and makes the next parse a full one.
- Edits are kept only while there's a tree or a parse to apply them to, and
  at most 1024 between parses (past that the next parse is a full one).
- Report edits in the same step that bumps the source's version, and report
  all of them once you report any.
- `futures-lite` is no longer a dependency.

### Syntax tree updates are events

- A landed parse triggers `SyntaxTreeUpdated { entity, changed_rows }` on
  its entity. `changed_rows` is the rows its edits touched, end exclusive,
  or `None` for a full parse.
- `Parsing` marks an entity while its parse runs.
- `SyntaxTree`'s fields are private: read them with `tree()`,
  `content_version()` and `tree_version()`.
- `ParseSet` is renamed `SyntaxParseSystems`.
- `Parsing` and `SyntaxTreeUpdated` are `Reflect` and registered by
  `TreeSitterPlugin`.

### Parse input is a component

- `ParseInput(Rope)` replaces `ParseSource` and `ParseSourceComp`. It is
  immutable: insert a new one per change; cloning a `Rope` shares its chunks.
  It requires `SyntaxTree`.
- Each insert is one input version (`SyntaxTree::input_version()`).
  `SyntaxTree::content_version()` is the input version the tree was parsed
  from: `Option<u64>`, `None` before the first parse. The tree is current
  when the two match.
- bevscode hands each buffer change to the parser as a `ParseInput`; its
  `Arc<RwLock>` buffer snapshot is gone.

### Bundled grammars under `grammars`

- `bevy_tree_sitter` no longer re-exports all of `arborium`. Each enabled
  `lang-*` feature adds a module under `bevy_tree_sitter::grammars`
  (`grammars::rust`, `grammars::python`, ...) with `language()` and
  `HIGHLIGHTS_QUERY` (for `typescript`, `tsx` and `cpp` a lazily built
  `String`: pass `.as_str()`). `bevy_tree_sitter::ts` is unchanged, and it
  and `grammars` are all that remains of arborium's surface; depend on
  `arborium` directly for anything else.

### bevy_markdown features

- Highlighting fenced code blocks with tree-sitter is the `tree-sitter`
  feature, and each bundled grammar is a `lang-*` feature that turns it on.
  All are on by default; `default-features = false` drops tree-sitter and
  its grammars.
- bevy_markdown enables only `bevy_ui`, `bevy_text`, `bevy_color` and
  `bevy_asset`. It no longer enables `bevy_render`, `bevy_core_pipeline`,
  `bevy_sprite`, `bevy_sprite_render` or `default_font`, so it pulls in no
  renderer and no font.

### Markdown is a model and a view

- `MarkdownDocument(Vec<Block>)` is the model: the parsed document,
  immutable, `Reflect` and `Clone`. A provider can insert one directly.
- `MarkdownSource(String)` is CommonMark text; each insert parses it into
  the entity's document.
- `Markdown` is the view, now a marker: it draws the entity's document.
  Inserting the view or a new document marks it `MarkdownStale`, and
  `MarkdownSystems::Rebuild` (`PostUpdate`, before UI layout) rebuilds each
  stale or re-themed view once per frame.
- `Block`, `Inline` and `InlineStyle` are `Reflect`; the new components are
  registered by `BevyMarkdownPlugin`. `spawn_markdown` takes `&[Block]`.

### Markdown code highlighting without tree-sitter

- `bevy_markdown` no longer depends on `bevy_tree_sitter`. Fenced code
  blocks are highlighted by `syntect` (pure Rust, the default `syntect`
  feature), or by any `CodeHighlighter` the host plugs in.
- `CodeHighlighter::highlight` returns `CodeSpan { range, token }`: token
  names (`keyword`, `string`, `function.method`, ...), not colours. The
  view's `CodeColors` component maps them to colours by their first segment.
- `MarkdownHighlighter` is a component on each view (required by
  `Markdown`), not a resource. It wraps a highlighter and caches its
  results; the default is a shared `SyntectHighlighter`, or `NoHighlight`
  without the feature.
- Highlighting runs on the `AsyncComputeTaskPool`. A block not yet in the
  cache is drawn plain and recoloured when its task finishes, in the new
  `MarkdownSystems::Highlight` set. A rebuilt view (a theme change, a
  re-inserted document) is coloured at once from the cache. Each highlighter
  runs one task per distinct block and at most `MAX_IN_FLIGHT` at once, so
  a block that changes every frame waits instead of queueing a task per
  frame. Without `TaskPoolPlugin`, blocks are highlighted on the main
  thread.
- `spawn_markdown(parent, blocks, &MarkdownTheme, &MarkdownHighlighter)`:
  `MarkdownTheme` borrows the five theme components together.

### Markdown block markers, tables, task lists and images

- Each block node a `Markdown` view spawns carries a marker from
  `bevy_markdown::blocks`: `Heading { level }`, `Paragraph`,
  `CodeBlock { lang }`, `Quote`, `List { start }`, `ListItem { checked }`,
  `TaskCheckbox`, `Rule`, `Table { columns }`,
  `TableCell { row, column, header }` and `ImageBlock { src, title, alt }`.
  All are `Reflect` and registered; they are not in the prelude.
- GFM tables are parsed (`Block::Table`) and drawn as a CSS grid with
  column alignment; short rows are padded.
- GFM task lists are parsed (`ListEntry::checked`) and drawn with a
  checkbox node (Bevy's `Checked` when ticked) instead of a bullet.
- Ordered lists keep their start number (`Block::List { start }`).
- A tight list item's text, emphasis and links stay one paragraph; each
  run was its own block before.
- Images are parsed (`Inline::Image`). An image on its own line becomes an
  `ImageBlock` node showing its alt text (a linked image keeps its
  `MarkdownLink`); the crate loads nothing, and a host
  swaps in an `ImageNode` from an `On<Add<ImageBlock>>` observer. An image
  among text is drawn as its alt text.

### Markdown sizes from the view's `TextFont`

- A `Markdown` view takes its body font and size from its own `TextFont`
  and its line height from its `LineHeight` (both required; 1.4× by
  default). Headings are `HEADING_SCALES` multiples of that size in the
  same unit, so a `FontSize::Rem` document follows `RemSize`.
- Margins and padding are `Val::Em`; every spawned node carries the
  `TextFont` of its scale, so they resolve against it. Borders and rules
  stay in pixels.
- Changing the view's `TextFont` or `LineHeight` rebuilds it.
- `MarkdownSpacing` and `MarkdownScales` are removed: restyle a kind of
  block through its marker instead. `MarkdownFonts` loses `body` (now the
  view's `TextFont::font`), and `mono` is a `FontSource`.

### Markdown colours from the view's `TextColor`

- The dark palette is gone. A `Markdown` view requires Bevy's `TextColor`
  and derives its colours from it: `MarkdownColors` fields are
  `Option<Color>` overrides, and unset ones are tints of the text colour
  (`MarkdownColors::resolve(text) -> MarkdownPalette`); the link is a blue
  for the text's lightness.
- `CodeColors` is optional: without it, `CodeColors::dark()` or
  `CodeColors::light()` applies, picked by the text colour's Oklab
  lightness (above 0.6 is light text). Removing it rebuilds the view.
- Changing the view's `TextColor` restyles it.
- Inline code keeps the text colour on a `TextBackgroundColor`, instead
  of drawing its text in the background colour.

### Markdown links and span styles

- `MarkdownLink` is now `LinkTarget`, on each link span (and linked
  `ImageBlock`). With the new default `picking` feature, clicking a link
  fires `LinkClicked { entity, span, href }`, an `EntityEvent` that bubbles
  from the span to the view (`span` stays the clicked span); the crate
  opens nothing. Bevy's UI picking already targets the span under the
  pointer, so the observer just reads its `LinkTarget`.
- Links are `Underline`d. GFM strikethrough is parsed and drawn with
  `Strikethrough`; as on GitHub, a tight single-tilde pair (`~x~`) strikes
  too (`~5s` with a space after does not).
- Bold and italic runs set `TextFont::weight` / `style`, so a font family
  or variable font picks its faces; a `MarkdownFonts` face handle, when
  set, is used as is.

### The editor crate is `bevy_code_editor`

- The unstyled code editor crate is renamed `bevscode` → `bevy_code_editor`
  (design D8), freeing `bevscode` for the styled layer on Feathers. Code,
  features and behaviour are unchanged.

### The styled `bevscode` crate

- New `bevscode` crate: the styled layer on Bevy's Feathers (design D5),
  for the editor and markdown views (the terminal joins in item 25).
  - `bevscode::tokens`: `bevscode.editor.*`, `bevscode.diagnostic.*`,
    `bevscode.syntax.*` and `bevscode.markdown.*` design tokens.
  - `extend_dark_theme(&mut ThemeProps)` / `dark_theme()`: Feathers' dark
    theme with them (dark presets; a light theme sets its own syntax tokens
    or none). Control flow has its own token (`bevscode.syntax.control`),
    so one keyword token keeps the light preset's purple `if`. Editor background and text follow Feathers' pane
    surface and text. Decoration and markdown accent colours stay derived.
  - `ThemedEditor` / `ThemedMarkdown`: mark a widget and `BevscodePlugin`
    writes the theme's colours into it. This happens on a theme change, on
    marking, and when its `ThemeContext` changes or goes. A token the theme lacks
    falls back to the widget's own colour (`theme_color`), not Feathers'
    fuchsia.
  - `code_editor()` / `markdown(source)`: scene functions (`spawn_scene`)
    for a themed editor with its gutter, and a themed markdown view.
  - `ThemedBackground { token, fallback }`: a node background from a token
    with a fallback; the editor scene's row uses it, so the gutter sits on
    the editor's colour.
  - `BevscodePlugin` adds no other crate's plugins. It inits an empty
    `UiTheme` when Feathers isn't there, so a theme inserted later applies.
- A layering test (`cargo metadata --no-deps` and `Cargo.lock`) keeps Feathers out of every crate but
  `bevscode`, and keeps tempera, `bevy_resvg` and `bevy_ui_text_input`
  out of the workspace.
- `CodeEditor` derives `Clone`, `Copy` and `Debug`, so scenes can hold it.

### Gutter visuals in `bevscode`

- The editor's fold toggles and glyph-margin icons have no visuals in
  `bevy_code_editor` (design D21). They are placed, sized nodes that carry
  what a view needs: `GutterFoldChevron { line, color }` (still a
  `Checkbox`, `Checked` while expanded) and
  `GutterIcon { line, kind, color }`, with
  `GutterIconKind::{Glyph(GlyphKind), Deleted}`.
- `bevscode::BevscodePlugin` draws them. Icons are the embedded Iconoir
  PNGs, which moved from `bevy_code_editor/assets/icons` to
  `bevscode/assets/icons`. The chevron turns with `Checked` over
  `gutter::CHEVRON_TURN` (120 ms, cubic ease-out, retargeting from its
  current angle; a toggle reused for another line snaps to it).
- `IconAtlas` moved to `bevscode::gutter::IconAtlas`; `handle_for` takes a
  `GutterIconKind`.
- Change bars stay in `bevy_code_editor`. They are rectangles in a colour
  the host supplies, like the squiggles, so there is nothing for a styled
  layer to add.
- `bevy_code_editor` no longer needs Bevy's `png` feature.

### The LSP layer is `bevy_code_editor_lsp`

- `bevy_code_editor`'s `lsp` and `fuzzy` features are gone (design D14).
  Everything they compiled in is now the `bevy_code_editor_lsp` crate:
  `lsp_ui`, `completion`, the LSP commands (now `commands`), `LspConfig`
  and `Suggest` (now `settings`), and `EditorLspPlugin`. `bevy_code_editor`
  no longer depends on `bevy_lsp`, `lsp-types` or `serde_json`.
- `CodeEditorPlugins` no longer adds `EditorLspPlugin`; the app adds it
  next to `bevy_lsp::LspPlugin`.
- New `input::queue_filter::FocusedQueueFilter` set, so parts outside the
  crate can order against the focused editor's queue filter.
  `input::mouse::hit_to_local_px` and `plugin::require_plugin` are public.

### Popup views in `bevscode`

- New `lsp` feature on `bevscode`: views of `bevy_code_editor_lsp`'s
  popups, in `bevscode::popups`. The completion menu, hover card,
  signature help, code actions list and rename field are drawn from the
  adapter's state on the editor (`CompletionMenu`, `LspHoverPopup`,
  `LspSignatureHelpPopup`, `LspCodeActionsPopup`, `LspRenamePopup`).
- Each card (`PopupCard`) is a child of a `TextAnchor` on the editor,
  placed by Bevy's `Popover`, unclipped (`OverrideClip`) and above other
  UI (`GlobalZIndex`). It is rebuilt only when what it shows changes; a
  hover card doesn't rebuild as the pointer moves over the same word, and
  a list's selection moves without rebuilding its rows. A card taller
  than 320 px scrolls with the wheel.
- Rows (`PopupRow { index }`) trigger `ApplyCompletion` /
  `ApplyCodeAction` on a primary click. Presses, moves and scrolls on a
  card don't reach the editor. The pointer on a hover card keeps it open
  (entering and leaving it set the adapter's
  `HoverLifecycle::pointer_in_popup`).
- Signature help shows the active parameter in `TEXT_MAIN` and the rest in
  `TEXT_DIM`. Parameters given by name are found in order after the
  opening parenthesis; those given as label offsets are read as UTF-16.
- `BevscodePlugin` with `lsp` inserts `LspPopupsPresented` and asserts
  Bevy's `PopoverPlugin` at startup. New set `BevscodeSystems::Popups`
  (`PostUpdate`, after the editor's `AfterEditSet`, before the theme sync
  and UI layout).
- New `ThemedText` and `ThemedBorder` beside `ThemedBackground`: a token
  with a fallback, for `TextColor` and all sides of `BorderColor`.
- The examples' `lsp` feature turns on `bevscode/lsp`, so their popups are
  drawn and take keys.

### The completion menu is the editor's

- `CompletionMenu`, `CompletionEntry` and its kinds, `CompletionFilter`
  with its matchers, `WordCompletion` and `CompletionAccepted` moved from
  `bevy_code_editor_lsp::completion` to `bevy_code_editor::completion`
  (design D13, D15). So did the commands `RequestCompletion`,
  `ApplyCompletion` and `DismissCompletion`, to
  `bevy_code_editor::input::commands`.
- New `completion::CompletionPlugin` in `CodeEditorPlugins`. It opens the
  menu, follows the typed word, closes it on blur or `DismissCompletion`,
  and accepts entries. Buffer-word completion (`WordCompletion`) now works
  with no language server, but the editor maps no keys to the menu: the
  app binds `RequestCompletion`, `ApplyCompletion`, `DismissCompletion`
  and the selection (`CompletionMenu::select_next` and kin) itself.
- An accepted snippet is left in the new public `PendingSnippet` for a
  tabstop session to take up. The adapter's session does; one nobody
  claims is dropped once its edit has applied.
- `CompletionMenu` no longer requires `LspConfig` in the editor crate. The
  adapter adds that requirement when it is used.
- `bevy_code_editor` has the `fuzzy` feature again (`FuzzyMatcher`).
  `bevy_code_editor_lsp/fuzzy` passes through to it.
- `EditorLspPlugin` names `CompletionPlugin` at startup if it is missing.
- Still in the adapter: opening the menu after typing (`Suggest`), the
  menu's keys (with `LspPopupsPresented`), and the tabstop session.

### `bevsterm` is `bevy_terminal_emulator`

- The terminal crate is renamed `bevy_terminal_emulator` (design D8),
  following Bevy's naming for unstyled widgets. Code paths are unchanged
  but for the crate name.
- `TerminalPlugin` adds no other crate's plugins, and `TerminalPlugins` no
  longer adds `bevy_instanced_text`'s atlas, layout and render plugins. The
  app adds Bevy's `InputFocusPlugin` and `InputDispatchPlugin` (in
  `DefaultPlugins`), `InstancedTextPlugins` (its layout and atlas plugins
  are checked; the render plugin isn't, for headless apps) and
  `InstancedTextWidgetsPlugin::<String>`. A missing one is named when the
  app starts. `TerminalPtyPlugin` checks for `TerminalPlugin` in `finish`,
  so the two can be added in either order.
- The terminal no longer registers `bevy_instanced_text`'s types for
  reflection; that crate does.
- **Fixed:** `TerminalExited` is written when the shell exits, once, even
  while a background job keeps the PTY open (a thread waits on the child).
  It carries `exit_code: Option<u32>`; the `status` field and
  `ExitStatusReflect` are gone. (B5) Despawning a terminal no longer
  waits for its PTY to close.
- **Fixed:** a PTY or shell that fails to start no longer despawns the
  host's entity. It writes `TerminalSpawnFailed` as before and leaves the
  new `TerminalSessionFailed { error }` on the entity, so the spawn isn't
  retried every frame; remove it to try again. (B6)
- The unused `leafwing-input-manager` dependency is gone.

### The terminal is a screen, a session and a view

- The terminal's one fused component is split in three (design D18):
  `TerminalScreen { vt, size, alerts }` is the VT model (grid, scrollback,
  modes, size, and its title/bell/cwd notifications); `TerminalSession
  { input, output }` is the byte transport (the writer input goes out
  through, and the bytes to feed the screen); `TerminalView` (was
  `BevyTerminal`) draws the screen on its entity and requires the same
  components as before, so a terminal is still one spawn.
  `TerminalEventChannel` is merged into `TerminalSession`.
- `TerminalScreen::new(size, config, writer)` makes a screen and the
  shared writer for its session, so a WebSocket or replay transport needs
  no PTY and no wezterm calls. The old docs example built an alerts channel
  nothing fed; the screen now keeps the VT's own.
- The PTY backend leaves a view alone when the host gave it a screen or a
  session of its own.
- No behaviour change otherwise. Not split yet: the view still carries
  the mirrored screen state (`TerminalShellInfo`, `TerminalInputMode`,
  `TerminalGridSnapshot`, `TerminalBlockState`), and a view always shows
  the screen on its own entity (D18's `target` waits for a second view).

### The terminal reads no window

- The terminal sizes its grid from its own node
  (`ComputedNode::inverse_scale_factor`), not `PrimaryWindow`, so it works
  on any render target, in a second window, and headless.
- **Fixed:** a fractional scale factor (1.5) was truncated to 1. The VT's
  pixel sizes are now physical, like xterm's, and its `dpi` is 72 × the
  scale factor, the basis wezterm's cell-size report divides by. A change
  of scale factor alone updates the size and the PTY's window size; the VT
  grid is resized only when its columns or rows change, so a running
  tmux or vim keeps its scroll region. (B8)
- `TerminalView` requires an I-beam `EntityCursor`
  (`bevy::picking::cursor`); the host's `CursorIconPlugin` (or Feathers)
  shows it on hover. Tab order and the accessibility node come from
  `bevy_instanced_text`'s `SelectableText`, as before.
- New embedding harness (`crates/bevy_terminal_emulator/tests/embedding.rs`):
  `TerminalPlugins` first, prerequisites after, no window; output fed
  through a host session reaches the view, and a `TerminalScreen` is
  tested alone.

### The PTY is a component; no default shell

- The native PTY behind a terminal (child, reader and waiter threads, PTY
  master) is a private `PtyHandle` component on the terminal instead of an
  entry in the `TerminalEventLoopRegistry` resource, which is gone.
  Despawning the terminal, or removing its `TerminalView`, drops it.
- **Fixed:** despawning a terminal no longer waits for its shell to exit.
  The hang-up portable-pty sends is only `SIGHUP`, and the waiter thread
  was joined on the main thread, so a shell that ignores it (or a child
  that traps it) stalled the frame until it exited. Now a detached thread
  hangs up and, if the shell hasn't exited a second later, kills it
  (`SIGKILL`); a shell that already exited isn't signalled. (B7)
- No default shell (design D9): `TerminalConfig::shell` is the app's
  choice. Without one the PTY doesn't open, and the terminal gets
  `TerminalSpawnFailed` and `TerminalSessionFailed` saying to set it. An
  unset `cwd` is the app's working directory (it was `$HOME`); an empty
  shell counts as none, and an unreadable working directory fails the
  spawn rather than falling back to `$HOME`.
- Per-terminal caches are components instead of systems' `Local` maps.
  **Fixed:** `TerminalScrollFollowChanged` could be written again for an
  unchanged value (the old map forgot terminals that didn't change that
  frame).

### Terminal events target a terminal

- The terminal's 21 messages are `EntityEvent`s naming the terminal
  (`entity`, as before), like the editor's. Observe the outbound ones —
  `TerminalReady`, `TerminalSpawnFailed`, `TerminalExited`,
  `TerminalTitleChanged`, `TerminalBell`, `TerminalCwdChanged`,
  `TerminalBlockFinished`, `TerminalBlockSelected`,
  `TerminalScrollFollowChanged` — with `app.add_observer(|ev: On<…>| …)`
  or on the terminal entity. Send the inbound ones — `TerminalWriteBytes`,
  `TerminalRunCommand`, `TerminalResize`, `TerminalScrollTo{,Top,Bottom}`,
  `TerminalClear`, `TerminalCopySelection`, `TerminalPaste`,
  `TerminalKeyInput`, `TerminalSendSignal`, `TerminalFocus` — with
  `commands.trigger(…)`. They act when the commands are applied, not in
  the next `TerminalApplyStateSet`.
- The `handle_*` systems are `on_*` observers (`clipboard::on_paste`, …);
  `input::TerminalInputWriters` is gone.

### Terminal input, command blocks and palette

- `TerminalInput` marks a view that takes keyboard input (typed keys and
  the platform copy/paste shortcuts). `TerminalView` requires it, so a
  terminal is interactive as before; remove it for a read-only view (a
  replay, a log); its copy shortcut still works. The `Terminal*` events
  act either way.
- `encode_key(KeyCode, &Key) -> Option<backend::KeyCode>` is the pure
  Bevy-to-VT key mapping (with the modifiers it becomes a
  `TerminalKeyInput`). The bytes still come from the screen: they depend
  on modes wezterm keeps private (application cursor keys, newline mode,
  modifyOtherKeys).
- `TerminalBlockState` → `CommandBlocks`, and it is opt-in: insert it on
  the terminal to have OSC 133 blocks extracted, `TerminalBlockFinished`
  triggered and blocks selectable by click. A terminal without it no
  longer asks the VT for its semantic zones every frame. Blocks already
  finished when it is inserted aren't reported.
- `TerminalColorPalette` → `TerminalPalette` (xterm's colours by default).

### Terminal theme tokens

- bevscode has `bevscode.terminal.*` tokens: `bg`, `text`, `caret`,
  `selection` and the 16 `ansi.*` colours (`tokens::TERMINAL_*`).
  `extend_dark_theme` sets them: background and text follow Feathers'
  pane surface and text, the selection is the accent, and the ANSI colours
  are xterm's (the terminal's own defaults).
- `terminal_colors(&UiTheme, SurfaceLevel) -> TerminalColors` reads them
  (`None` where the theme lacks one). bevscode doesn't write the
  terminal's components: `bevy_terminal_emulator` isn't published, so a
  dependency on it would keep bevscode off crates.io. The app copies the
  colours in; `examples/support/terminal_theme.rs` is the system, and the
  `terminal_editor` example uses it with `bevscode::dark_theme()`. It
  follows theme changes, new terminals and their surface context
  (`ThemeContext`), and leaves alone colours a terminal lacks.
- **Fixed (terminal):** changing a terminal's `TerminalPalette`, `TextColor`
  or `TerminalDefaultBackground` recolours the text already on screen.
  The styled lines were cached by the screen's sequence number alone, so
  only lines written afterwards took the new colours.

### The bevscode app

`apps/bevscode` is the IDE: package `bevscode_app`, binary `bevscode`
(`cargo run -p bevscode_app -- [PATH]`). It holds the policy the widget
crates leave to an app:

- **Keymap** on leafwing-input-manager 0.22 (keyboard only): VS Code's
  default keys for save, go to line, multi-cursor, folding, delete line and
  the LSP commands, sent to the focused editor; Ctrl+` moves focus between
  the editor and the terminal.
- **Files:** `bevscode PATH` opens a directory as the workspace or a file in
  it (a missing path or a flag prints usage); save writes the buffer through
  a temporary file renamed over it, and tells the language server; go-to-definition
  into another file opens it at the definition (refused while the editor has
  unsaved changes); the part of a workspace edit no open editor holds is
  written to disk (text edits, create, rename, delete) and
  `workspace/applyEdit` is answered.
- **Language servers** by extension (rust-analyzer, clangd, pyright), one
  per language, started when a file of that language first opens (and again
  after one crashes or isn't found); grammars
  for Rust, C, Python and TOML.
- **Shell** `$SHELL` (PowerShell on Windows) started in the workspace.
- **Window and theme:** a themed editor over a terminal panel,
  `bevscode::dark_theme()`, the terminal coloured from its tokens.

`WidgetPlugins` adds the widgets, `PolicyPlugin` the policy with no layout,
and `IdePlugin` both plus the layout.

### Examples share `examples_common`

The examples' shared code is a crate, `examples/common` (`examples_common`),
instead of files included through `#[path]`:

- `ExamplePlugins` (the editor, its prerequisites, bevscode's gutter visuals
  and the examples' keys; with the `lsp` feature, the language-server
  adapter and its keys), `default_plugins(title, size)`, `spawn_camera`,
  `spawn_editor`, `fira_mono` and `PerfOverlayPlugin`.
- `keymap`, `lsp_keymap` (`lsp`), `open_link` (not on the web),
  `language_service` (`lsp`, not on the web) and `terminal::{user_shell,
  theme_terminals}` (`terminal`).

`wasm_lsp` uses it too. `editor_perf_screenshot` is merged into `editor_perf`,
as `--screenshot [PATH]`. The examples no longer depend on `bevy_egui` and
`armas`, which none of them used.

### Scenario examples

New examples, each about one way to host the widgets: `editor_min` and
`terminal_min` (the plugins each needs, listed), `panel` (an editor over a
terminal in a host's flex layout, F6 moving focus with Bevy's
`TabNavigation`), `two_windows`, `render_to_texture`, `host_input` (the
host's keys gated on `InputFocus`), `feathers_host` (bevscode's scene next
to Feathers controls; the app adds the prerequisites Feathers doesn't) and
`light_host` (a light theme without bevscode's tokens, showing the derived
fallback colours).

### Visual pass

- Examples take headless screenshots: with `BEVSCODE_SCREENSHOT=out.png`
  (and `BEVY_ASSET_ROOT=examples` when running the binary directly),
  `examples_common::default_plugins` runs without winit, renders the
  primary window's cameras into an image, captures it with Bevy's
  `Screenshot::image` after `BEVSCODE_SCREENSHOT_FRAMES` frames (default
  120), saves it and exits. Retargeted cameras are marked
  `IsDefaultUiCamera`, since Bevy UI falls back only to window cameras.
- Fixed: `spawn_code_editor` left the editor without its background.
  `Node` requires a transparent `BackgroundColor`, and it was spawned
  before `CodeEditor`, whose required dark background then never applied;
  the editor showed whatever was behind it.
- Gutter parts take their editor's background (separators keep the
  separator colour), so the gutter reads as part of the editor over any
  host background.
- `editor_multi` and `terminal_editor` are one camera and a flex row. Their
  camera-per-pane layouts put every pane on the highest-order camera's
  viewport (UI nodes ignore `RenderLayers`), overlapping.
- `light_host` assigns the editor's background and text tokens to its
  light pane surface and text; with none of bevscode's tokens the editor
  kept its own dark colours. It now shows Rust in the light syntax preset.
- `text_input` sizes and focuses its field and starts with text (it laid
  out empty); it uses `default_plugins`.
- `host_input` keeps its status label in the right half, beside the editor.

### Embeddable web editor

- New app `apps/bevscode_web`: bevscode as a web code editor that a page
  embeds the way it would CodeMirror or Monaco. `new BevscodeEditor(element,
  { text, language })` mounts an editor that fills the element; `text` gets
  and sets the text, `onChange` hears the user's edits (not `text = …`),
  `setLanguage`, `focus` and `destroy`. One Bevy app serves every editor on
  the page, each in its own window bound to a canvas. `build.sh [webgl2|webgpu]`
  builds it, `web/index.html` is a demo and `web/smoke.mjs` checks it in
  headless Chrome. The WebGL2 build draws one editor per page at a time
  ([bevy#20453](https://github.com/bevyengine/bevy/issues/20453)); the
  `webgpu` build draws several but doesn't take keyboard input yet. The
  crate's README has the measurements (35 MB of wasm, 7.2 MB gzipped) and
  the gaps.
- Fixed: a press on the gutter cleared the editor's focus. Bevy's
  click-to-focus request from a gutter part bubbled up to the window, which
  clears focus; the gutter now focuses its editor.

### Widgets compose in `bsn!`

- Every widget can be written in a `bsn!` scene. `TerminalView` and
  `TextEditor` derive `Clone` (and `Copy`, `Debug`), which `bsn!` needs.
- `TextSource("…")` (`bevy_instanced_text_editor`, in the editor's
  prelude) loads an editor's or text input's text: each insert replaces
  the text, as a `CodeEdit::SetText` that frame.
- `GrammarName("rust")` (`bevy_tree_sitter`) sets an entity's grammar to a
  bundled one, and removing it removes the grammar.
  `grammars::by_name(name)` builds one; `grammars::NAMES` lists those the
  build bundles.
- `bevy_code_editor::gutter::code_editor(editor)` is the standard editor
  row as a scene, the same assembly as `spawn_code_editor`, with a test
  keeping the two alike. `editor` adds to the editor: its text, grammar,
  settings, a `Node` patch. `bevscode::code_editor(editor)` is it themed.
- The app's layout, terminal included, is one `bsn!` scene, and its
  language table names grammars instead of building them. The examples
  and the web app name grammars too.
- `apps/bevscode/tests/scenes.rs` composes the widgets in scenes: two
  themed editors with their own text, grammar and gutter; a gutter part
  placed elsewhere in the tree; a terminal and a text input; markdown
  beside an editor.

### The styled terminal

- New crate `bevscode_terminal` (unpublished, like the terminal):
  bevscode's styling for `bevy_terminal_emulator`. `ThemedTerminal`
  colours a terminal from the theme's `bevscode.terminal.*` tokens in its
  surface context, through `BevscodeTerminalPlugin`, and
  `terminal(config)` is a themed terminal scene. A published `bevscode`
  can't depend on the terminal, whose wezterm crates aren't on crates.io.
- The theme-to-terminal system it holds replaces the two copies in the
  app and `examples_common`. It colours only terminals marked
  `ThemedTerminal`; the app's terminal comes from the scene.
- The layering test lists the styled crates (`bevscode`,
  `bevscode_terminal`) that may depend on Feathers.

### Style pass

Compared with VS Code, Zed and CodeMirror 6 in headless screenshots.

- Derived tints look as strong as they're meant to. Bevy blends in linear
  light, so the caret line's 5% band showed as a 25% grey (`#404040` on
  `#09090b`); `bevy_code_editor::settings::tint(background, foreground, t)`
  solves the colour and alpha so the drawn result is the perceptual mix,
  and the band now shows as `#121214`. The line highlight, fold background,
  bracket match and whitespace use it. Its alpha is at least
  `MIN_TINT_ALPHA` (0.25), because `bevy_instanced_text` discards quads
  under 1%; a fainter tint takes a colour nearer the background instead.
- No line between the gutter and the text unless one is set: an unset
  separator is the editor's background (it was a 12% mix of the text).
- Rows are 1.4× the font apart in `bevscode::code_editor`
  (`bevscode::LINE_HEIGHT`, 19.6 px for 14 px text, near VS Code's 19 px); Bevy's
  default, which the unstyled editor keeps, is 1.2×. The editor's own scene
  can set another `LineHeight`; bundles add `bevscode::LINE_HEIGHT` (the web
  editor and `terminal_editor` do).
- bevscode's dark theme: the selection is the accent at 35% as it looks
  over the pane (the same correction), in the editor and the terminal.
- Popup cards have Feathers' menu shadow, and their rows more room
  (8×3 px padding, 3 px corners).
- `terminal_editor` themes its editor as well as its terminal, so the two
  panes match.

### Web editor input, and a click between gutter parts

- A press on the gutter's row (the entity holding an editor and a part
  linked to it) outside every part and the editor focuses the editor
  (`focus_editor_from_row`, in `GutterPlugin`); other containers are left
  alone. The parts' hit
  tests leave out their shared edges, so the pixel column where two parts
  meet belonged to the row, and a click there cleared focus. The web smoke
  test's click at x = 80 hit exactly that column (the fold gutter ends and
  the change bars start there).
- The `webgpu` build of `apps/bevscode_web` takes typing, in every editor
  on the page. What looked like input not reaching it was the test
  browser: headless Chrome with ANGLE's SwiftShader destroys WebGPU devices
  after their first frame, and Bevy stops updating. The smoke test now
  renders on SwiftShader's Vulkan, counts Bevy's `ERROR` log lines as page
  errors, and checks typing in both builds and into a second editor.

### Language server interaction

Found by driving an editor against rust-analyzer headlessly, step by step
(diagnostics, completion, signature help, hover, code actions, rename).

- Every file opened into an editor with a server was in the server's copy
  twice. Hosts queue the file's `SetText` and call `attach_lsp` with the
  same text in one frame (the app, `editor_lsp`); the edit lands after
  `didOpen` and went out as an insertion of the whole text. An edit that
  replaces the whole text now goes out as the whole document.
- Signature help never showed. Asked for on `(` in `PostUpdate`, before the
  editor emitted the edit, so the request reached the server ahead of the
  `(`. It's now asked for after `EditorSystems::Emit`, and
  `LspDidChangeBatcher::flush_before_request` writes the `didChange` itself
  (new `bevy_lsp::LspDocument::send_changes`) rather than leaving it to the
  next frame's flush, which a request written outside `Update` went ahead
  of.
- Inlay hints were asked for every frame: the range ended one line past
  the text, the server refused it, and a refused request asked again on
  the next frame. The range ends where the text does, and a refused
  request waits for the next change, or two seconds
  (`INLAY_HINT_RETRY`).
- Code actions: the client didn't declare `codeActionLiteralSupport`, and
  rust-analyzer answers such clients with nothing.
- Hover cards were empty boxes: no app added `BevyMarkdownPlugin`.
  `BevscodePlugin` now checks for it when the app starts, and the app, the
  web editor and the examples add it. An empty answer opened a card that
  stayed; now it hides the hover. The card shows the diagnostics under the
  pointer above the answer, as Monaco does.
- `bevy_markdown`'s view stacks its blocks: `Markdown` requires a column
  `Node` (`Markdown::node()`); it was a row, so a hover's code blocks and
  paragraphs sat side by side.
- Popup cards are as tall as what they show. Under a caret-wide anchor, a
  card's height was worked out with its text wrapped as narrow as it goes;
  the card is now in a frame as wide as a card may get (480 px), which
  `Popover` places.

### Language server style

Popups and the gutter compared against Monaco, from screenshots of an
editor driven against rust-analyzer headlessly.

- Popup cards use the editor's font (the editor's `TextFont`), so code in
  a hover or completion row matches the text and shows no missing-glyph
  boxes; a card is rebuilt when the editor's font changes.
- Completion rows show the label, the label's detail dimmed after it
  (`(as Clone)`), and the type at the end, clipped when long; the list is
  at least 320 px wide. `CompletionEntry` has `label_detail` and
  `description`, filled from the server's `labelDetails`, which the client
  now declares support for (rust-analyzer otherwise joins them onto the
  label).
- The wheel over a long completion list scrolls it (it did nothing: the
  card holds only the rows on screen), leaving the selection where it is,
  as VS Code does; new `CompletionMenu::scroll_by`.
- Hover markdown sets its code in the editor's font with no code
  background; the active parameter of a signature is bold and underlined.
- Rename starts with the name under the caret, selected, as Monaco does
  (rust-analyzer's `prepareRename` answers with a range only): typing
  replaces it, Backspace clears it, and the field keeps its height while
  empty. A caret follows the name once it isn't selected.
- Inlay hints keep the padding the server asks for: a parameter hint no
  longer runs into its argument (`k: "p"`).
- Diagnostics stay out of the gutter by default, as in VS Code: squiggles
  and the hover show them. `RenderSettings::diagnostic_glyphs` and
  `diagnostic_bars` bring back the glyphs and the line bars.
- bevscode's icons are 32 px, baked from the SVGs, so they stay sharp on
  a 2x display.

### The app says when a language server isn't running, and runs headless

The app was driven headless against rust-analyzer, by script, with real
keys and pointer input; on this machine's default toolchain, which has no
rust-analyzer, it showed nothing at all.

- A status bar under the panels shows the open file's language server
  (starting, running, or not running and why), the caret's line and
  column, and the file's language. A server that can't start says what it
  printed: `rust-analyzer isn't running: error: Unknown binary
  'rust-analyzer' in official toolchain 'stable-…'`.
- `bevy_lsp::LspServerCrashed` carries the server's last lines on stderr
  (`stderr`), kept by the stdio transport (`TransportHandle::stderr`, a
  `StderrTail`). The crash said only "exited unexpectedly"; the reason was
  in the debug log. The stdio transport's `exited` now waits (up to half a
  second) for stderr to be read to its end, so lines printed just before
  the exit aren't lost to the race with the exit status.
- A server crash despawned the app's editor: the crash also reaches each
  document attached to the server, and the app despawned whatever entity
  it named. It now handles only its own clients. A server that rejects
  `initialize` is reported the same way (it showed as starting for ever).
- The app's layout fits its window: the column was at least as tall as the
  editor's text (a flex item's automatic minimum is its content), so with
  a long file the terminal's bottom ran off the window. `ide_layout` is the
  layout scene.
- Hover past a line's end, or below the text, shows nothing, as in VS
  Code; it hovered the line's last char (`text_view::is_past_text`,
  `EditorRenderView::is_past_text`).
- New `bevscode_headless` crate (not published), shared by the examples and
  the app: `BEVSCODE_SCREENSHOT` saves a frame, as the examples did, and
  `BEVSCODE_SCRIPT` plays a script of keys, typing, pointer moves, clicks
  and wheel (through UI picking), waits, `until` conditions the app
  registers (`add_script_condition`, run as `SystemId`s) and shots, exiting
  with status 1 at the first step that fails. Going headless is said on
  stderr. The app registers
  `server-ready`, `server-failed`, `diagnostics`, `popup` and `no-popup`;
  `apps/bevscode/tour/lsp.txt` is a tour of completion, the wheel over the
  list, signature help and hover.

### Go to line and rename are text fields

Ctrl+G toggled a go-to-line state nothing drew, so the digits went into the
text; the rename field was drawn by hand, typed into by the adapter, with
no caret movement, selection, clipboard or IME.

- Both are Bevy's `TextInput` now (caret, selection, clipboard, IME). The
  behaviour crates own what the field does, the app draws it:
  `bevy_code_editor::types::GotoLineField` and
  `bevy_code_editor_lsp::lsp_ui::RenameField` mark the field with its
  editor. The field takes focus as it appears (the rename field with the
  name selected; go to line takes digits only); Enter goes to the line or
  renames, and Enter, Escape or a click away close it and give the editor
  focus back.
- bevscode draws them: the go-to-line box over the editor's top right
  corner (`bevscode::fields`, `GotoLineBox`) and the rename card's field.
  They need Bevy's `TextInputPlugin` (in `UiWidgetsPlugins`).
- A key bubbling up from a field in the editor's popup reached the editor:
  Bevy retargets a bubbling event to each ancestor, so Enter in the field
  also broke the editor's line. `keep_field_keys::<F>` stops a field's keys
  at its parent node, and the editor's own key observers ignore keys
  bubbling up to it.
- A field closed from outside (its state cleared by a command, a failed
  request) gives the editor focus back (`refocus_editor_when_field_goes`,
  over `EditorField`), and Escape in an editor closes a rename popup a host
  drew no field for.
- The app embeds Fira Mono (SIL OFL 1.1, as Feathers ships it) for the
  editor, terminal and status bar: Bevy's default font is a subset, and
  `…` in completion labels drew as a missing glyph.
- The tour goes to a line and renames a variable.

### The editor's context menu, and code actions by kind

A right-click in an editor did nothing; code actions came in the server's
order.

- `bevy_code_editor::context_menu`: a right-click on the text opens
  `EditorContextMenu` at the pointer, first moving the caret to the
  clicked char unless the click is in the selection (VS Code's rule), and
  `OpenContextMenu` opens it at the caret. Its entries are
  `EditorContextMenuEntries`, in groups with a separator between: the
  editor adds Cut, Copy and Paste, the LSP adapter Go to Definition, Find
  All References, Rename Symbol, Format Document and Quick Fix, and an app
  adds its own (`ContextMenuAppExt::add_context_menu_entry`, a system run
  with the editor) and shows their keys (`set_keys`).
- bevscode draws it with Bevy's `MenuPopup` (`bevscode::context_menu`):
  arrows, Home and End move between items, Enter, Space or a click runs
  one, Escape or a click away closes it, and the editor gets focus back.
  Typing with the menu open types nothing. `BevscodePlugin` now needs
  Bevy's `MenuPlugin` as well as `PopoverPlugin` (both in
  `UiWidgetsPlugins`), with or without the `lsp` feature.
- The app binds Shift+F10 to open the menu at the caret and shows its
  default keymap's keys beside the entries.
- Code actions are grouped by kind, preferred first within a group, under
  headings (Quick Fix, Refactor, Source Action, More Actions) when there is
  more than one group (`CodeActionGroup`, `group_code_actions`).
- A press of any button on the text closes the hover (a right-click left it
  open over the menu).
- `bevscode_headless` scripts take `rclick x y`; the tour opens the menu.

### Fonts from Feathers

The repository carried fonts it shouldn't: `examples/assets/fonts` had
Courier New (not freely redistributable), a "FiraMono-Regular" that was Fira
Code and a "FiraMono-Medium" that was DejaVu Sans; `bevy_markdown` had Inter
and the same Fira Code with no licence files; the app embedded its own copy
of a Fira Mono that Bevy already ships.

- Every font now comes from Bevy's Feathers, which embeds Fira Mono Medium
  and Fira Sans (regular, bold, italic, bold italic) under
  `bevy::feathers::constants::fonts`. The bundled font files are gone.
- bevscode's `code_editor` scene and bevscode_terminal's `terminal` scene
  set Feathers' Fira Mono (`FeathersPlugins` registers it; `BevscodePlugin`
  warns at start-up without it). An app patches only the size.
- The app, the web editor and the examples add `FeathersPlugins`, which
  brings `CursorIconPlugin`, so they no longer add it themselves.
  `examples_common::fira_mono` loads Feathers' face, and the markdown
  viewer uses Fira Sans with Fira Mono for code.
- Not covered: the Nerd Font icons a shell prompt may use (private-use
  code points). No font Bevy ships has them; they draw as boxes.

### Selectable hover text

- A diagnostic's message and a plain-text hover can be selected (drag,
  double-click, Ctrl+A, Shift+arrows) and copied (Ctrl+C): each is Bevy's
  `TextInput`, read-only, marked `HoverText` for the language-server adapter.
- A hover with focus in its text stays open wherever the pointer goes, so a
  drag can run past the card. Escape closes it and gives focus back to the
  editor; focus going anywhere else closes it too. A selection dragged past
  a long hover's edge scrolls it.
- Fixed: a click inside the rename or go-to-line field gave focus to the
  editor, which closed the field. A press now places the field's caret, and a
  press on a popup beside its field leaves focus where it is.
- Markdown hovers can't be selected yet: they are made of Bevy's `Text`,
  which has no selection. They have a Copy button instead, in their top
  right corner while the pointer is on them, which copies the hover as plain
  text (`CopyHoverButton`; it fires `HoverCopied` on the editor).
- `MarkdownDocument::plain_text()` (and `bevy_markdown::plain_text`) gives a
  document as it reads, without markup, for a copy command.
- `bevscode_headless` scripts have a `drag x0 y0 x1 y1` step.

### Context menu entries with conditions

- An entry is listed only where it can do something: the language server's
  need a server with that feature, and Cut, Paste, Rename, Format and Quick
  Fix an editor that isn't read-only. The menu used to list them all.
- `App::show_context_menu_entry_when(id, condition)` gives an entry a
  condition, asked with the editor each time its menu opens. A menu with
  nothing to list doesn't open.
- A language server that shut down or crashed no longer leaves its
  capabilities on its client, for its editors to go by.

### Prompt icons in the app's terminal

- The app's terminal draws the icons shell prompts use (branch, language
  logos) with an installed patched Nerd Font, where Fira Mono has no glyph. With none
  installed they stay boxes. The app turns on Bevy's `system_font_discovery`;
  the library crates don't, and no font is bundled. Building the app on
  Linux now needs fontconfig's development package (`libfontconfig1-dev`,
  `fontconfig-devel`).

### Selections outlast focus

- Code editors and terminals keep their selection when they lose focus
  (`bevy_instanced_text` 0.1.3). Opening the context menu used to drop the
  editor's, so Cut and Copy there had nothing selected to act on. Escape
  still clears an editor's selection.

### The terminal shows its selection

- Text selected in a terminal is highlighted. It could be selected and copied
  before, but nothing showed it: `TerminalView` now requires
  `SelectionHighlight`, which `bevy_instanced_text` paints selections for.

### Highlighting is consistent

- A method call has the function colour, as its definition does: where
  several of a grammar's rules match the same text the most telling one wins,
  not the first.
- An edit recolours every line it gives another meaning, not only its own:
  closing a brace, or opening a `/*`, used to leave the others as they were.
  `SyntaxTreeUpdated::changed_rows` includes those lines.

### No hover beside the context menu

- Opening the context menu, by a right-click or a key, also drops a hover
  that was about to show; its card used to come up beside the menu. The
  pointer asks for none while the menu is open.

### Wide characters keep the terminal's grid

- Text after a wide character, an emoji or a symbol from another font is
  back on its column, in line with the caret and the rows around it. Rows
  with right-to-left text are drawn as before.
- A cell shows all of its character: accents and joined emoji used to lose
  everything after their first part.

### The terminal has a context menu

- A right-click on a terminal opens Copy (with a selection), Paste (if it
  takes input) and Select All, drawn as the editor's menu is.
  `BevscodeTerminalPlugin` adds it in an app that has `BevscodePlugin` and
  Bevy's menu plugins.
- Lines copied from a terminal no longer end in the blanks that pad them to
  its width.
- `bevscode::context_menu::spawn_context_menu` draws the menu for any view,
  and `TerminalPasteClipboard` pastes as the paste keys do.

### Migration

- `EditorTheme { background, foreground, cursor, selection_background, .. }`
  → `BackgroundColor`, `TextColor`, `TextCursorColor`, `TextSelectionColor`;
  `line_numbers`, `line_numbers_active`, `separator`, `indent_guide`,
  `bracket_match`, `whitespace`, `link` → the same fields of
  `EditorDecorationColors` (as `Some(color)`); `fold_marker` →
  `EditorDecorationColors::fold_background`. `line_highlight`,
  `bracket_pair_colors` and `placeholder_color` were never drawn and are
  gone. `EditorTheme::default().background` → `settings::DEFAULT_BACKGROUND`.
- `SyntaxColors { keyword, function, .. }` → `SyntaxColors::default()
  .with("keyword", color)`; the fields map to capture names (`type_name` →
  `"type"`). Its serde shape is now that map.
- `InlineDecorationsTheme` is a component, not a resource: insert it on each
  editor it styles (there is no global theme any more; an editor without one
  uses the default colours).
- `CursorState::cursor_pos: usize` → `CursorState::position: CharOffset`
  (`position.0` for the index).
- `SelectionState`: `has_multiple_cursors` → `has_multiple_selections`,
  `clear_secondary_cursors` → `clear_secondary_selections`, `add_cursor_at` →
  `add_selection_cursor_at`, `add_cursor_with_range` → `add_selection_with_range`.
  `Selection::{start, end, head_offset, anchor_offset, range}` return
  `CharOffset`.
- `LineStyles` and `HiddenLines` are immutable components keyed by
  `BufferLine`: replace them with `commands.entity(e).insert(..)`.
- `TextFormat` → `TextStyle` (`TextStyle::fg(..).with_bg(..)…`) on
  `FormattedSpan::new` / `FormattedSpan::virtual_inline`.
- `MonoCellWidth` is an enum (`Px` / `RelativeToFont`).
- `TextBounds` → `TextWrap`; `RectOverlay` → `RowRect` (no `z`: the component
  it goes in — `TextUnderlays` or `TextOverlays` — decides the layer).
- `LayoutProduceSet` → `TextLayoutSystems`; `TextViewRenderSet` →
  `TextViewRenderSystems`.
- `ScrollConfig`, `ScrollbarConfig` and `ScrollbarVisibility` live in
  `bevscode::settings`; `KeyRepeatSettings` is a per-editor component in
  `bevscode::input::key_repeat` (re-exported from `bevscode::settings`).
- `FoldState::display_to_actual_line` / `actual_to_display_line` are removed:
  read rows from the `DisplayLayout` (`buffer_to_display`, `find_line`,
  `bevscode::text_view::row_at_y`). `EditorBufferView` no longer has a `fold`
  field.
- `bevscode::text_view::locate_in_layout` takes a `&DisplayLayout` and returns
  `Option<(DisplayRow, SourceByte)>` (`None` when the line isn't laid out)
  instead of taking a fallback row.
- `bevscode::input::picking_backend` → `bevscode::input::rope_search`.
- Editor input: the editor's `*Requested` messages (`SetTextRequested`,
  `ReplaceRangeRequested`, `MoveCursor*Requested`, `UndoRequested`, …; the
  IDE ones in `bevscode::input::action_events` stay), `CursorMoved`,
  `SelectionChanged`, `cursor_movement`, the typing observer and
  `InstancedTextEditPlugin::without_typing_observer` are removed. Queue a
  Bevy `TextEdit` on the editor's `TextEditQueue`, or a `CodeEdit` on its
  `CodeEditQueue`:
  `queue.push(CodeEdit::SetText(text))`, `CodeEdit::Replace { range, text }`
  (was `ReplaceRangeRequested`), `CodeEdit::Undo`.
  `CodeEdit::CompleteWord { start, text }` replaces the identifier chars from
  `start` toward the caret once the frame's typing is applied (bevscode
  accepts completions with it).
  `InstancedTextEditPlugin` is a unit struct.
- `TextEdited` (bevscode), `SnapshotPreEdit`, `pre_edit_rope`,
  `EditApplySet` and `EditEmitSet` are removed. Observe `On<OnEdit>`: its
  `edits: Vec<ByteEdit>` lists the frame's changes in order (with removed and
  inserted text), and `OnEdit::text_before(&rope)` rebuilds the text before
  them. `EditDelta` is now `ByteEdit`.
- `RopeBuffer` is no longer a tuple struct and derefs only to `&Rope`: change
  it through `replace`, `insert`, `remove` or `set_text`, which journal the
  edit for `OnEdit`.
- `bevscode::input::word_boundary` → `bevy_instanced_text_editor::words`.
- `DiagnosticUnderlineRects` and `LinkRects` are removed; their contents are
  the `Diagnostics` and `Links` layers of `LineDecorations`.
- `BracketHighlightStyle::Background` → `Box` (an outline; there is no
  filled style).
- `lsp_ui::inlay_splice::splice_inlays_into_line_styles` →
  `lsp_ui::inlay_text::inlay_hints_to_virtual_text`, which writes virtual
  text instead of editing `LineStyles`. Code that read tree-sitter's runs
  from `LineStyles` and needs them without decorations reads
  `SyntaxLineStyles`.
- `SelectionRects`, `IndentGuideRects`, `RulerRects`, `FoldHighlightRects`,
  `CaretRects`, `CursorLineRects`, `BracketMatchRects`, `WhitespaceRects`
  and `DocumentHighlightRects` → `RowDecorations::rects(placement, layer)`
  to read, `set_row_layer` to write. `GlyphMarginRects` and
  `LineDecorationRects` were always empty and are removed.
- `EditorDecorationColors` has a new field, `line_highlight`; struct
  literals need `..default()`.
- An editor's gutter: spawn the parts. `spawn_code_editor(&mut commands,
  row_node, (CodeEditor, ..))` gives the old layout; the row takes the
  `Node` (and `RenderLayers`) the editor used to have.
- `EditorUi` → the parts: `line_numbers` → `LineNumbers::mode`
  (`settings::LineNumbers` → `gutter::LineNumbersMode`; `Off` → no
  `LineNumbers` part), `glyph_margin` / `show_separator` → whether the
  `GlyphMargin` / `GutterSeparator` part exists, `line_numbers_min_chars`
  → `LineNumbers::min_chars`, `glyph_margin_width` →
  `GlyphMargin::min_width`, `line_decorations_width` →
  `ChangeBars::width`, `gutter_padding_*` / `code_margin_left` → the
  parts' and the editor's `Node::padding`.
- `Padding` → the editor's `Node::padding`.
- `GutterConfig`, `GutterBand`, `GutterContainer`, `GutterTextView`,
  `Separator`, `HoveredInGutter` and `GutterLayoutView` are removed.
- `GutterFoldChevron`, `GutterIcon` and `GutterDecorationBar` lost their
  `editor` field: they are children of the part, which names the editor.
- `GutterFoldChevron` requires `Checkbox` and is pickable: code that
  matched presses on the fold gutter by y now sees presses on the toggle
  (the toggle stops them; `ValueChange<bool>` reports them).
- Remove `TemperaPlugins`, `SvgPlugin` and (for the editor)
  `BevyMarkdownPlugin` from the app; `bevscode::deps` is gone.
- `ui_kit` is removed: `GutterTokens` →
  `plugin::gutter_decorations::GutterTokens` (initialised by
  `GutterPlugin`); `DiagnosticTokens` → per-editor `DiagnosticColors`;
  `BevscodePalettePlugin` / `palette_to_editor_colors` → set the editor's
  `BackgroundColor`, `TextColor` and `EditorDecorationColors` directly.
- `lsp_ui_tempera` (`LspUiTemperaPlugin`, `LspPopupRoot`, `LspUiViewSet`,
  `PopupAnchor`) is removed, and so are the `*PopupData` entities
  (`CompletionPopupData`, `HoverPopupData`, `SignatureHelpPopupData`,
  `CodeActionsPopupData`, `RenamePopupData`, the `PopupData` trait) and
  their `sync_*_popup` systems: read the popup state on the editor.
- `DiagnosticMarker` entities are gone: read the editor's
  `bevscode::diagnostics::Diagnostics` (char ranges, `Severity`), or
  `bevscode::lsp_ui::LspDiagnostics` for the server's own diagnostics. To
  show your own diagnostics, set `Diagnostics` on the editor.
- `FoldState::content_version` is gone. To supply your own fold regions,
  set `Folding { strategy: FoldingStrategy::Provided, .. }` and write
  `FoldRanges`, not `FoldState::regions` (a built-in provider would replace
  them).
- `InlayHintData` and `DocumentHighlightData` entities are gone: read the
  editor's `InlineAnnotations` / `RangeHighlights`. `InlineDecorationsTheme`
  is split into `InlineAnnotationStyle` (`type_color`, `parameter_color`,
  `other_color`, `font_scale`) and `RangeHighlightColors` (`read`,
  `write`), both on the editor.
- `EditorSyntaxState::highlight_lines` takes `Option<&SyntaxTree>` and
  `Option<&HighlightSpans>`.
- `bevy_tree_sitter`: replace direct `SyntaxTree::tree.edit(..)` calls and
  writes to `dirty_rows` with `SyntaxTree::edit(edit)`. Drop any huge-edit
  `tree = None` reset; `edit` forces a full parse for those itself.
- `bevy_tree_sitter`: observe `SyntaxTreeUpdated` instead of filtering on
  `Changed<SyntaxTree>`, and read its `changed_rows` instead of
  `SyntaxTree::dirty_rows` (a `Range`, end exclusive). Use `tree()`,
  `content_version()` and `tree_version()` instead of the fields. Rename
  `ParseSet` to `SyntaxParseSystems`.
- `bevy_tree_sitter`: replace a `ParseSource` impl and `ParseSourceComp`
  with inserting `ParseInput(rope.clone())` on each change, reporting edits
  with `SyntaxTree::edit` first. `content_version()` now returns
  `Option<u64>`; compare it with `Some(input_version())`.
- `bevy_tree_sitter::arborium::lang_rust` becomes
  `bevy_tree_sitter::grammars::rust` (likewise for each language).
- `bevy_markdown`: if your Bevy features are narrow, enable Bevy's UI
  rendering (`bevy_ui_render`, in the `ui` feature) and a font
  (`default_font`, or set `MarkdownFonts`); bevy_markdown no longer turns
  either on.

- `bevy_markdown`: spawn `MarkdownSource::from(text)` instead of
  `Markdown { source: text }`, and insert a new `MarkdownSource` instead of
  mutating `Markdown::source`. Pass parsed blocks (`parse(text)`) to
  `spawn_markdown`.
- `bevy_markdown`: the `tree-sitter` and `lang-*` features and the
  `tree_sitter` module are gone; code blocks are highlighted by the default
  `syntect` feature. Replace `insert_resource(MarkdownHighlighter(..))` with
  a `MarkdownHighlighter::new(..)` component on the view, and make a custom
  `CodeHighlighter` return `CodeSpan` token names (colours come from the
  view's `CodeColors`).
- `bevy_markdown`: `Block::List { ordered, items: Vec<Vec<Block>> }` is now
  `Block::List { start: Option<u64>, items: Vec<ListEntry> }`
  (`ordered` is `start.is_some()`, an item's blocks are `entry.blocks`).
  Matches on `Block` and `Inline` need arms for `Block::Table` and
  `Inline::Image`.
- `bevy_markdown`: set the body font and size on the view's `TextFont`
  (`font: handle.into(), font_size: FontSize::Px(14.0)`) instead of
  `MarkdownFonts::body` and `MarkdownSpacing::base_font_size`, and the line
  height with `LineHeight`. `MarkdownFonts::mono` takes `handle.into()`.
  `MarkdownSpacing` and `MarkdownScales` are gone; adjust a block's `Node`
  from an `On<Add<..>>` observer on its marker (`CodeBlock`, `Heading`, ...).
  `MarkdownTheme` borrows `text: &TextFont` and `line_height` instead of
  `spacing` and `scales`.
- `bevy_markdown`: set the text colour with the view's `TextColor` instead
  of `MarkdownColors::text`. `MarkdownColors` fields are `Option<Color>`
  (`code_bg: Some(colour)`); leave the rest `None` to derive them.
  `MarkdownTheme::colors` is a resolved `MarkdownPalette`.
- `bevy_markdown`: `MarkdownLink` is renamed `LinkTarget`. Observe
  `LinkClicked` on the view instead of polling link spans for clicks.
- Depend on `bevy_code_editor` instead of `bevscode`, and replace
  `bevscode::` paths with `bevy_code_editor::` (features keep their names:
  `bevy_code_editor/lsp`, `lang-*`, ...).
- Add `bevscode::BevscodePlugin` to draw the gutter's fold chevrons and
  glyph-margin icons; without it they are invisible (still clickable).
  Use `bevscode::gutter::IconAtlas` instead of
  `bevy_code_editor::plugin::IconAtlas`, and `atlas.handle_for(GutterIconKind::Glyph(kind))`.
  With `bevscode` and `bevy_winit`, enable Bevy's `custom_cursor` feature.
- Replace `bevy_code_editor`'s `lsp` feature with a dependency on
  `bevy_code_editor_lsp` (and its `fuzzy` feature for `fuzzy`), and add
  `bevy_code_editor_lsp::EditorLspPlugin` after `CodeEditorPlugins`.
  Paths: `bevy_code_editor::lsp_ui` → `bevy_code_editor_lsp::lsp_ui`,
  `bevy_code_editor::completion` → `bevy_code_editor_lsp::completion`,
  `bevy_code_editor::input::commands::{RequestCompletion, RequestHover,
  GotoDefinition, ...}` → `bevy_code_editor_lsp::commands::...`,
  `bevy_code_editor::settings::{LspConfig, Suggest, ...}` →
  `bevy_code_editor_lsp::settings::...`,
  `bevy_code_editor::plugin::EditorLspPlugin` →
  `bevy_code_editor_lsp::EditorLspPlugin`.
- A host that drew the LSP popups itself and inserted `LspPopupsPresented`
  can keep doing so. To use bevscode's views instead, turn on
  `bevscode`'s `lsp` feature and drop its own views. With the feature on,
  `BevscodePlugin` needs Bevy's `PopoverPlugin` (in `DefaultPlugins` with
  `bevy_ui_widgets`).
- `bevy_code_editor_lsp::completion::*` → `bevy_code_editor::completion::*`,
  and `bevy_code_editor_lsp::commands::{RequestCompletion, ApplyCompletion,
  DismissCompletion}` → `bevy_code_editor::input::commands::...`. Apps
  that build their own plugin list (not `CodeEditorPlugins`) add
  `bevy_code_editor::completion::CompletionPlugin`. For fuzzy ranking
  without the adapter, turn on `bevy_code_editor/fuzzy`.
- `bevsterm` → `bevy_terminal_emulator` (dependency and paths). Add
  `bevy_instanced_text::InstancedTextPlugins` and
  `InstancedTextWidgetsPlugin::<String>::default()` next to
  `TerminalPlugins`/`TerminalPlugin` (and Bevy's input-focus plugins
  without `DefaultPlugins`). `TerminalExited::status` →
  `TerminalExited::exit_code`. A terminal whose spawn failed is no longer
  despawned: despawn it yourself on `TerminalSpawnFailed` if you relied on
  that.
- `BevyTerminal` → `TerminalView`. `TerminalSession { terminal, pty_input,
  size }` and `TerminalEventChannel { rx, alerts }` → `TerminalScreen { vt,
  size, alerts }` and `TerminalSession { input, output }`: VT access
  (`session.terminal.lock()`) is `screen.vt.lock()`, `session.pty_input`
  is `session.input`, `channel.rx` is `session.output`, and `size` and
  `alerts` are on the screen. For a custom transport, make the screen
  with `TerminalScreen::new(size, config, writer)` instead of
  `backend::make_terminal`.
- The terminal no longer reads `PrimaryWindow`. `TerminalSize` pixel sizes
  are physical and `dpi` is 72 × the scale factor (it was the truncated
  scale factor). To show the terminal's I-beam, add Bevy's
  `CursorIconPlugin` (Feathers adds it).
- Set `TerminalConfig::shell` on every PTY terminal; there is no default
  (`$SHELL` / `powershell.exe` before). An unset `cwd` is now the app's
  working directory, not `$HOME`. `TerminalEventLoopRegistry` is gone, and
  the systems `session::{sync_pty_size, handle_send_signal,
  on_terminal_removed}` and `clipboard::emit_scroll_follow_changed` are
  crate-private: order against `TerminalApplyStateSet` /
  `TerminalSnapshotSet` instead.
- Terminal messages are `EntityEvent`s: replace `MessageReader<TerminalX>`
  loops with `app.add_observer(|ev: On<TerminalX>| …)`, and
  `MessageWriter<TerminalX>::write(…)` / `world.write_message(…)` with
  `commands.trigger(…)` / `world.trigger(…)`. The systems
  `clipboard::handle_*` are observers named `clipboard::on_*`.
- `TerminalBlockState` → `CommandBlocks`, now opt-in: insert
  `CommandBlocks::default()` on terminals whose blocks you read or whose
  `TerminalBlockFinished`/`TerminalBlockSelected` you observe.
  `TerminalColorPalette` → `TerminalPalette`. A spawn that listed
  `TerminalBlockState` explicitly keeps working once renamed.
- `cargo run --example editor_perf_screenshot -- PATH` is now `cargo run --example editor_perf -- --screenshot PATH`.
- An editor spawned by `spawn_code_editor` now draws its background
  (`DEFAULT_BACKGROUND`, or the `BackgroundColor` in the editor bundle)
  instead of being transparent, and its gutter parts take that colour. A
  host that relied on seeing its own background through the editor
  inserts `BackgroundColor(Color::NONE)` in the editor bundle.
- `bevscode::code_editor()` takes the editor's additions:
  `bevscode::code_editor(())` for none, or
  `bevscode::code_editor(bsn! { TextSource("…") GrammarName("rust") })`.
  Its editor is named `CodeEditor` (it was `editor`).
- `examples_common::terminal::theme_terminals` is gone: add
  `bevscode_terminal::BevscodeTerminalPlugin` and mark terminals
  `ThemedTerminal` (or spawn `bevscode_terminal::terminal(config)`).
- Unset decoration colours that were translucent (line highlight, fold
  background, bracket match, whitespace) are now drawn at their perceptual
  strength, which is much fainter on dark backgrounds. Set them on
  `EditorDecorationColors` (or the `bevscode.editor.*` tokens) to keep the
  old look.
- An unset separator no longer draws a line; set
  `EditorDecorationColors::separator` (or `bevscode.editor.separator`) to
  keep one.
- bevscode's dark theme sets the selections to `tint(surface, ACCENT,
  0.35)`; a host that assigns those tokens itself keeps its own.
- `bevscode::code_editor` sets `LineHeight` to `bevscode::LINE_HEIGHT`; put
  a `LineHeight` in the editor's scene for another.
- `BevscodePlugin` needs `bevy_markdown::BevyMarkdownPlugin`: add it to
  the app (it panics at start-up, naming it, otherwise).
- `LspDidChangeBatcher::flush_before_request` takes the editor, its
  `LspDocumentOf` and a `MessageWriter<LspRequest>`, and sends the changes.
- `bevscode::popups::PopupCard`'s parent is a frame (with the `Popover`),
  whose parent is the `TextAnchor`.
- A `Markdown` view spawned without a `Node` lays out as a column; one
  with a `Node` of the host's keeps it.
- `HoverContentView` has a `diagnostics` field (the diagnostics under the
  pointer); a struct literal adds `diagnostics: Vec::new()`.
- `CompletionEntry` has `label_detail` and `description`
  (`Option<String>`); a struct literal adds `label_detail: None,
  description: None` (or `..default()`).
- `LspRenamePopup::Editing` has `selected`; `enter_editing` takes the
  starting name (`String::new()` for none).
- The gutter shows no diagnostics by default; set
  `RenderSettings::diagnostic_glyphs` / `diagnostic_bars` to `true` for
  the old look.
- bevscode's icon PNGs are 32×32 (were 96×96).
- `bevy_lsp::LspServerCrashed` has `stderr: Vec<String>`; a struct literal
  adds `stderr: Vec::new()`. A custom `LspTransport` sets
  `TransportHandle::stderr` (`None` if it has no stderr).
- `examples_common::screenshot` is the `bevscode_headless` crate
  (re-exported under the same name); `HeadlessScreenshotPlugin` now adds
  `HeadlessRenderPlugin`, whose `HeadlessTarget` resource holds the image.
- `bevscode_app::language::Language` has `name` (shown in the status bar).
- `LspRenamePopup::Editing` has no `selected`, and `type_text`,
  `backspace` and `RenameOwnedKeys` are gone: a host draws the rename field
  as an `EditableText` (Bevy's `TextInput`) holding `original_text`,
  marked `RenameField { editor }`, inside a node of its own. `new_name` is
  set from the field when Enter submits it.
- A host that draws go to line spawns an `EditableText` marked
  `GotoLineField { editor }` while `GotoLineState::active`, inside a node
  of its own, and despawns it when it isn't.
- `bevy_instanced_text_editor`'s keyboard observer ignores keys bubbling up
  from a descendant: a host that relied on a child forwarding keys to the
  editor focuses the editor instead.
- `BevscodePlugin` asserts `bevy::ui_widgets::MenuPlugin` (in
  `UiWidgetsPlugins`), and `PopoverPlugin` without the `lsp` feature too.
- `CodeEditor` requires `EditorContextMenu`; a right-click on an editor
  moves its caret and opens it. An app that had its own right-click
  behaviour leaves `EditorContextMenu` unread (nothing is drawn without
  bevscode) or removes the entries it doesn't want from
  `EditorContextMenuEntries`.
- The code actions popup's `actions` are in group order
  (`group_code_actions`), not the server's.
- `bevscode_app::layout::APP_FONT` is gone: use
  `bevy::feathers::constants::fonts::MONO`, which `FeathersPlugins`
  registers. `WidgetPlugins`, `bevscode_web::EditorPlugins` and
  `examples_common::ExamplePlugins` add `FeathersPlugins` (and with it
  `CursorIconPlugin` and `TabNavigationPlugin`): a host adding any of those
  itself drops it.
- An app using bevscode's `code_editor` or `terminal` scene adds
  `bevy::feathers::FeathersPlugins`, or its text has no font.
- `examples/assets/fonts` and `crates/bevy_markdown/assets/fonts` are gone;
  `examples_common::fira_mono` returns no bold face.
- `PopupLifecycleData` has a `focused` field; `held()` is what
  `pointer_in_popup` alone used to decide. A host drawing its own hover can
  mark a read-only `TextInput` `HoverText { editor }`, inside a node of its
  own, for the same behaviour.
- `ContextMenuEntry` has a `when` field. A host drawing the menu itself lists
  the editor's `ShownContextMenuEntries` (after `ContextMenuSystems::Entries`)
  instead of `EditorContextMenuEntries::in_order`.
- With the `lsp` feature `BevscodePlugin` asserts
  `bevy::ui_widgets::ButtonPlugin` too (in `UiWidgetsPlugins`), for a hover's
  Copy button.
- `bevy_instanced_text` 0.1.3 is required. Its views, a plain `TextEditor`
  among them, keep their selection when they lose focus; add its
  `CollapseSelectionOnBlur` to one that should drop it.
