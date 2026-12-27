# 001 — Widgets, not apps: bevy-native audit and repositioning plan

Status: draft — decisions D1–D24 taken (§2); blocked on bevy_instanced_text 0.20 release
Date: 2026-12-03 · Audited at `412045b` · Bevy 0.19.0 (0.20.1 available)

## 1. Positioning

The code editor and the terminal are **widgets**: libraries a host Bevy app
embeds next to its own UI. "The app" — an IDE-ish window with editor +
terminal + LSP + file navigation — is a separate binary that assembles the
libraries, with no privileges the libraries don't give every host.

Two principles drive everything below:

1. **No opinions in the widgets.** No theme, no palette, no dark/light, no
   keymap the host can't remove, no file I/O, no shell choice, no cursor-icon
   policy, no layout policy. Widgets propose (events), the app decides.
2. **Use Bevy's own systems.** Where Bevy has a component, plugin or widget
   for something (`TextColor`, `TextFont`, `LineHeight`, `BackgroundColor`,
   `Node::padding`, `InputFocus`, `Popover`, `OverrideClip`, `EntityEvent`,
   relationships, Feathers' `UiTheme`/`EntityCursor`), use it instead of a
   bevscode-specific equivalent.

"Behaves nice in all apps" means each library must be correct when the host:

| Host does… | Library must… |
|---|---|
| adds `DefaultPlugins`, Feathers, tree-sitter, LSP **before or after** us | never panic on a duplicate plugin; never add another crate's plugin |
| spawns 2+ editors / terminals | keep all state per entity; no edit, hover, focus or cursor cross-talk |
| uses a second window or render-to-texture | never query `PrimaryWindow`; take scale/size from `ComputedNode` / target camera |
| puts us in a small flex panel inside `Overflow::clip` containers | size from the host's layout; popups escape clipping (`Popover` + `OverrideClip`) |
| owns input / has its own text fields | act only when *our* entity has `InputFocus`; no global key or pointer side effects |
| has a light theme, a dark theme, Feathers, or its own design system | look right with zero config (colours derived from the host's `TextColor`/`BackgroundColor`); restyle by setting plain components |
| despawns us | clean up everything via `ChildOf` / relationships; nothing global left behind |

## 2. Decisions taken

- **D1 — No tempera in this repo.** Tempera is the owner's design system and is
  used only in the owner's real app, via an adapter written there. This repo
  depends on Bevy (incl. Feathers) only.
- **D2 — Plugin assembly is the app's job.** Each crate exposes its own
  `Plugin`s and at most one `PluginGroup` containing **only its own plugins**
  (like `UiWidgetsPlugins`). No crate adds another crate's plugin — not Bevy's,
  not Feathers', not a sibling crate's (`TreeSitterPlugin`, `LspPlugin`,
  `BevyMarkdownPlugin`), and not `bevy_instanced_text`'s render/atlas plugins
  (today both `CodeEditorPlugins`, `plugin/mod.rs:257-259`, and
  `TerminalPlugins`, `bevsterm/src/plugin.rs:166-176`, add `GlyphAtlasPlugin`,
  `InstancedTextRenderPlugin` and `InstancedTextPlugin`, so adding both groups
  panics). Prerequisites are asserted in `Plugin::finish()` with
  a message naming what to add. The app looks like:
  ```rust
  App::new()
      .add_plugins(DefaultPlugins)                 // host
      .add_plugins(CursorIconPlugin)               // host's choice (0.20: bevy_picking); Feathers adds it too
      .add_plugins(FeathersPlugins)                // only if using the styled layer
      .add_plugins(InstancedTextPlugins)           // shared text renderer, once
      .add_plugins((TreeSitterPlugin, LspPlugin))  // leaf crates, explicit
      .add_plugins(CodeEditorPlugins)              // editor's own plugins only
      .add_plugins(TerminalPlugins)                // terminal's own plugins only
      .add_plugins(BevscodeStylePlugins)           // optional styled layer
  ```
- **D3 — Fonts and base colours are Bevy's components.** `bevy_instanced_text`
  already requires Bevy's `TextFont`, `TextColor`, `LineHeight`, `TextLayout`
  on every `InstancedText` (`bevy_instanced_text/src/view/plugin.rs:128-145`,
  re-export at `:31`). The editor background is Bevy's `BackgroundColor`;
  padding is `Node::padding`. No bevscode settings duplicate these.
- **D4 — No theme system in the widgets.** Appearance Bevy lacks gets small
  per-entity components (§4.2). When the host hasn't inserted one, its colours
  are **derived at render time from the entity's `TextColor`** (and
  `BackgroundColor` when opaque): line numbers = `TextColor` at reduced alpha,
  selection = `TextColor` at low alpha, etc. "Light or dark" is read from
  `TextColor` luminance, not the background, because `BackgroundColor`
  defaults to transparent and `TextColor` defaults to white
  (`bevy_text-0.20.1/src/text.rs:1407-1410`) — so the zero-config editor is
  Bevy's own default (white text, dark-host assumption), and a host that sets
  dark text gets the light variant everywhere. Core Bevy does not inherit
  `TextColor` down the tree; Feathers propagates it only to entities marked
  `ThemedText` (`bevy_feathers-0.19.0/src/lib.rs:88-89`), so the styled layer
  adds `ThemedText` to editors it styles — the unstyled crate does not.
- **D5 — One styled crate, built on Feathers.** Like `bevy_feathers` styles all
  of `bevy_ui_widgets`, one styled crate styles the editor, terminal and
  markdown: it adds editor tokens to Feathers' open `ThemeToken` namespace
  (`"bevscode.syntax.keyword"`, `"bevscode.terminal.ansi.red"`, …), ships a helper that
  extends Feathers' dark theme with defaults for them, syncs tokens → widget
  components in one system on `UiTheme` change (pattern:
  `bevy_feathers-0.19.0/src/theme.rs:129` `update_theme`), and builds popup
  chrome from Feathers controls. It reads tokens with a fallback to the
  widget's derived default (Feathers' `UiTheme::color` returns fuchsia on a
  missing token, `theme.rs:63-72`, and apps replace `UiTheme` wholesale). It
  does not add `FeathersPlugins` (Feathers itself adds `CursorIconPlugin` and
  `TabNavigationPlugin`, `bevy_feathers-0.19.0/src/lib.rs:87,122`).
- **D6 — Bottom-up execution.** Leaf crates first (tree_sitter → markdown →
  editor primitives → editor → split → terminal → apps).
- **D7 — Bevy 0.20 first.** `bevy_instanced_text` 0.1.0 is on crates.io
  (Bevy 0.20, MSRV 1.97.1). It is a facade over `_core` (model, layout,
  CPU atlas, editing model; no `bevy_render`/`bevy_input`), `_render`
  (feature `render`) and `_widgets` (feature `widgets`: keyboard, pointer,
  IME, focus, a11y, scroll-follow); `bevy_instanced_text_interaction` is gone.
  PR 0a moves the workspace to Bevy 0.20 and `bevy_instanced_text = "0.1"`
  (drops the git rev and the `_interaction` dep); every later PR targets
  0.20 APIs. Behaviour crates depend on it with `default-features = false`
  (core only) so the D21 no-render test holds by construction.
- **D8 — Naming follows Bevy.** Bevy names the unstyled layer generically with
  the `bevy_` prefix (`bevy_ui_widgets`) and the styled layer by brand
  (`bevy_feathers`). So: unstyled editor = **`bevy_code_editor`** (free on
  crates.io as of 2026-12-03), styled layer = **`bevscode`**. Terminal:
  **`bevy_terminal_emulator`** (free as of 2026-12-03; `bevy_terminal` and
  `bevy_term` are taken and are about running Bevy *inside* a terminal — the
  opposite). `bevsterm` is renamed in the terminal phase.
- **D9 — No keymap, no window defaults; mirror Bevy's widgets.** Bevy's
  `text_input` hard-codes only the platform-standard editing keys in one
  `On<FocusedInput<KeyboardInput>>` observer — arrows, Home/End, word moves,
  Cmd/Ctrl+A/C/X/V, Backspace/Delete, Enter
  (`bevy_ui_widgets-0.19.0/src/text_input.rs:57-142`); `Button`, `Slider` and
  `ListBox` do the same for their intrinsic keys (`button.rs:48`,
  `slider.rs:583-586`, `list.rs:72-76`). The editor does exactly that for
  intrinsic text-editing keys (plus Tab/Shift+Tab indent and undo/redo, which a
  code editor can't function without). Every other command — save, go to line,
  fold, add cursor, find, rename, format, go to definition, comment toggle — is
  queued on the editor by the **app** (D22: edits are a queue, like Bevy's
  `EditableText::pending_edits`); requests the editor can't fulfil itself
  (save, go to definition) are `EntityEvent`s the app observes. leafwing,
  `EditorAction` keymaps and `EditorInputManager` leave the library (leafwing
  goes to `apps/`). No window-derived defaults: no `AutoResizeViewport`, no
  `PrimaryWindow`; the host lays the node out. Cursor icon: in 0.20
  `EntityCursor` moved to `bevy_picking` (`bevy_picking-0.20.1/src/cursor.rs:34`,
  `CursorIconPlugin` at `:122`, not in `DefaultPlugins`), so the editor and
  terminal simply require `EntityCursor::System(Text)` and the host's
  `CursorIconPlugin` (or Feathers) resolves it by hover — no cursor system of
  our own. Platform-standard copy/paste keys stay intrinsic in the terminal
  too (Ctrl+Shift+C/V on Linux/Windows, Cmd+C/V on macOS), like `text_input`. bevsterm likewise ships no
  default shell: the host supplies the command/cwd in `TerminalConfig`.
- **D11 — Composable parts, like Bevy's `Scrollbar`.** `CodeEditor` is only
  the text area (buffer, caret, selection, editing, syntax, fold state) and
  spawns no children. Gutter parts are separate widgets that point at an
  editor, the way `Scrollbar { target }` points at a scroll area
  (`bevy_ui_widgets-0.20.1/src/scrollbar.rs:69-73`): `LineNumbers`,
  `FoldGutter`, `GlyphMargin`, `ChangeBars`. The host places them as ordinary
  flex nodes anywhere (left, right, another panel, reordered); each reads the
  target's `DisplayLayout` so wrap, folds and scroll stay aligned; clicks fire
  `EntityEvent`s on the editor. Text-overlay decorations (indent guides,
  rulers, whitespace, bracket match, current line) stay inside the editor and
  are enabled by **inserting a component**, not a bool flag. Popups likewise
  target an editor; ours is the default, a host can attach its own. The styled
  crate ships the standard assembly (`code_editor(props) -> impl Scene`).
  Links are relationships (D20). Bevy's `Scrollbar` on the editor needs
  a scrollable content size the virtual text doesn't report today
  (`scrollbar.rs:175` reads `ComputedNode::content_size`) — upstream U6.
- **D12 — BSN-ready.** 0.20 ships `bsn!` (`bevy_scene-0.20.1`), and Feathers
  0.20 writes its widgets as scene functions (`bevy_feathers-0.20.1/src/containers/group.rs:17-29`)
  with props structs and `#name` / `@target: #inner` entity references
  (`controls/listview.rs:70-110`, `controls/scrollbar.rs:25-85`). To work in
  scenes every public component must be `Reflect + Clone` with `Default` or a
  `FromTemplate` derive (needed for `Entity` fields, as `Scrollbar` does,
  `bevy_ui_widgets-0.20.1/src/scrollbar.rs:69`); structure must be declared
  (children in the scene), not spawned by systems polling `Without<…>`;
  non-reflectable state (`Rope`, `Arc<dyn …>`, `lsp_types`, tasks) lives in
  internal components the widget adds itself, with initial content exposed as
  plain data (e.g. `InitialText(String)`). The unstyled crates ship no scenes
  (Bevy's `bevy_ui_widgets` doesn't); the styled `bevscode` crate exposes
  `code_editor`, `terminal`, `markdown` scene functions like Feathers.
- **D13 — Popups are compositions, models are provider-agnostic.** Today each
  popup exists three times (state on the editor, `lsp_ui/state.rs` → sync
  into a `*PopupData` entity, `lsp_ui/sync/` → tempera renderer,
  `lsp_ui_tempera/`) plus per-popup timers, interceptors and dismiss systems,
  ~6.7k lines. New shape: the popup entity *is* the state; each popup composes
  Bevy 0.20 primitives — `Popover` (`bevy_ui_widgets-0.20.1/src/popover.rs:86`),
  `ListBox`/`ListItem`/`ActiveDescendant` (`list.rs:37-60`),
  `MenuPopup`/`MenuItem` (`menu.rs:128-138`), `ScrollArea` (`scrollarea.rs:23`),
  `EditableText`, `Hovered`, `Activate`, `ValueChange` — plus four small
  behaviours Bevy lacks: `TextAnchor { target, position }` (zero-size node kept
  at a buffer position; popup is its child), `HoverIntent` (show/hide delays,
  stay open while `Hovered`), `ListController { list }` (focused editor drives
  a `ListBox`, which only navigates when focused itself, `list.rs:84`), and
  `Dismiss` (Escape / pointer outside / caret moves away → `Dismissed` event;
  owner decides). Mapping: code actions = Bevy `MenuPopup` as-is; completion =
  anchor + `Popover` + controlled `ListBox` + `ScrollArea`, accept = `Activate`;
  hover = anchor + `Popover` + `HoverIntent` + `ScrollArea` + `Markdown`;
  signature help = anchor + `Popover`; rename = anchor + `Popover` +
  `EditableText`, Enter proposes. The popups hold **provider-agnostic models**
  (items, active index, content) — LSP, AI, buffer words or a custom language
  can fill them. Per D21 the unstyled crate ships models + behaviours only;
  the nodes are the appearance layer's. The behaviours stay public modules of `bevy_code_editor`
  until a second consumer needs them, then move to a small shared crate.
- **D14 — `bevy_code_editor_lsp` crate.** The LSP adapter: fills the popup
  models (and other provider-agnostic models, §6) from `bevy_lsp` and sends
  edits back. Replaces the `lsp` feature, so hosts without LSP never compile
  `bevy_lsp`, `lsp-types` or markdown, and the boundary is enforced by the
  crate graph.
- **D15 — Every editor model is provider-agnostic.** Same treatment as D13
  for the non-popup features; the LSP (or tree-sitter) part becomes an adapter:
  | Model (owned by `bevy_code_editor`) | Today | Providers |
  |---|---|---|
  | `Diagnostics` (range, own `Severity` enum, message, source, code) | `DiagnosticMarker` holds `lsp_types` types (`lsp_ui/systems/diagnostics.rs:13-23`), read by underlines, gutter and hover | LSP adapter; host linters |
  | `HighlightSpans` (byte range + capture name — the shape of `bevy_tree_sitter::HighlightRange`, `highlight.rs:12-16`) → mapped to colours by `SyntaxColors` into upstream `LineStyles` | producer is tree-sitter only (`plugin/syntax_highlighting.rs:42-47`) | tree-sitter (default); LSP semantic tokens as an overlay layer; host lexers. Shared with `bevy_markdown` code blocks instead of its separate `CodeHighlighter -> Vec<(Range, Color)>` (`bevy_markdown/src/highlight.rs:11-16`); the type lives in `bevy_tree_sitter`, which both already depend on *(Superseded by item 7a: `bevy_markdown` dropped tree-sitter; its `CodeHighlighter` returns `CodeSpan` token names with the same capture-name vocabulary, so a `HighlightSpans`-based adapter is a few lines in bevscode.)* |
  | `FoldRanges` (provider output) separate from `FoldState` (folded flags) | `plugin/folding.rs:57-61,121` queries `SyntaxTree` directly; hand-rolled `FoldDetectTask` | indentation, tree-sitter, LSP `foldingRange` (`bevy_lsp` already has `RequestKind::FoldingRange`, `types.rs:262`, unused) |
  | `InlineAnnotations` (offset, label, kind) | inlay hints read `LspInlayHints` (`lsp_ui/inlay_splice.rs:19-38`) | LSP adapter; AI/host |
  | `RangeHighlights` | document highlights request the LSP on cursor settle | LSP; tree-sitter same-identifier |
  | `LinkRanges` (already generic, `plugin/links/mod.rs:26-41`) | only filled by the built-in URL scanner | URL scanner (opt-in); LSP `documentLink` |
  Already fine: bracket matching, terminal session byte channel, OSC 133
  blocks, shell-integration trait. HTML copy (`plugin/copy_highlight.rs`)
  reads `HighlightSpans` instead of `SyntaxTree`.
- **D16 — More Bevy primitives.** Clipboard: Bevy ships `bevy_clipboard`
  (`Clipboard` resource, `bevy_clipboard-0.20.1/src/lib.rs:191`, in
  `DefaultPlugins` via `ClipboardPlugin`) — replaces upstream
  `ClipboardProvider`/`ClipboardResource` and our `arboard`/`clipboard-wasm`
  features (U7). Context menu: `Misc::contextmenu` has no implementation; add
  `EditorContextMenu` as Bevy `MenuPopup` + `MenuItem` (`menu.rs:128-138`)
  anchored with `TextAnchor`, items = editor actions, LSP adapter adds
  entries. Go-to-line: `GotoLineState { active, input }`
  (`types/goto_line.rs:9-13`) is a hand-rolled input → a `GoToLine` widget
  targeting the editor, built from `EditableText` + `Popover` + `Dismiss`,
  emitting `ValueChange<String>`. Smooth scroll: Bevy's `ScrollArea` has no
  smoothing, so `ScrollAnimator` stays but becomes a generic `SmoothScroll`
  behaviour (second user: the terminal). Debounces (`LspDebounceTimers`,
  `lsp_ui/state.rs:247-268`) reuse `HoverIntent`. Shared behaviours stay a
  module of `bevy_code_editor` (multi-user only within it); no extra crate.
- **D17 — Markdown is a model plus a view, not one widget.** Today one
  `Markdown { source }` (`bevy_markdown/src/lib.rs:46-50`) is re-parsed and
  respawned by a polling system (`lib.rs:77-129`); the parsed `Vec<Block>`
  (`parse.rs:14-49`) is already pure data. New parts: `MarkdownDocument`
  (model: `Vec<Block>`, `Reflect + Clone`, fillable from CommonMark or any
  provider, incl. streaming appends) · `MarkdownSource(String)` (convenience;
  `On<Insert>` parses into a document) · `Markdown` (view targeting a document,
  rebuilt `On<Insert, MarkdownDocument>`; plain `Node`/`Text`/`TextSpan`) ·
  block marker components on those nodes (`Heading { level }`, `Paragraph`,
  `CodeBlock { lang }`, `Quote`, `List`/`ListItem`, `Rule`, `Table`, `Image`)
  so hosts restyle or replace per block type · `LinkTarget(String)` + a
  `LinkClicked` `EntityEvent` · code-block spans from `HighlightSpans` (D15)
  mapped by the same capture → colour map as the editor; per-entity
  highlighter, not a global `Resource`. Scrolling is Bevy's `ScrollArea` +
  `Scrollbar`. Not worth it: per-block plugins/widgets (markers are enough);
  code blocks as a read-only `CodeEditor` by default (rope + tree-sitter +
  instanced renderer per chat message — offer it as a feature-gated variant
  where copy/selection matters); cross-block text selection (Bevy `Text` has
  none — deferred; ship per-code-block Copy and `copy_plain_text()`). The
  styled crate's `markdown(props)` scene generates entities from the document;
  the unstyled crate keeps the observer, which suits data-dependent structure.
- **D18 — Terminal is a screen, a session and a view, not one widget.** Today
  `BevyTerminal` requires ~25 components fusing model, view and interaction;
  `TerminalSession` holds both the VT (`Arc<Mutex<backend::Terminal>>`) and
  the PTY writer; `sync_grid_snapshot` (`bevsterm/src/pipeline.rs:~57-340`)
  is the one system that both reads the VT and writes the view. New parts:
  `TerminalScreen` (model: VT, scrollback, size, title, cwd, input mode,
  seqno; no UI; headless-testable — feed bytes, assert grid) ·
  `TerminalSession` (backend only: PTY under the `pty` feature, WebSocket,
  replay — bytes in, writer out) · `TerminalView { target }` (view: grid →
  instanced text, caret, scroll, per-view rebuild cache; `target` defaults to
  its own entity, so the common case is one spawn, and a separate screen
  entity enables several views of one session later) · `TerminalInput`
  (on the view, required by it; a read-only replay view removes it: keys
  mapped by a pure `encode_key(KeyCode, &Key) -> Option<VtKey>` and
  encoded by the VT, paste, mouse reporting; copy works without it) · `CommandBlocks` (opt-in data on the screen
  + `TerminalBlockFinished`/`Selected` events; block gutter/navigator UI
  deferred) · `TerminalPalette` (ANSI 16 style component). Scrolling is Bevy's
  `Scrollbar { target: view }` (U6). Not worth it: exposing the VT as a
  reflectable/BSN model (only metadata is public data, D12); separate caret or
  resize widgets (small systems tied to the view); multi-view per screen
  before someone asks for split panes on one session.
- **D19 — Generics only where Bevy uses them.** Bevy's public generics in
  `bevy_ui_widgets`/`bevy_feathers`/`bevy_input_focus` 0.20.1 are event
  payloads (`ValueChange<T>`, `FocusedInput<M>`, `VirtualKeyPressed<T>`) and
  `VirtualKeyboard<T>`; every widget is concrete. So: widgets, markers, models
  and plugins are concrete; our events are concrete and reuse Bevy's generic
  ones (`ValueChange<String>` for go-to-line/rename); providers are systems
  writing model components and callbacks are observers or `SystemId`s — no
  provider traits, generic or `dyn`. The one legitimate static-dispatch
  generic is internal text storage, `InstancedText<T: TextContent>`, and `T`
  stops there (`CodeEditor` is always rope, `TerminalView` always `String`).
  Reasons: generic plugins get per-type names (the root of U1/B4-style
  duplicate adds), BSN/Reflect need every instantiation registered, compile
  time. Existing trait objects: `dyn CodeHighlighter` and `dyn ParseSource`
  disappear (D15/D17, PR 3); `dyn ShellIntegration` → plain data;
  `dyn Write`/`MasterPty`/`ChildKiller` stay inside the backend (byte I/O,
  negligible cost); wezterm's `TerminalConfiguration` stays in `backend`.
- **D20 — Links between widgets are relationships.** Checked against
  `bevy_ecs-0.20.1`: a relationship can derive `FromTemplate` exactly as
  `ChildOf` does (`hierarchy.rs:94`, `#[relationship(relationship_target =
  Children)]`), so BSN can name the target (`EditorPartOf(#editor)`); when the
  target despawns, sources lose the relationship (`relationship/mod.rs:315-327`)
  or are despawned with `linked_spawn` (`:332-339`) — nothing dangles; the
  target gets a list of its sources for free; relationships may not point at
  their own entity unless `allow_self_referential` (`:97,169-171`). Bevy's own
  `Scrollbar` keeps a plain `target: Entity`; we keep using it as-is, but our
  own links follow `ChildOf`. The set:
  | Link | Relationship ↔ target | `linked_spawn` | Why |
  |---|---|---|---|
  | gutter parts, `GoToLine`, host-placed parts → editor | `EditorPartOf(editor)` ↔ `EditorParts` | no — parts live in the host's layout; on editor despawn they lose the link and render empty | host places them independently; editor enumerates its parts to update them |
  | terminal view → screen | `ViewOf(screen)` ↔ `ScreenViews` | no | several views per screen; **absent = view draws its own entity's screen** (no self-relationship needed) |
  | markdown view → document | `ViewOf`-style `ShowsDocument(doc)` ↔ `DocumentViews` | no | same rule: absent = own entity |
  | popups, text anchors, context menu → editor | **`ChildOf`** (anchor is a child of the editor, popup a child of the anchor, `Popover` needs that parent) | (despawn is recursive) | structure is ours; ancestry already identifies the editor |
  | `ListController` → its list | none — the list is inside the controller's own popup subtree | — | one-to-one inside our structure |
  | LSP document → editor | existing `LspDocumentOf` ↔ `LspAttachedDocuments` (bevy_lsp) | as today | already correct |
  Rule: relationship when the host links entities it places independently;
  `ChildOf` when the structure is ours; no raw `Entity` fields in public
  components.
- **D21 — Three layers, like Bevy: drawing, behaviour, appearance.** Bevy
  draws in `bevy_ui`/`bevy_text`/`bevy_ui_render` — even text caret and
  selection geometry is drawn there (`bevy_ui_render-0.20.1/src/text.rs:104`),
  styled by the `TextCursorStyle` data component
  (`bevy_text-0.20.1/src/cursor.rs:14`); `bevy_ui_widgets` is behaviour only
  (state, input, events, a11y; it never spawns visuals or computes geometry —
  an unstyled `Button` is invisible); `bevy_feathers` spawns the visual nodes.
  Ours: **drawing** = `bevy_instanced_text` (+ interaction); **behaviour** =
  the unstyled crates; **appearance** = `bevscode`. Inside the unstyled
  crates:
  1. *Decorations follow Bevy's text model, not rectangles.* Today
     `CodeEditor` requires a dozen pixel-rect components (`SelectionRects`,
     `CaretRects`, `IndentGuideRects`, `RulerRects`, `WhitespaceRects`,
     `BracketMatchRects`, `CursorLineRects`, `FoldHighlightRects`,
     `LinkRects`, `GlyphMarginRects`, `LineDecorationRects`;
     `types/marker.rs:8-50`) computed from line layout, and draws diagnostic
     squiggles as hand-built rects (`plugin/diagnostic_underlines.rs`). Bevy
     0.20 models text decorations as **attributes of a text run**, drawn by
     the renderer: `TextBackgroundColor`, `Underline` + `UnderlineColor`,
     `Strikethrough` + `StrikethroughColor` (`bevy_text-0.20.1/src/text.rs:1429-1500`,
     extracted in `bevy_ui_render-0.20.1/src/lib.rs:76,476-565`; colour falls
     back to `TextColor`); the caret and selection are state + a
     `TextCursorStyle` component, geometry by the renderer. Bevy has no link
     component (a link is an underlined span plus picking) and no underline
     style (no wavy). So, three kinds:
     - **Span attributes** on byte ranges, named after Bevy's components:
       upstream `TextFormat` (`bevy_instanced_text/src/view/glyph.rs:68`,
       already has `fg`, `bg`, weight, italic) gains `underline:
       Option<UnderlineStyle>` (`Solid | Wavy | Dotted | Dashed | Double` —
       `Wavy` etc. are our extension), `underline_color: Option<Color>`,
       `strikethrough: bool`, `strikethrough_color: Option<Color>`, colours
       falling back to `fg` as Bevy's fall back to `TextColor`. Producers
       write **layers** (syntax, semantic tokens, occurrence/document
       highlights, links, diagnostics, deprecated → strikethrough) that the
       drawing layer merges per attribute in a fixed order, instead of today's
       single-writer `LineStyles`. Diagnostics = a `Wavy` underline layer;
       links = a `Solid` underline layer + picking, exactly how a Bevy app
       makes a link; bracket match and occurrences = background layers.
     - **Caret and selection** = state (`CursorState`, `SelectionState`) +
       a style component like Bevy's `TextCursorStyle`; the drawing layer draws
       them (the terminal's caret too, replacing `bevsterm/src/cursor.rs`
       pushing rects).
     - **Row and column decorations**, which Bevy has no equivalent for:
       current-line and folded-line bands, indent guides, rulers — a small
       `RowDecorations` / `ColumnGuides` model drawn by the drawing layer.
     Behaviour emits only ranges/rows/columns + attributes; no geometry
     (U9; status in 0.1.0 and interim plan in §6 upstream).
  2. *Gutter parts are views over a `VisibleLines` model.* The editor
     publishes `VisibleLines` (buffer line, y, height, fold state, wrap
     continuation, from `DisplayLayout`); `LineNumbers` is a view drawing that
     as instanced text (content, so it stays unstyled); `FoldGutter`,
     `GlyphMargin`, `LineDecorations` are a click/hover behaviour + their
     models (fold ranges, markers, bars) — the chevron, icon and bar *nodes*
     are spawned by the appearance layer (or the host).
  3. *Popups have no visuals in the unstyled crate.* It ships the models
     (items, active index, content), the behaviours (`TextAnchor`,
     `ListController`, `Dismiss`, `HoverIntent`, accept → `Activate`) and the
     anchor node; the appearance layer spawns frames and rows from the model,
     as Feathers' list view takes rows from its caller. Without a styling
     layer, popups are invisible — like Bevy's own widgets.
  Content views stay in the behaviour crates because their structure *is* the
  data and they draw through the drawing layer: the text area, the terminal
  grid, line-number text, and the markdown view (plain nodes + block tags).
  **Enforced:** each unstyled crate's behaviour builds and tests under
  `MinimalPlugins` with no render plugins (a CI test next to the layering
  test).
- **D22 — Each part mirrors its nearest Bevy widget.** Checked against
  `bevy_ui_widgets-0.20.1`, `bevy_text-0.20.1` and `bevy_feathers-0.20.1`:
  | Our part | Nearest Bevy | Mirror |
  |---|---|---|
  | `TextEditor` input | `EditableText` (`bevy_text/src/editing.rs:109`): edits are `TextEdit` values queued in `pending_edits`, applied by one system (`apply_text_edits`, `:338`), then a `TextEditChange` `EntityEvent` (`:375`); key → edit mapping lives elsewhere in one platform-aware `FocusedInput` observer (`bevy_ui_widgets/src/text_input.rs:114-234`, `mac_host` at `:46`) | Input done upstream (D23): `TextEditQueue` holds Bevy's `TextEdit` as-is; the editor adds a `CodeEditQueue`, a rewrite step and the multi-selection apply loop. Original intent: `EditorEdit::Text(bevy_text::TextEdit)` reusing Bevy's vocabulary as-is (`Insert`, `Backspace`, `WordLeft(bool)`, `MoveToPoint`, `ScrollByLines`, …) and adds only what Bevy lacks (`Undo`, `Redo`, `Indent`, `Outdent`). Applied in one `EditorSystems::ApplyEdits` set, then `TextEditChange`-style event — replaces `TextEdited` and the ~40 `handle_*` systems in `widget/*.rs`; `OnEdit` stays as the one per-entity event carrying the frame's `ByteEdit`s (D23). Key mapping copies Bevy's table and `mac_host`. Reuse `TextReadWriteMode` (`ReadOnly` for viewers) and `EditableTextFilter` semantics. |
  | `CodeEditor` commands | none (Bevy's text input is deliberately not an editor, `editing.rs:49-50`) | Same queue: `CodeEdit` (`AddCursorAbove`, `ToggleFold`, `Fold(line)`, `FoldAll`, `ToggleComment`, `SelectNextOccurrence`, …). `EditorAction` and its leafwing derive leave the library; an app keymap pushes `TextEdit`/`CodeEdit`. |
  | `FoldGutter` | `Checkbox` (`Checked` + `ValueChange<bool>`, `checkbox.rs:25-29`); styled as Feathers `DisclosureToggle` (a checkbox with a chevron, `disclosure_toggle.rs:28-38`) | One checkbox-semantics toggle per visible foldable line, `Checked` = expanded, `ValueChange<bool>` → `CodeEdit::Fold/Unfold`. The styled layer uses Feathers' disclosure toggle; no custom chevron. |
  | `GlyphMargin` icons | Feathers `icon()` / `ThemedIcon` (`display/icon.rs:12-32`) | Styled layer spawns `icon()`; marker click is a `Button` → `Activate`. |
  | Completion | `ListBox` + `ListItem` + `ActiveDescendant`; Feathers list view rows (`listview.rs:38-113`) | As D13; the editor keeps focus and drives `ActiveDescendant`. |
  | Code actions, context menu | `MenuPopup` + `MenuItem` + `MenuEvent` | As D13/D16. |
  | Hover, signature help | `Popover` (`popover.rs:86`) | As D13. Bevy has no tooltip widget; `HoverIntent` stays ours. |
  | `Dismiss` | Dialog's `RequestClose` (`dialog.rs:45`): a propagating `EntityEvent`, the owner decides to despawn | Drop `Dismiss` as a closer: popups trigger `RequestClose` on Escape/outside click/focus loss; the editor (owner) closes them. |
  | Rename field, go-to-line field, future find bar | `TextInput` (`text_input.rs:71`, `EditableText` underneath); Feathers `text_input` | Use Bevy's text input, not our `TextEditor`. |
  | Markdown text | `Text` + `TextSpan` with span components — already the shape (`bevy_markdown/src/spawn.rs:4`) | Use Bevy's span components instead of workarounds: links get `Underline` (today only an `Href` marker, `spawn.rs:13`); inline code uses `TextBackgroundColor` (today it puts `inline_code_bg` in `TextColor`, `:367-377`); GFM strikethrough → `Strikethrough`; bold/italic → `TextFont.weight`/`.style` (`bevy_text/src/text.rs:694-698`) instead of swapping font handles (`spawn.rs:457-470`). |
  | `TextStyle` (drawing layer, was `TextFormat`) | `TextFont.weight: FontWeight`, `.style: FontStyle` | 0.1.0 has `font_weight: Option<FontWeight>`; `italic: bool` → `FontStyle` is U12. |
  | `TerminalInput` | `text_input`'s `FocusedInput` observer | Same shape: one observer encoding keys to bytes. Selection in the view behaves like `TextReadWriteMode::ReadOnly`. |
  | Editor/terminal/markdown tabs | `TabList` + `Tab` + `SelectedTab` (`tabs.rs:55-90`) | Host's job (already §3.1). |
  | Scrolling | `ScrollArea`, `Scrollbar` | As before (U6). |
  Nothing in Bevy is close to: the code editor core, `VisibleLines`, `TextAnchor`, `HoverIntent`, the terminal screen. Those stay ours, in the same shapes.
- **D23 — `bevy_instanced_text_editor` is an editing policy layer on upstream's input.**
  Re-checked against `bevy_instanced_text{,_core,_widgets}-0.1.1`. Upstream owns,
  in the Bevy shape D22 asked for: the edit queue (`TextEditQueue` of Bevy's
  own `bevy::text::TextEdit`, `_core/src/edit.rs:233`), keyboard → `TextEdit`
  (`_widgets/src/keyboard.rs:22`, `key_to_edit` is public), IME, caret-follow
  scroll, focus-lost collapse and pointer selection — all gated on
  `TextEditable` + `TextEditQueue` (`_widgets/src/ime.rs:116-119`,
  `keyboard.rs:91-93`) — plus the multi-selection *model*
  (`SelectionCollection`, `SelectionCollection::adjust` shifting selections by
  an `EditDelta`, `_core/src/selection.rs:260,414`), anchors, and the content
  hook `EditableContent::replace_chars` that every destructive edit goes
  through. It does **not** apply edits to more than one selection
  ("any command collapses secondary cursors", `edit.rs:43`), keeps display-row
  motion `pub(crate)` (`visual_motion.rs:62`) with one `PreferredCaretX` per
  view, reports no edit ranges (`TextEditApplied` carries only the entity, like
  Bevy's `TextEditChange`), and has no undo — the same gaps as Bevy's
  `EditableText` (`bevy_text-0.20.1/src/editing.rs:46-62`: "not intended to
  form the basis for a full-featured text editor", undo "planned"). Those gaps
  are editor policy, so they stay here; upstream stays Bevy-scoped (D24). The
  layout follows parley, which Bevy's text input is built on: the layout owner
  exposes public per-selection motions (`parley-0.9.0/src/editing/selection.rs:180-396`)
  and the editor runs the loop.
  1. **`RopeBuffer` journals its own edits.** Its `EditableContent::replace_chars`
     (and every other mutating method) appends a `ByteEdit` (byte range,
     row/column points, removed and inserted text) to a journal inside the
     content. No path can mutate text without being recorded — today's
     unrecorded paths (B17, B18) disappear structurally.
  2. **Upstream's input as-is.** `TextEditor` = `InstancedText<RopeBuffer>` +
     `TextEditable` + `TextEditQueue` (+ `TextEditFilter`), so keyboard mapping
     (`TextInteractionBindings`, platform defaults — we don't copy Bevy's
     table), IME, caret-follow scroll and pointer selection come from upstream.
     Keys upstream doesn't map (Tab, undo/redo) bubble to the editor's one
     `FocusedInput` observer.
  3. **One apply system**, ordered before `TextEditSystems::ApplyEdits`. It
     drains `TextEditQueue` (`pending()` + `clear()`, public) and a
     `CodeEditQueue` of editor commands (`Undo`, `Redo`, `Indent`, `Outdent`,
     plus D22's `CodeEdit` set). Per command it first **rewrites**
     (`Insert("\n")` → auto-indent, `Insert("(")` → auto-pair/surround, Tab on
     a multi-line selection → `Indent`; one pure function replacing today's
     `input/keyboard.rs`, `input/auto_indent.rs` and `dispatch.rs`
     `emit_newline_with_indent`), then **applies it to every selection**,
     last-in-document first: upstream's public `apply_text_edit` on a
     one-selection `SelectionState` (display-row motions through U15), the
     others shifted with `SelectionCollection::adjust`, overlapping ones
     merged. Async paste keeps its `ClipboardRead` in an editor component
     (upstream's is private to `TextEditQueue`).
  4. **One emit system** after the apply drains the journal into one
     `EditHistory` transaction per command and triggers one
     `OnEdit { entity, edits: Vec<ByteEdit> }` `EntityEvent` carrying every
     change in order. Tree-sitter, LSP incremental sync and fold shifting
     replay the list (fixes B3, B17, B18).
  Kept here: `RopeBuffer` + journal, `EditHistory`, the rewrite, the
  multi-selection apply loop, `OnEdit`, word boundaries with configurable
  separators (one copy; today three — `cursor_movement.rs:74-170`,
  bevscode `input/word_boundary.rs`, upstream `Selection::expand_word`, which
  has no separator set). Deleted: `widget/*` (~1 080 lines, the `handle_*`
  systems), the ~36 entity-less `*Requested` messages (`text_edit.rs`),
  `typing.rs`, the display-row half of `cursor_movement.rs` (after U15),
  `EditApplySet`/`EditEmitSet`, the single-slot `pending_byte_edit`, and the
  `Local<HashMap<Entity,_>>` caches (`plugin.rs:118,136`).
- **D10 — Syntax colours: a normal preset, light or dark variant.**
  `SyntaxColors` defaults to a conventional preset with two variants, picked
  by the same `TextColor` luminance rule as D4 (`bevy_color` `Luminance`). A fixed single preset would be
  unreadable on one of the two. Hosts override by inserting `SyntaxColors`;
  the styled layer maps it from tokens.

## 3. Target crate graph

```
bevy_tree_sitter          ecs only; no ui                                  ← leaf
bevy_markdown             ui+text; grammars opt-in; colours derived       (unstyled)
bevy_lsp                  protocol only — already right
bevy_instanced_text_editor rope editing primitives
bevy_code_editor*         unstyled code editor: behaviour, state, events, provider-agnostic popup models
bevy_code_editor_lsp      adapter: bevy_lsp → editor models (D14)
bevsterm                  unstyled terminal
bevscode                  styled layer (Feathers): tokens, sync, popup chrome — for editor, terminal, markdown
apps/bevscode             the IDE bin: all policy (keymap, shell, file I/O, window, theme choice)
examples/                 one small example per host scenario; shared `common` module
```
\* `bevy_code_editor` (D8).

Layering test (`cargo metadata`): no crate except `bevscode` depends on
`bevy_feathers`; no crate in this workspace depends on tempera, `bevy_resvg`
or `bevy_ui_text_input`; unstyled crates' tests run with no styled plugin.

### 3.1 Widget catalogue (the v1 public surface)

Component names follow Bevy's: plain nouns, no crate prefix (`Button`,
`Slider`, `ListBox`, `Scrollbar`). "Targets" = points at another widget the
way `Scrollbar { target }` does (D11). Opt-in = enabled by inserting the
component on the target widget.

**`bevy_instanced_text_editor`** — primitive
| Widget | What it is |
|---|---|
| `TextEditor` | Plain editable rope-backed text area: `InstancedText<RopeBuffer>` + upstream `TextEditable` (keyboard, IME, caret, pointer selection, clipboard via `TextEditQueue`) + our apply loop over every selection, `EditHistory` undo/redo and `OnEdit { edits }` from the `RopeBuffer` journal (D23). No code features. Use for large plain-text fields, logs, notes. (Bevy's `EditableText` covers small fields.) |

**`bevy_code_editor`** — unstyled
| Widget | Kind | What it is |
|---|---|---|
| `CodeEditor` | core | `TextEditor` + code behaviour: syntax state, fold state, bracket pairs, multi-cursor, auto-edit, indentation. Spawns no children. |
| `VisibleLines` | model on editor | Visible buffer lines with y, height, fold state, wrap continuation — what every gutter part draws from (D21). |
| `LineNumbers` | view, `EditorPartOf` editor | Line-number column as instanced text over `VisibleLines`; click selects line. |
| `FoldGutter` | behaviour, `EditorPartOf` editor | Fold-toggle clicks over `VisibleLines` + `FoldRanges`; chevron nodes from the appearance layer. |
| `GlyphMargin` | behaviour, `EditorPartOf` editor | Per-line marker model (breakpoints, diagnostics); click fires `GlyphMarginClicked`; icon nodes from the appearance layer. |
| `LineDecorations` | behaviour, `EditorPartOf` editor | Per-line bar model the host supplies (git change, diagnostics) — today's `GutterDecorations`/`LineDecoration` (`plugin/gutter_decorations/bars.rs:21-61`). |
| `GoToLine`, `EditorContextMenu` | targets editor | D16. |
| span-attribute layers, `RowDecorations`, `ColumnGuides` | models on editor | Underline (incl. wavy) / strikethrough / background per byte range, Bevy-named; row bands; column guides; spans drawn upstream; merged into one `LineStyles`, and row/column bands as `RowRect`s, by the editor (D21, D24). |
| `IndentGuides`, `Rulers`, `WhitespaceMarkers`, `BracketMatch`, `CurrentLine`, `OccurrenceHighlight` | opt-in on editor | Text-overlay decorations. |
| `DetectLinks` | opt-in on editor | URL detection + underline; click fires `OpenLinkRequested` (host opens it). |
| `DiagnosticUnderlines` | opt-in on editor | Squiggles from host- or LSP-supplied diagnostics. |
| `CompletionPopup`, `HoverPopup`, `SignatureHelpPopup`, `CodeActionsPopup`, `RenamePopup` | model + behaviour, `ChildOf` a `TextAnchor` | Provider-agnostic models + Bevy widget behaviours + `HoverIntent`/`ListController`/`Dismiss` (D13); no visuals (D21); propose, host/editor applies. |
| `InlayHints`, `DocumentHighlights` | opt-in on editor | Overlays from provider-agnostic models. |

**`bevy_code_editor_lsp`** — adapter (D14): `LspPlugin` data → the models above; no widgets of its own.
| — | Bevy's own | `Scrollbar { target: editor }` (needs U6). |

**`bevy_terminal_emulator`** — unstyled (D18)
| Part | Kind | What it is |
|---|---|---|
| `TerminalScreen` | model | VT state, scrollback, size, title, cwd, input mode; fed bytes; no UI; headless-testable. |
| `TerminalSession` | backend | PTY (`pty` feature), WebSocket or replay: bytes in, writer out. |
| `TerminalView` | view, targets a screen (default: own entity) | Grid → instanced text, caret, scroll. |
| `TerminalInput` | on view (required; remove for read-only) | Key encoding, paste, mouse reporting. Copy works without it. |
| `CommandBlocks` | opt-in on screen | OSC 133 blocks + `TerminalBlockFinished`/`Selected`. |
| `TerminalPalette` | style component | ANSI 16 colours, derived/standard default. |
| — | Bevy's own | `Scrollbar { target: view }` (needs U6). |

**`bevy_markdown`** — unstyled (D17)
| Part | Kind | What it is |
|---|---|---|
| `MarkdownDocument` | model | Parsed `Vec<Block>` from CommonMark or any provider. |
| `MarkdownSource` | convenience | Source string parsed into a document on insert. |
| `Markdown` | view, targets a document | Plain `bevy_ui` nodes per block, tagged `Heading`, `Paragraph`, `CodeBlock`, `Quote`, `List`/`ListItem`, `Rule`, `Table`, `Image`. |
| `LinkTarget` | on link spans | Click fires `LinkClicked`; host opens it. |
| — | Bevy's own | `ScrollArea` + `Scrollbar { target }`. |

**`bevscode`** — styled (Feathers, BSN scene functions, D12)
| Scene | Assembles |
|---|---|
| `code_editor(props)` | row of `GlyphMargin`, `LineNumbers`, `FoldGutter`, `CodeEditor`, `LineDecorations`, Feathers scrollbar, plus the LSP popups when `lsp` is on; themed; default gutter icons. |
| `line_numbers(props)`, `fold_gutter(props)`, `glyph_margin(props)`, `completion_popup(props)`, … | each part styled on its own, for hosts building a custom layout from styled parts. |
| `terminal(props)` | `Terminal` + scrollbar, ANSI palette from tokens. |
| `markdown(props)` | `Markdown` themed from tokens. |
| `BevscodeTheme` helpers | token constants + extension of Feathers' dark theme. |

**Not widgets in v1 (deliberately):**
- App features — tabs (Bevy has `TabList`, `bevy_ui_widgets-0.20.1/src/tabs.rs`), file tree, breadcrumbs, status bar, command palette, go-to-line box: `apps/` or the host. `GotoLineState` (`types/goto_line.rs:12`) becomes a `GoToLine` `EntityEvent`.
- Unbuilt features — minimap, sticky scroll, find/replace (settings deleted in §4). Find/replace is the strongest candidate for a later targeting widget (`FindBar { target }`).

## 4. Settings and appearance

Today `settings/` mirrors VSCode's options: ~22 components, ~220 fields. A
rough grep (fields never read outside `settings/`; destructuring may be
miscounted) finds ~80 unread fields, and `Minimap`, `StickyScroll` and `Find`
are only registered and required — those features don't exist.

### 4.1 Behaviour settings to keep (per-entity components)

| Component | Keep | Drop / move |
|---|---|---|
| `Indentation` | tab size, insert spaces, detect | |
| ~~`Wrapping`~~ | — | Deleted: wrap on/off is Bevy's `TextLayout` (`LineBreak::NoWrap` vs word wrap), the wrap column and indent are upstream `TextWrap { width, indent_px }` (0.1.1 wraps to the node by default, like `Text`). `word_break`, `wrapping_strategy` were unread. |
| `ReadOnly` | marker component | was `Misc::read_only` |
| `AutoEdit` | auto-closing pairs, auto-indent, surround, pair list | `format_on_type`, `format_on_paste`, `linked_editing`, `trim_auto_whitespace`, `auto_indent_on_paste`, `auto_closing_comments`, `auto_closing_delete` (unread / LSP-app policy) |
| `Gutter` | line numbers off/on/relative, fold controls, glyph margin | `GutterConfig` pixel bands are derived layout, not settings |
| `Folding` | enabled, highlight folded | `strategy` (unread) |
| `Selection` | word separators, cursor limit | 9 unread fields |
| `Decorations` | on/off: whitespace, rulers, indent guides, bracket match, current line, links | all colours → §4.2 |
| `LspConfig` | per-feature enable, delays, trigger chars | 7 popup colour/size fields → styled layer |
| `Placeholder` | text | |

Delete: `Minimap`, `StickyScroll`, `Find`, unread `Suggest` fields (code lens,
inline suggest, sticky hover, …), `Performance` (all 3 unread), `Padding`
(→ `Node::padding`), `Misc::{automatic_layout (→ host layout), mouse_style
(→ host cursor policy / `EntityCursor`), contextmenu, drag_and_drop,
accessibility_support}`. `InlayHints.font_size` → scale relative to `TextFont`.

### 4.2 Appearance components (unstyled crate, derived defaults)

| Need | Use |
|---|---|
| font, size, line height | Bevy `TextFont`, `LineHeight` |
| default text colour | Bevy `TextColor` |
| editor background | Bevy `BackgroundColor` (stop `sync_background_from_theme` overwriting it, `editor_ui.rs:372`) |
| caret, selection | `TextCursorColor`, `TextSelectionColor` (already in `bevy_instanced_text_interaction`) |
| syntax | `SyntaxColors`: map tree-sitter capture name → colour (replaces 17 fixed fields; `number`/`parameter` unread). Default: preset by background luminance (D10) |
| gutter, line highlight, guides, whitespace, rulers, links, fold, bracket match | `EditorDecorationColors`, defaults = `TextColor` / `BackgroundColor` mixes |
| bracket pairs | `BracketPairColors` |
| diagnostics | `DiagnosticColors` (only hue-bearing defaults: red/yellow/blue/grey) |
| terminal | bevsterm `TerminalPalette` (16 ANSI) — default derived or xterm standard |
| markdown | inherit `TextColor`; headings/code via the same derived mixes |

`EditorTheme` (one 16-colour bundle defaulting from `tempera::ColorPalette::dark()`,
`settings/theme.rs:22-55`) is deleted.

## 5. Real bugs (fix first, each with a failing-first regression test)

| # | Crate | Where | Bug | Verified |
|---|---|---|---|---|
| B1 | tree_sitter | `pipeline.rs` `parse_dirty` (InFlight branch) | Edits applied to `SyntaxTree.tree` during an in-flight parse are discarded when the result lands; the next incremental parse gets a tree that doesn't match the text. The huge-edit `tree = None` reset is undone the same way. | yes |
| B2 | tree_sitter | same | `dirty_rows` overwritten with the launch-time value; nothing clears it. | — |
| B3 | editor | `input/editing.rs:8-25` → `syntax_highlighting.rs:345`, `folding.rs:336`, `display_map/plugin.rs:178`, `lsp_ui/event_listeners/edits.rs` | `OnEdit` (has entity) bridged into entity-less `TextEdited`; every editor applies every edit. | yes |
| B4 | bevsterm | `plugin.rs:36` + `:176` | `TerminalPlugins` adds `InstancedTextInteractionPlugin::<String>` and then `TerminalPlugin`, which adds it again ⇒ duplicate-plugin panic (`bevy_app-0.19.0/src/app.rs:550`). Hits `examples/terminal.rs` (uses the group); `terminal_editor.rs` uses `TerminalPlugin` alone and doesn't. | code yes |
| B5 | bevsterm | `messages.rs` | `TerminalExited` never written. | yes |
| B6 | bevsterm | `session/mod.rs:96-97` | Spawn failure despawns the host's entity. | — |
| B7 | bevsterm | `session/mod.rs:225-229` | Removal observer `kill()`+`join()`s on the main thread; a child that doesn't exit promptly stalls the frame. | — |
| B8 | bevsterm | `viewport.rs:46`, `session/mod.rs:56` | `scale_factor() as u32` truncates 1.5→1; reads `PrimaryWindow`. | — |
| B9 | editor | `plugin/editor_ui.rs:520-562` | Cursor icon follows focus, not hover, on `PrimaryWindow`; fights Feathers' `CursorIconPlugin` (`bevy_feathers-0.19.0/src/cursor.rs:85-120`). | — |
| B10 | editor | `plugin/editor_ui.rs:674-732` | Separator is one global world-space `Sprite` from `Startup`. | — |
| B11 | editor | `input/dispatch.rs:499-612` | `execute_editor_action` fires when any entity has focus. | — |
| B12 | editor | `input/mouse.rs:655-692`, `links/input.rs:27-43` | Hover state never reset on `Pointer<Out>`. | — |
| B13 | editor | `plugin/links/input.rs:145-154` | `open_url` doesn't compile on wasm32; app policy. | — |
| B14 | editor | `lsp_ui/completion.rs:211-260` | Fuzzy matcher rebuilt per call / keypress. | — |
| B15 | markdown | `tree_sitter.rs` `highlight()` | Synchronous per-block parse on the main thread. | — |
| B16 | editor | `bevy_instanced_text_editor/src/widget/text_input.rs:37-61`, `input/keyboard.rs:289-357` | Multi-cursor edits only the primary: secondary cursors are added (`input/handlers/multi_cursor.rs`), drawn (`plugin/cursor.rs:145`) and cleared, but typing, deleting and moving use `selections.primary()` only. | code |
| B17 | editor | `input/keyboard.rs:347-352` | Auto-surround inserts with `buffer.insert_char` directly: not in `EditHistory` (not undoable), no `OnEdit`, no `pre_edit_rope` ⇒ tree-sitter, folds and LSP never hear of it. | code |
| B18 | editor-core | `bevy_instanced_text_editor/src/editing.rs:93` | `pending_byte_edit` is one slot overwritten per `replace_range`; two recorded edits in a frame ⇒ tree-sitter and folds see only the last (LSP survives by diffing `pre_edit_rope`). | code |
| B19 | editor | `FoldState::display_to_actual_line` / `actual_to_display_line` at 24 call sites in `input/mouse.rs`, `plugin/{cursor,brackets,ui_elements,diagnostic_underlines}.rs`, `plugin/links/overlay.rs`, `plugin/gutter_decorations/{common,chevrons}.rs` | Row geometry from folds × fixed line height ignores soft wrap and per-row heights; with `Wrapping::word_wrap` (now mapped onto `TextLayout`, PR 0a) clicks, gutter marks, bracket/link overlays land on the wrong row. `DisplayLayout` already folds (via `HiddenLines`) and wraps. | code |

## 6. Findings by crate (ranked)

### bevy_tree_sitter — clean leaf, sharpen the API
Already right: no ui/render deps; per-document components; async parse; adds no plugins.
1. `SyntaxTree::edit(InputEdit)` owned by the crate; queue and replay onto in-flight results (B1).
2. `SyntaxTreeUpdated { entity, changed_rows }` `EntityEvent` instead of polling `Changed<SyntaxTree>`.
3. Immutable `ParseInput` component + `On<Insert>` instead of the per-frame `ParseSourceComp(Arc<dyn>)` pull; deletes bevscode's `Arc<RwLock>` shim.
4. `bevy_tasks::futures::check_ready` instead of `futures_lite::block_on(poll_once)`.
5. Private fields, `dirty_rows` as ranges, `Parsing` marker, public `SyntaxParseSystems`.
6. Drop whole-`arborium` re-export; dead `ParseSource::apply_edit`; log parser-build failures. *(done: #46, #45, #43; items 1–5 above likewise landed in §8 items 1–3.)*

### bevy_markdown
1. Optional `tree-sitter` + `lang-*` features; narrow Bevy features; `default_font` to dev-deps.
2. `#[component(immutable)] Markdown` + `On<Insert>` rebuild (drop `queue_silenced`/`flush`).
3. Delete the dark palette; colours derived from the root's `TextColor` (D4).
4. Sizes: `MarkdownFonts` (`Handle<Font>` fields) and `MarkdownSpacing` (`base_font_size: 14.0`, px gaps; `theme.rs:11-71`) → inherit the root's `TextFont`; headings as `FontSize::Rem` multiples (`bevy_text-0.19.0/src/text.rs:499`), `LineHeight::RelativeToFont`, gaps in `Val` relative to font size.
5. `MarkdownHighlighter` global `Resource` (`highlight.rs:26`) → per-entity component; one shared capture-name → colour map with the editor's `SyntaxColors` instead of a second `SyntaxColors` (`tree_sitter.rs:53-66`).
6. New feature (nothing handles clicks today; `MarkdownLink` is data only, `spawn.rs:15`): `MarkdownLinkClicked` `EntityEvent` from a `Pointer<Click>` observer. Plus `MarkdownSystems`, `Reflect`, async/cached highlight (B15).

### bevy_lsp
Already the model. Callers stop adding `LspPlugin`; lifecycle `info!` logging (`client/mod.rs:173-212,355-360`, `plugin.rs:278`) → `debug!`.

### bevy_instanced_text_editor
0. Target shape: D23 (journal, upstream input, one apply loop over all selections, one `OnEdit`).
1. Stop adding `InstancedTextInteractionPlugin::<RopeBuffer>` / `TextContentPlugin::<RopeBuffer>` (`plugin.rs:50-51`) → group members / `finish()` assert.
2. `OnEdit` `EntityEvent` only, carrying `Vec<ByteEdit>`; the entity-less `*Requested` messages are deleted (commands go through `TextEditQueue` / `CodeEditQueue`, D23).
3. `Local<HashMap<Entity,_>>` caches (`plugin.rs:118,136`) → per-entity components.
4. Narrow Bevy features; `arboard` clipboard and `default_font` opt-in (nothing in this crate, the editor or bevsterm references `default_font` — UNVERIFIED that nothing needs it).

### Editor (today `bevscode`, becomes `bevy_code_editor` + `bevscode`)
1. **Plugin hygiene (D2):** remove adds of `InputFocusPlugin`/`InputDispatchPlugin` (`plugin/mod.rs:165-169`; already in `DefaultPlugins`, `bevy_internal-0.19.0/src/default_plugins.rs:16,18`), `SvgPlugin` (`editor_ui.rs:151`), `TreeSitterPlugin` (`syntax_highlighting.rs:409`), `LspPlugin` (`plugin/lsp.rs:43`), `ThemePlugin`/`TemperaPlugin` (`ui_kit/mod.rs:111,138`), `BevyMarkdownPlugin` (`lsp_ui_tempera/mod.rs`), `BevscodePalettePlugin`, and `bevy_instanced_text`'s `GlyphAtlasPlugin`/`InstancedTextRenderPlugin`/`InstancedTextPlugin` (`plugin/mod.rs:257-259`); `LspRequest` message self-registration (`plugin/mod.rs:200-207`).
2. **No window coupling:** delete `AutoResizeViewport` + auto-insert (`editor_ui.rs:320-333,506-518`); cursor icon = required `EntityCursor` (D9) — delete `sync_cursor_icon` (B9); separator as a UI child node (B10); `disable_scroll_beyond_last_line` override (`editor_ui.rs:~405`) removed; rewrite stale `lib.rs` docs.
3. **Per-entity events:** B3; `FoldStateChanged`, `SetLanguageRequested`, `GlyphMarginClicked`, `SaveRequested`, `OpenRequested` → `EntityEvent`s.
4. **Input (D9):** intrinsic keys in one `FocusedInput<KeyboardInput>` observer; every other command an `EntityEvent` the app binds; leafwing, `EditorAction` keymap and the `PostStartup` singleton `EditorInputManager` leave the library; B11; `Option<Res<ButtonInput>>`; hover reset (B12).
5. **Focus and accessibility:** upstream 0.1.1 gives every selectable view `TabIndex` (so Bevy's `PointerFocusPlugin` no longer drops focus on click) and an `AccessibilityNode`; drop our own `TabIndex` require (`types/marker.rs:49`) and add no a11y node; focus via `InputFocus` only.
6. **Popups onto Bevy widgets:**
   - Placement: `Popover` (`bevy_ui_widgets-0.19.0/src/popover.rs:86`) takes its anchor from the popup's `ChildOf` parent, so the popup is a child of a zero-size **caret anchor node** that is itself a child of the editor (despawn still cascades). The anchor node is hand-positioned from `BufferAnchorParam` and hidden when the anchor row scrolls out of view (keeps today's `anchor.rs:~70-80` behaviour). `Popover` clamps to the render target, not the editor; the half-line overlap (`anchor.rs:~85-95`) becomes a `PopoverPlacement` gap. `OverrideClip` (`bevy_ui-0.19.0/src/ui_node.rs:2418`) + `GlobalZIndex`. Placement test for in-bounds cases.
   - Completion / code-action lists: `ListBox`/`ListItem`/`ActiveDescendant` (`bevy_ui_widgets-0.19.0/src/list.rs:29,41,52`), `Selected` (`bevy_ui-0.19.0/src/interaction_states.rs:98`), `ScrollIntoView` (`scrollbar.rs:41`), `Activate` to accept; rows updated in place, not respawned (`chrome.rs:130`). The editor keeps `InputFocus` while the list is open, and `ListBox` only navigates when it has focus itself (UNVERIFIED, `list.rs:~47`), so the editor's key observer writes `ActiveDescendant`.
   - Hover popup: `ScrollArea` (`scrollarea.rs:19-47`) replaces the hand-rolled `Pointer<Scroll>` + `SCROLL_LINE_PX = 18.0` (`lsp_ui_tempera/hover.rs:77-120`).
   - Rename: Bevy's `EditableText` (`bevy_text-0.19.0/src/editing.rs:106`, `EditableTextInputPlugin` at `bevy_ui_widgets-0.19.0/src/text_input.rs:486`) replaces the hand-rolled field and fake caret (`lsp_ui_tempera/rename.rs:1-101`); focus moves to it; `ValueChange`/`Activate` report; the "rename owns keyboard" early return (`dispatch.rs:~506`) goes.
   - Dismiss-on-leave: `Hovered` (`bevy_picking-0.19.0/src/hover.rs:339`, covers descendants) on the popup root replaces `PopupBackref` + `Over`/`Out` observers + `PopupObserversAttached` + `pointer_in_popup`; popup↔editor `editor: Entity` / `popup_entity: Option<Entity>` pairs → `ChildOf`/relationship.
   - Cargo: the unstyled crate enables `bevy/bevy_ui_widgets` and asserts `UiWidgetsPlugins` in `finish()` (only in `DefaultPlugins` with that feature, `default_plugins.rs:99-100`).
7. **Policy out:** fuzzy matching (B14), buffer-word completion (`WordCompletionItem`/`WordsCompletionMode`), MRU re-ranking (`recent_by_prefix`) and unicode kind glyphs (`lsp_ui/completion.rs:62-78,138-160,275-360`) → an opt-in `CompletionFilter`/provider, glyphs to the styled layer; `open_url` → `OpenLinkRequested` + opt-in handler (B13); same-file rename apply → opt-in `*_self_update`; `spawn_language_service` (`lsp_ui/session.rs:~30`, spawns a process) → `apps/`.
8. **Settings/appearance (§4):** prune; delete `EditorTheme`; derived-default appearance components.
9. **Composable gutter (D11):** today `setup_gutter_text_view` polls every frame and spawns an absolute `GutterContainer` child per editor (`plugin/line_numbers.rs:83-130`) with fixed px bands from `GutterConfig`, linked by raw `editor: Entity` (`types/gutter.rs:33-41`), and the editor pads its text to make room. Becomes the separate `LineNumbers` / `FoldGutter` / `GlyphMargin` / `ChangeBars` widgets; `GutterConfig`, `GutterContainer`, the band layout and the editor's gutter padding go away. Icons: today 8 bundled Iconoir SVGs rasterised by `bevy_resvg` into a global `IconAtlas` at `PreStartup` (`gutter_decorations/icons.rs:1-140`); unstyled `GlyphMargin` draws a host-supplied `Handle<Image>` per marker as `ImageNode` (tint via `ImageNode.color`), chevrons rotate via `UiTransform`, no bundled icons; the styled crate ships them. Overlay decorations become opt-in components (indent guides, rulers, whitespace, bracket match, current line), slimming `CodeEditor`'s ~45 required components (`types/marker.rs:8-50`).
10. **ECS idioms:** gutter `editor: Entity` fields + `Without<…>` setup polling → `On<Add, CodeEditor>` + `ChildOf`/relationship; `#[require(HiddenLines, LineStyles, EditorSyntaxState)]`; per-entity pointer observers; link-overlay rescan gated on change; `ScrollAnimator`/`PendingActionFollowup` touched every frame; entity-keyed `Local` caches (`display_map/plugin.rs:181`, `input/handlers/folding.rs:140-141`, `lsp_ui/event_listeners/completion_apply.rs:76`) and the global `Local<u64>` edit version (`input/editing.rs:12`) → per-entity components; per-plugin `register_type`; `Reflect` on `lsp_ui` components; `InlineDecorationsTheme` per editor; `info!` on every char-width change (`editor_ui.rs:~752`) → `debug!`.
11. **Cargo:** drop `tempera`, `bevy_resvg`; `fuzzy-matcher` optional; `lsp` no longer drags all markdown grammars; default features `["clipboard","leafwing"]` → none (leafwing leaves; clipboard opt-in).

### bevsterm
1. B4, B5, B6; drop input-focus adds (`plugin.rs:30-35`) and the `bevy_instanced_text` render/atlas plugin adds in `TerminalPlugins` (`plugin.rs:166-176`); drop dead `leafwing-input-manager` dep; stop `register_type` of upstream types (`plugin.rs:~146-150`).
2. No `PrimaryWindow` (`session/mod.rs:50`, `viewport.rs:43`) — `ComputedNode::inverse_scale_factor()`; drop `bevy_window` (B8).
3. `TerminalEventLoopRegistry` → private `PtyHandle` component with non-blocking `Drop` (B7); entity-keyed `Local` caches (`pipeline.rs:60`, `clipboard.rs:197`) → components.
4. ~21 entity-targeted `Message`s → `EntityEvent`s.
5. No default shell/cwd (D9); shell integration injection stays opt-in.
6. ANSI palette as a plain component with a derived/standard default (D4); tokens in the styled layer.
7. `#[require(EntityCursor)]`; `TabIndex` and `AccessibilityNode` come from upstream's `SelectableText` (0.1.1).
8. Default features `["arboard","pty"]`: `pty` stays default (it *is* the terminal); `arboard` opt-in.

### Upstream: bevy_instanced_text — status in 0.1.0 (crates.io)
Checked against the published sources (`bevy_instanced_text{,_core,_render,_widgets}-0.1.0`).
| # | Ask | 0.1.0 | Evidence / what's left |
|---|---|---|---|
| U1 | No Bevy plugin adds | **Done** | `_widgets` adds no input/focus/picking plugins (crate docs); only its own `SharedInteractionPlugin` / `TextEditingPlugin<T>` behind `is_plugin_added` (`_widgets/src/plugin.rs:155-162`). `InstancedTextPlugins` = atlas + text + render only. |
| U2 | No `IsDefaultUiCamera` | **Done** | No occurrence. |
| U3 | Font sizes against real target + `RemSize` | **Mostly** | `font_size_px_with(size, viewport, rem)` exists and measurement uses `ComputedUiRenderTargetInfo` + `RemSize` (`_core/src/view/measurement.rs:255-266`); 1280×720 only as a no-target fallback. `font_size_px` (fixed 1280×720, `view/font.rs:245-249`) is still public — **our call sites must use `_with`** (PR 0a). |
| U4 | Atlas scale per target, not `PrimaryWindow` | **Done** | From `ComputedUiRenderTargetInfo::scale_factor` (`_core/src/atlas.rs:718-726`). IME still enables on `PrimaryWindow` (`_widgets/src/ime.rs:39`) — same as Bevy's own `text_input.rs:585`, so acceptable. |
| U5 | Headless without `RenderApp` | **Done** | `_render` is an optional feature; pipeline plugin returns when `RenderApp` is absent (`_render/src/pipeline.rs:56`). |
| U6 | Scroll range for Bevy `Scrollbar` | **Done (0.1.1)** | Unwrapped views report their widest line as content width, and the measured rows match the rows the view draws, so Bevy's `Scrollbar { target }` works on a view both ways (headless tests against a real `Scrollbar`). A `width: auto` unwrapped view now grows to its widest line, like `Text`, so editors need a sized or flex-constrained node. |
| U7 | `bevy_clipboard` | **Done** | `bevy::clipboard::Clipboard` (`_core/src/clipboard.rs:4`); `system_clipboard` feature. |
| U8 | Non-generic plugin | **Not done — dropped** | Still `TextEditingPlugin<T>`, `InstancedTextWidgetsPlugin<T>`, `SelectionRenderPlugin<T>`, each idempotent. Fine: the `RopeBuffer` crate adds its `<RopeBuffer>` instances once; D19 unchanged. |
| U9 | Decorations the Bevy way | **Partly** | Done: `TextStyle.decoration: TextDecoration` = `UNDERLINE \| STRIKETHROUGH \| SQUIGGLE` with font-reported metrics, view-level Bevy `Underline`/`Strikethrough` honoured with per-run opt-out, `link` on runs, `font_weight: Option<FontWeight>` (`_core/src/view/glyph.rs:175-260`); caret/selection colour from Bevy's `TextCursorStyle` (`_core/src/color.rs:3-53`). Left: per-decoration colour (no `UnderlineColor` equivalent; uses `fg`), `italic: bool` vs `FontStyle`, style **layers** (`LineStyles` is still single-writer, `view/text_style.rs:64-76`), row/column decorations are still pixel `RowRect`s in `TextUnderlays`/`SelectionUnderlays`/`TextOverlays` (`view/overlay.rs:17-60`). |

Consequences here:
- D21 decorations: diagnostics = `SQUIGGLE`, links = `link` + `UNDERLINE`, deprecated = `STRIKETHROUGH`, bracket match/occurrences = `bg` — all spans, no rects. `bevy_code_editor` merges its producers (syntax, semantic, highlights, links, diagnostics) into the one `LineStyles` in a single system (fixed order; layering is the editor's job, D24). Current-line band, fold band, indent guides, rulers stay `RowRect`s computed from `DisplayLayout` in that same decoration system — the only geometry left in behaviour, isolated in one module.
- **0.1.1 extras that change this plan:**
  - Default wrapping and `LineHeight` 1.2 now match Bevy's `Text` → handled in PR 0a; `Wrapping` settings deleted (§4.1).
  - `SelectableText` requires `TabIndex` and has an `AccessibilityNode` → our focus/a11y items shrink (PRs 13, 23; §6 Editor 5, bevsterm 7).
  - The IME stays on for a focused view next to Bevy's `TextInputPlugin` → D22's rename / go-to-line fields (Bevy `TextInput`) can live beside the editor without fighting over IME.
  - Views clip their own glyphs to the content box (render-level, like `EditableText`), not their children → popups as children of the editor still escape via `OverrideClip` as planned.
  - A run's squiggle replaces the view's `Underline` and spans the run; `font_style: None` keeps the view's `TextFont::style`, `Some(Normal)` is upright in an italic view → matches D21's diagnostic layer.
  - Headless screenshot support in upstream examples → PR 27.
  - Still open: the `link` field on `TextStyle` (`_core/src/view/glyph.rs:253`) has no `bevy_text` counterpart.
- **Scope rule (D24):** `bevy_instanced_text` is Bevy's text, instanced — it owns what `bevy_text` + `bevy_ui_render` + `bevy_ui_widgets::text_input` own (content, layout, span styling incl. Bevy's decoration components, caret/selection, the UI-node integration, input → `TextEdit`) and nothing an editor adds on top. Shipped in **0.1.1** (crates.io; PR PoHsuanLai/bevy_instanced_text#16 plus follow-ups):
  - **U6** `content_size` for `Scrollbar` (above) — Bevy's `Text` gets a correct scroll range by being measured; a virtualized view is the only one that knows its full height, so this is node integration, upstream's job.
  - **U3b** *(done in 0.1.1: `font_size_px`/`row_metrics` removed)* `row_metrics` computes the baseline with the fixed-viewport `font_size_px` and `RemSize::default()` (`_core/src/view/row_metrics.rs:75-80`), as does `From<FontSize> for FontSizePx` (`view/font.rs:238-241`) → route through `_with`. Bug.
  - **U11** *(done in 0.1.1, incl. drawing `SQUIGGLE`, which was never rendered)* per-run `underline_color`/`strikethrough_color: Option<Color>` on `TextStyle`, falling back to `fg`. A run is the analogue of Bevy's `TextSpan`, which carries its own `UnderlineColor`/`StrikethroughColor`; today a run's own decorations always use `fg` (`_render/src/batch.rs:1086-1108`), so a red squiggle under white text is impossible.
  - **U12** *(done in 0.1.1 as `font_style`)* `style: Option<FontStyle>` on `TextStyle` like `TextFont.style`; deprecate `italic` (`TextStyle` is `#[non_exhaustive]`, so adding the field is non-breaking; remove `italic` in a later 0.2).
  - **U14** *(done in 0.1.1: removed)* deprecate the fixed-viewport `font_size_px`.
- **Asks for 0.1.2 (additive, both needed by D23):**
  - **U15** public, layout-aware, per-selection motion: `apply_visual_motion` (`_core/src/visual_motion.rs:62`) is `pub(crate)` and the public `apply_text_edit` takes no layout, so a caller looping over selections gets buffer-line `Up`/`Down`/`LineStart`/`LineEnd` under soft wrap. Parley-shaped — `(selection, content, &DisplayLayout, extend) -> Selection` — with the preferred x kept per `Selection` like parley's `Cursor` (`parley-0.9.0/src/editing/selection.rs:242-396`), not in the one-per-view `PreferredCaretX` (deprecate it later). Bevy precedent: the layout owner (parley) exposes these publicly; `bevy_text` only wraps them.
  - **U16** opt out of blur-on-Escape: `on_focused_text_edit_keyboard` maps Escape to `CollapseSelection` and clears `InputFocus` (`_widgets/src/keyboard.rs:52`, `:110-112`), like Bevy's text input; an editor uses Escape to close popups and drop extra cursors. `TextEditable` is not `#[non_exhaustive]`, so a separate marker (e.g. `KeepFocusOnEscape`) keeps it additive.
- **Dropped from upstream — editor concerns, done in `bevy_code_editor`:**
  - ~~U10~~ style layers: Bevy text has no layering (each span is one entity with its own components). Merging syntax, semantic tokens, highlights, links and diagnostics into one `LineStyles` is the editor's decoration system.
  - ~~U13~~ row/column decorations by line/column: current-line band, fold band, indent guides, rulers are editor features with no `bevy_text` counterpart. The editor computes them from `DisplayLayout` and writes upstream's existing `RowRect` overlays (a drawing primitive, like the selection rects Bevy's renderer draws).
  - `RopeBuffer`, undo/redo, indent/outdent, edit ranges (`ByteEdit` journal), applying a command to every selection, `VisibleLines`, gutter, terminal grid — not Bevy's text input, stay here (D23). Bevy's `EditableText` has none of them (`bevy_text-0.20.1/src/editing.rs:46-62`).
- Borderline, keep upstream as-is: `TextDecoration::SQUIGGLE` (a decoration style — rendering) and `TextInteractionBindings` (input config of the text input). Open: the `link` field on `TextStyle` has no `bevy_text` counterpart (Bevy: a span + picking); keep only if upstream reduces it to a generic "run at point" hit-test, otherwise links live in `bevy_code_editor` as byte ranges + `UNDERLINE`.

## 7. Open questions

- ~~Confirm in PR 17 with a scene test that a custom `FromTemplate` relationship resolves `#editor` in `bsn!` exactly like `ChildOf` (D20).~~ Confirmed in 17c (`gutter::tests::a_scene_names_the_editor_a_part_shows`).
- Feathers 0.20 reworked its theme (semantic tokens: `ThemeProps::token_assignments`, `bevy_feathers-0.20.1/src/theme.rs:105-108`; `InheritableThemeTextColor`, `ThemeContext`); re-verify D4/D5 citations against 0.20 in PR 0a.

## 8. Stacked PR plan (bottom-up; each builds, tests and clippies alone)

Verification per PR: `cargo build --workspace --all-targets`, `cargo test --workspace`,
`cargo clippy --workspace --all-targets -- -D warnings`, same with `--all-features`,
plus wasm32 clippy for touched crates. CHANGELOG migration note for every behaviour change.

**Phase −1 — upstream: done.** `bevy_instanced_text` 0.1.1 is on crates.io with U6, U3b, U11, U12, U14, the removals, and more (§6 upstream, "0.1.1 extras"). **0.1.2** (U15, U16, additive) is out; PR 10 uses it.

0a. Bevy 0.20 upgrade for the whole workspace; git deps → `bevy_instanced_text = "0.1.1"` (drop `_interaction`; behaviour crates `default-features = false`); MSRV 1.97.1; `font_size_px`/`row_metrics` were removed upstream → `font_size_px_with` / `RowMetricsParam`; `TextStyle::italic` → `font_style`. Keep today's look explicitly: code editor and terminal views `#[require(TextLayout = TextLayout::no_wrap())]` (0.1.1 wraps to the node by default, like `Text`; the terminal wraps itself), and the editor maps its soft-wrap toggle onto `TextLayout`. The default `LineHeight` dropped from 1.5 to Bevy's 1.2: follow Bevy (no opinion in the widget, D3) and note it in the CHANGELOG; the app example sets its own. Otherwise no behaviour changes.

0b. Geometry from `DisplayLayout` (B19): `screen_to_char_pos` (`input/mouse.rs:158`) → upstream `local_pos_to_char_offset`; caret overlays (`plugin/cursor.rs:133`) → `caret_position` (also right under IME preedit); the other `FoldState` row conversions → `buffer_to_display` / `BufferAnchorParam`; `FoldState` keeps regions + the `HiddenLines` producer. Failing-first test: click and caret on a wrapped line. Tidy in the same PR: `CursorPlugin` registers ~50 unrelated types (`plugin/cursor.rs:47-100`) → each plugin registers its own; `input/picking_backend.rs` (rope search helpers) renamed; stale module docs (`TextViewDragState`, `view::layout_builder`).

**Phase 0 — host-embedding harness (headless crates)**
0. `tests/embedding.rs` for `bevy_tree_sitter`, `bevy_markdown`, `bevy_lsp`, `bevy_instanced_text_editor`: `MinimalPlugins` + prerequisites added *after* ours; two instances; light and dark `TextColor`. Editor and terminal harnesses arrive with PR 11 / PR 23, once their groups stop adding render plugins (and U5 makes the renderer optional). *Done (#42). The tree-sitter harness found that a source changing without anyone editing the cached tree re-parses against the stale tree and returns the old text; it is an ignored test there that item 1 turns on. The editor-core harness leaves out `InstancedTextWidgetsPlugin`, which the plugin still adds itself until item 10.*

**Phase 1 — bevy_tree_sitter**
1. B1 + B2, parse-failure log, `check_ready`; bevscode switches to `SyntaxTree::edit` **and fixes B3** (consumers observe `OnEdit` per entity), since PR 1 is the first to touch that path. *Done (#43). B3 was already fixed in item 10. `SyntaxTree::edit` records each edit and replays the ones that arrive mid-parse onto the result (B1). Each parse carries the rows of its own edits (B2). The cached tree is reused only when edits were reported, so a version bump with none gets a full parse; this fixes the stale-tree bug the item 0 harness found. The 64 KiB huge-edit rule moved into the crate and now forces a full parse instead of dropping the tree, so highlighting keeps the shifted tree until the new one lands. Parser-build and parse failures are logged once per version. `check_ready` replaces `futures-lite`, which is dropped.*
2. `SyntaxTreeUpdated`, private fields, `Parsing`, set rename, Reflect; migrate consumers. *Done (#44). `SyntaxTreeUpdated { entity, changed_rows: Option<Range<u32>> }` is triggered when a parse lands. It replaces the public `dirty_rows` field (now ranges, end exclusive; `None` means a full parse). `SyntaxTree`'s fields are private behind `tree()`, `content_version()` and `tree_version()`. `Parsing` is on an entity while its parse runs. `ParseSet` became `SyntaxParseSystems`. `Parsing` and the event are `Reflect` and registered; `SyntaxTree` stays un-reflected (FFI). bevscode's line styles observe the event instead of polling `Changed<SyntaxTree>`. The README is rewritten for the current API.*
3. Immutable `ParseInput` + `On<Insert>`; delete the shim. *Done (#45). `ParseInput(Rope)` is an immutable component that requires `SyntaxTree`. An `On<Insert<ParseInput>>` observer bumps `SyntaxTree::input_version()`, and a parse starts when the tree is behind. `content_version()` is `Option<u64>`, `None` before the first parse, so a fresh or replaced `SyntaxTree` parses without a new input. `ParseSource`, `ParseSourceComp` and its dead `apply_edit` are deleted (part of item 4). bevscode's `Arc<RwLock<EditorBufferSnapshot>>` shim is replaced by `sync_parse_input`, which inserts a `ParseInput` per buffer change. Folding detects stale text by `input_version()`.*
4. Hygiene. *Done (#46). The whole-`arborium` re-export is replaced by `bevy_tree_sitter::grammars`, which has one module per enabled `lang-*` feature (`grammars::rust`, ...). `ts` stays. The dead `ParseSource::apply_edit` went with `ParseSource` in #45, and parser-build failures have been logged since #43.*

**Phase 2 — bevy_markdown**
5. Features. *(Done (#47). Optional `tree-sitter` feature with one `lang-*` feature per grammar, all on by default. Bevy features narrowed to `bevy_ui`/`bevy_text`/`bevy_color`/`bevy_asset`; `default_font` moved to dev-dependencies. The example requires `tree-sitter`.)* 6. `MarkdownDocument` model + `MarkdownSource` + view rebuilt by observer; Reflect (D17). *(Done (#48). `MarkdownDocument(Vec<Block>)` and `MarkdownSource(String)` are immutable. Inserting a source parses it into the document. Inserting the view or a document marks it `MarkdownStale` through observers, and one system in the public `MarkdownSystems::Rebuild` set (`PostUpdate`, before UI layout) rebuilds each stale or re-themed view once per frame. The design said to rebuild inside the observer; review showed that drops a theme change made in the same frame and misses a view added after its document, so observers mark and the system builds. `Markdown` is now a unit marker that requires the document and the theme. The rebuild is a per-entity queued command that reads the current state, so a despawned view spawns nothing. The document, source, view and `Block`/`Inline`/`InlineStyle` are `Reflect` and registered. `spawn_markdown` takes `&[Block]`.)* 7. Block marker components; sizes from `TextFont`/`Rem`; per-entity highlighter on `HighlightSpans` + shared capture map; B15; `Table`/`Image`/task-list blocks. *(Split in two. 7a done (#49): the owner chose to drop tree-sitter from `bevy_markdown` entirely: read-only code blocks need no incremental parser, and the grammars were most of the crate's build. Highlighting is provider-agnostic instead of on `HighlightSpans` (which lives in `bevy_tree_sitter`): a `CodeHighlighter` names tokens (`CodeSpan { range, token }`, capture-style names), the view's `CodeColors` maps names to colours, and the per-view `MarkdownHighlighter` component wraps a highlighter with a result cache. The default is `syntect` (pure Rust, default-on feature, TextMate scopes mapped to capture names). Blocks are highlighted on the `AsyncComputeTaskPool`: drawn plain, recoloured when the task finishes, and coloured at once on a rebuild from the cache. bevscode's hover and doc views get a tree-sitter `CodeHighlighter` built from the editor's grammars in item 21. B15 is fixed by 7a. 7b done (#50): block markers in `bevy_markdown::blocks` (`Heading`, `Paragraph`, `CodeBlock`, `Quote`, `List`/`ListItem`, `Rule`, `Table`/`TableCell`, plus `TaskCheckbox`). The image marker is `ImageBlock`, since `Image` would shadow Bevy's asset type; it is a `Text` node showing the alt text, and the host swaps in an `ImageNode` from an `On<Add<ImageBlock>>` observer (the crate does no I/O). Tables are a CSS grid of cells with no row nodes, so the row is a field on `TableCell`. Ordered lists keep their start number. 7c done (#51): the view's own `TextFont` is the body font and size and its `LineHeight` the line height; headings are `HEADING_SCALES` multiples in the same unit (so `Rem` follows `RemSize`), and gaps are `Val::Em` on nodes that each carry their scale's `TextFont` (Bevy 0.20 resolves `Em` from a node's own `TextFont`). `MarkdownSpacing` and `MarkdownScales` are deleted (restyle through markers), and `MarkdownFonts` keeps `mono` plus bold/italic faces until item 9 moves those to `TextFont.weight`/`.style`.)* 8. Delete palette; derived colours. *(Done (#52). The view requires `TextColor`; `MarkdownColors` became `Option<Color>` overrides resolved against it into a `MarkdownPalette`, as the editor's `EditorDecorationColors` are (tints of the text, a link blue by lightness). `CodeColors` is optional, with `dark()`/`light()` presets picked by the text's Oklab lightness, light text above 0.6 (D4/D10), and an `On<Remove<CodeColors>>` observer rebuilds the view. Inline code's `TextBackgroundColor` moved here from item 9: derived colours made the old background-coloured text unreadable.)* 9. `LinkTarget` + `LinkClicked` (new feature); span components per D22 (`Underline` on links, `TextBackgroundColor` for inline code, `Strikethrough`, `TextFont.weight`/`.style`). *(Done (#53). `LinkTarget` (was `MarkdownLink`) on link spans; `LinkClicked` is an auto-propagating `EntityEvent` from span to view. Bevy 0.20's UI picking already targets the `TextSpan` under the pointer (`pick_ui_text_section`), so a `PointerClick` observer (feature `picking`, default on) reads `LinkTarget` off the clicked entity; `LinkClicked::span` keeps the span as the event bubbles. `Underline` on links, `Strikethrough` with `ENABLE_STRIKETHROUGH`, bold/italic as `TextFont` weight/style with `MarkdownFonts` handles as overrides. `TextBackgroundColor` landed in item 8. Items 0–9 are done; next is item 20.)*

**Phase 3 — bevy_instanced_text_editor**
10. `bevy_instanced_text_editor` onto upstream's input (D23), after upstream 0.1.2 (U15, U16). Failing-first tests for B16, B17, B18. (a) `RopeBuffer` journal + `ByteEdit`; `OnEdit { edits }` `EntityEvent` from one emit system; history from the journal; bevscode consumers (tree-sitter, folds, LSP) replay `edits` per entity (B3 if PR 1 hasn't). (b) `TextEditor` requires `TextEditable` + `TextEditQueue`; one apply system (rewrite → every selection via `apply_text_edit` + U15, `SelectionCollection::adjust`); `CodeEditQueue` (`Undo`/`Redo`/`Indent`/`Outdent`). (c) Delete `widget/*`, the `*Requested` messages, `typing.rs`, display-row motions, `EditApplySet`/`EditEmitSet`, `pending_byte_edit`, `Local` caches; one word-boundary module. bevscode's auto-indent/auto-pair/surround move into the rewrite function in the same PR (D23 rule: lower PRs migrate their callers). *(done: B3, B16, B17, B18 fixed with regression tests in `bevy_code_editor/src/input/edit_core_tests.rs` and `bevy_instanced_text_editor/tests/apply.rs`; edits now apply in `PostUpdate`.)*

**Phase 4 — editor behaviour (still one crate, tempera still present)**
11. Plugin hygiene (D2), `finish()` asserts; editor embedding harness. *(done: `crates/bevy_code_editor/tests/embedding.rs`; tempera and `bevy_resvg` are re-exported from `bevscode::deps` until PR 16 removes them.)*
12. Window decoupling: `AutoResizeViewport`, `EntityCursor` (B9), separator node (B10), scroll override, docs. *(done. The editor keeps its own `EntityCursor` in step with gutter and link hover and with `Misc::mouse_style` (`sync_entity_cursor`), and writes no window. Deleting `mouse_style` waits for the §4.1 settings cut.)*
13. Input (D9, D22): `CodeEdit` queue, delete `EditorAction`/leafwing; B11, B12; drop our `TabIndex` require (upstream has it, with a11y). *(done. Intrinsic keys (undo/redo, Tab/Shift+Tab, paging, Escape) are `bevy_instanced_text_editor`'s `on_editor_keyboard`. The other commands are `EntityEvent`s on the editor (`bevy_code_editor::input::commands`) rather than more `CodeEdit` variants, because `CodeEdit` lives in the lower crate, which knows nothing of folds, go-to-line or LSP. The examples' keymap is `examples/common/src/keymap.rs` (was `examples/support/editor_keymap.rs`). `SaveRequested` and `OpenRequested` are deleted (save and open are the app's), which settles their PR 14 entry.)*
14. Entity-targeted messages → `EntityEvent`s; policy out (B13, B14, completion providers, rename apply, `spawn_language_service`). *(14a done: every bevscode message that names or acts on one editor is an `EntityEvent` (`FoldStateChanged`, `GlyphMarginClicked`, `NavigateToFile`, `MultipleLocations`, `WorkspaceEditRequested`, `RequestHover`, `RequestSignatureHelp`, `ApplyCompletion`, `DismissCompletion`). `CompletionRequested`, `RenameRequested` and `SetLanguageRequested` are deleted in favour of the PR 13 commands and the `TreeSitterGrammar` component. `CopyRequested` stays an internal message that names its editor, because its reader must run after the editor applies its queue. The completion debounce (`LspDebounceTimers::completion`, `CompletionConfig::delay_ms`) lost its only trigger and is deleted. Signature help had no trigger at all; typing a server trigger character now sends `RequestSignatureHelp`. The rest of 14 became 14b–14e below.)*

*14b–14e, a coherent LSP layer (the policy-out half of 14, grown).* An audit after 14a found the LSP layer wired in pieces: of about twelve features only diagnostics, inlay hints, document highlights and hover ran end to end. Keyboard-accepted completion inserted snippet syntax literally and dropped `textEdit` / `additionalTextEdits`; clicking a completion did nothing; code actions were neither requested nor accepted; formatting and references had response handlers but no request; server edits reached the buffer three different ways; no server→client request was answered (each timed out); documents were opened but never closed or saved; popups, inlay hints and highlights followed focus. Fixing that inside today's state → `*PopupData` → renderer triple would be redone by PRs 18–21, so these PRs build the target shape (D13–D15, D21) for LSP now:
- *Editor* (no LSP knowledge): provider-agnostic models (`CompletionMenu`, `HoverInfo`, `SignatureInfo`, `ActionMenu`, `RenameField`, `Diagnostics`), commands as `EntityEvent`s, and it owns accept, dismiss and filtering. All text from any provider goes through one edit path (`CodeEdit::ReplaceMany`, one undo step).
- *LSP adapter* (`bevscode::lsp_ui` now, `bevy_code_editor_lsp` in PR 21): editor requests → `LspOutbound`, responses → models. One workspace-edit path: every open editor holding an edited file applies its part; only the rest (closed files, file operations) goes to the app as `WorkspaceEditRequested`. It owns the document lifecycle and answers the server requests a widget can; the UI ones (`showMessageRequest`, `showDocument`) are the app's. No focus routing.
- *Appearance* (`bevscode` styled): draws the models, owns kind glyphs.
- *App* (examples' support code, `apps/` in PR 26): starting the language server, opening URLs, the keymap, opening files for `NavigateToFile`, writing files for `WorkspaceEditRequested`.

14b. One edit path and one workspace-edit path (rename, formatting, code actions, `workspace/applyEdit` with its reply, version checks, nothing applied when any part fails); `didClose` on detach or despawn, `didSave` from an app `DocumentSaved`; answers to `configuration` (from `LspWorkspaceSettings`), `registerCapability`, `unregisterCapability`, `workDoneProgress/create`, `workspaceFolders`; inlay-hint refresh. *(done.)*
14c. Completion end to end: `CompletionMenu` model; one accept path for keys and click applying `textEdit`, snippets (tabstops), `additionalTextEdits` and commit characters; cached filtering, by default the typed chars in order in `filterText` (a server's `hm` → `HashMap` stays matched, which a plain prefix would drop) in `sortText` order, fuzzy ranking opt-in (`fuzzy` feature); the server's `preselect`; buffer words an opt-in provider; recently-used re-ranking deleted; resolve per editor and per item, not per label; nothing keyed on focus. *(done.)*
14d. The rest wired: `RequestCodeActions` (with the diagnostics at the caret), accept by keys or click, `codeAction/resolve`; `FormatDocument`, `GotoDefinition`, `FindReferences` commands; one hover path (`RequestHover`, which the pointer triggers); signature help dismissal and retrigger; popups, hints and highlights per editor. *(done. Requests about the text (signature help, hover, definition, references, formatting, code actions) flush the `didChange` debounce first, as completion does. Hover, signature help and code-action state still hold LSP types; their provider-agnostic models come with PRs 18–19, where the popups become models + behaviours.)*
14e. Policy out: `OpenLinkRequested` (B13; opening the link, OS handler included, is the app's: `examples/common/src/open_link.rs`); `spawn_language_service` to the examples' support code; the examples' keymap binds the new commands. *(done. Also, at the owner's request, the LSP layer registers itself: `EditorLspPlugin` owns every LSP system and observer, the popups take their keys in their own queue-filter system, and a rename field marks its editor `ModalOpen`, so outside `lsp_ui` the `lsp` feature gates only `mod` and `pub use` lines. That makes PR 21's crate move mostly a file move.)*

After 14e, PR 18 replaces only the visuals (Bevy widget compositions over models that exist), and PR 21 is a crate move.
15. ECS idioms (§6 Editor 10). *(done. Not here: the gutter's `editor: Entity` fields and its `Without<GutterTextView>` setup polling go with PR 17's composable gutter; the `*Rects` components with PR 16; `Reflect` on `lsp_ui` state, which holds LSP types, with PRs 18–19's models. The global pointer observers that check their target are how `bevy_ui_widgets` writes its own (`button.rs`), so they stay. `DetectIndentationDone` stays a polled marker: detection needs the loaded text, not just the editor.)*
16. Settings prune + appearance components with derived defaults; delete `EditorTheme`; decorations as opt-in components producing span-attribute layers / row / column models; diagnostics as wavy-underline layer, links as underline layer; delete the dozen `*Rects` components; spans via 0.1.0's `TextDecoration`/`link`/`bg`, merged into one `LineStyles` by the editor (D24); row/column bands as `RowRect`s in one module (D21, §6 upstream). *(16a done: the settings prune — every unread field and the unimplemented `Minimap`, `StickyScroll`, `Find`, `Performance` deleted, `Wrapping` replaced by `TextLayout` + `TextWrap`. `Padding` → `Node::padding` moves with PR 17's gutter, which is what reads it. 16b done: `EditorTheme` deleted for Bevy's `BackgroundColor`/`TextColor`, upstream's caret and selection colours, `EditorDecorationColors` (derived from text and background when unset) and a capture-keyed `SyntaxColors` with dark/light presets by luminance (D10); bracket-pair colours were never drawn and are gone rather than becoming `BracketPairColors`. 16c done: diagnostics, links, the bracket underline and inlay hints are span layers (`LineDecorations`, D24) composed with tree-sitter's runs into one `LineStyles`; `DiagnosticUnderlineRects` and `LinkRects` deleted. Background spans stay unused: `bevy_instanced_text` paints a line's background from its first run's `bg`, so a mid-line `bg` span fills the whole line — an upstream ask (§6); document highlights and the bracket box remain `RowRect`s for 16d. 16d done: every remaining `*Rects` component is deleted for one `RowDecorations` (layers of `RowRect`s under or over the text, `display_map::rows`) composed into `TextUnderlays`/`TextOverlays`; the two gutter stubs had no rects and are gone. The current-line band is drawn at last, in `EditorDecorationColors::line_highlight`. Producers stay beside their features and write their layer.)*
17. `VisibleLines` model; composable gutter (D11) as views/behaviours over it (fold toggles with `Checkbox` semantics, D22), linked by `EditorPartOf` (D20); delete `GutterContainer`/`GutterConfig`/band layout; scene test that names the target with `#editor`. *(17a done: `VisibleLines` published after each layout; line numbers (one text row per visible row, so wrap-aware), chevrons, icons and bars placed from it. 17b done: the parts as host-placed entities linked by `EditorPartOf`, `GutterContainer`/`GutterConfig` and the band layout deleted, `Padding` → `Node::padding`. 17c done: fold toggles are `Checkbox`es (`Checked` = expanded, `ValueChange<bool>` applied by the editor); `EditorPartOf` derives `FromTemplate` and a `bsn!` test resolves `EditorPartOf(#editor)` like `ChildOf`.)*

**Phase 5 — drop tempera, popups to models + behaviours, split**
18. Delete `ui_kit/`, `lsp_ui_tempera/`, `tempera`, `bevy_resvg`, and the state → `*PopupData` → renderer triple; popups close via `RequestClose` (D22) and become provider-agnostic models + behaviours (`TextAnchor`, `HoverIntent`, `ListController`, `Dismiss`) with no visuals (D13, D21). Behaviour-without-render CI test for the editor. *(18a done: `tempera`, `bevy_resvg`, `ui_kit/`, `lsp_ui_tempera/` and the `*PopupData` sync layer deleted; the popup state on the editor is the model; gutter icons are pre-baked PNGs. 18b done: `bevscode::popup` with `TextAnchor` (child of its editor rather than naming a `target`: `ChildOf` is the relationship), `HoverIntent`, `ListController` (+ `ListMove`/`ListAccept` → `Activate`; confirms `ListBox` only navigates while focused, so the owner drives `ActiveDescendant`) and `Dismiss` → Bevy `RequestClose`; the D21 test in `tests/embedding.rs`. The LSP popups move onto them with their views in PR 20.)*
19. Provider-agnostic models (D15): `Diagnostics`, `HighlightSpans` (shared with markdown), `FoldRanges`, `InlineAnnotations`, `RangeHighlights`, `LinkRanges` inputs; tree-sitter and indentation as default providers. *(19a done: `Diagnostics` on the editor (char ranges, own `Severity`, source, code) drawn by the squiggle layer and the gutter, with no `lsp` feature; the LSP adapter fills it and keeps the server's originals in `LspDiagnostics` for code actions; `DiagnosticMarker` entities deleted. 19b done: `FoldRanges` (provider output) merged into `FoldState` (folded flags); tree-sitter and indentation providers chosen by `Folding::strategy` (`Auto`/`Indentation`/`Provided`); an LSP `foldingRange` provider goes in the adapter crate, PR 21. 19c done: `InlineAnnotations` (offset, label, kind) drawn as virtual text and `RangeHighlights` (range, `Text`/`Read`/`Write`) drawn as under-bands, each with its style component; the LSP adapter fills them from inlay hints and document highlights; `InlayHintData`/`DocumentHighlightData` entities and `InlineDecorationsTheme` deleted; edits move every model's offsets (`char_offsets`). 19d done: `HighlightSpans` in `bevy_tree_sitter` (overlay on tree-sitter's highlights, or the only source without a grammar; copy-as-HTML reads them), and `LinkRanges` as an input (the URL scanner is its built-in provider, behind `Misc::links`). Markdown code blocks move onto `HighlightSpans` with item 7. Order from here: items 0–9 (harness, `bevy_tree_sitter`, `bevy_markdown`), skipped earlier, go before 20, whose `markdown` scene function needs item 6's model.)*
20. Crate split: `bevy_code_editor` (unstyled) + `bevscode` (Feathers: scene functions `code_editor`/`terminal`/`markdown` assembling the parts (D12); popup views spawning frames and rows from the models; gutter chevron/icon/bar nodes; decoration style components; tokens, dark-theme extension helper, `UiTheme` → component sync with fallback, `ThemedText`); layering test. *(20a done (#54): the crate is renamed `bevy_code_editor`; code unchanged. 20b done: the styled `bevscode` crate. It has tokens in Feathers' namespace, `extend_dark_theme`/`dark_theme`, and `ThemedEditor`/`ThemedMarkdown` markers synced from `UiTheme`. The sync runs on a theme change, on marking, and when its `ThemeContext` changes or goes. A missing token falls back to the widget's derived colour or default, so the result depends on the theme alone. The crate also has the `code_editor()`/`markdown(source)` scenes (the editor row's background through `ThemedBackground`, a token with a fallback), and the layering test (manifests and `Cargo.lock`). Decision: no `ThemedText` on widget roots (D4; 20d adds one for bevscode's own nodes). The sync writes `TextColor` on the widget root, and both widgets colour their own descendants, so inheriting a Feathers ancestor's propagated colour would only fight the sync. Deferred: the `terminal` scene goes to item 25, because `bevsterm` can't be published (wezterm git deps) and a published `bevscode` can't depend on it. Feathers fonts on the markdown scene wait until `MarkdownFonts` derives `FromTemplate`. 20c done: gutter visuals. `GutterFoldChevron { line, color }` and `GutterIcon { line, kind, color }` are placed nodes with no images in `bevy_code_editor`. `bevscode` draws them: the Iconoir PNGs and `IconAtlas` moved there, and the chevron turns with `Checked`. Decision: change bars stay unstyled, because they are rectangles in a host-supplied colour like the squiggles. Decision: Feathers' `FeathersDisclosureToggle` isn't used, because it is a scene component (focusable, Feathers-sized, `embedded://` icons) while the gutter's toggles are pooled per row by a system. `bevscode` draws the same chevron on them instead. Feathers enables `bevy_window/custom_cursor`, so with `bevy_winit` the host needs Bevy's `custom_cursor` feature (examples set it). Order change: item 21 goes next, and the popup views follow as 20d. The popup models sit behind the `lsp` feature until 21 un-gates them, and the views should take the provider-agnostic models.)*
21. `bevy_code_editor_lsp` adapter crate; remove the `lsp` feature (D14). *(21 done: everything behind `lsp` moved to `bevy_code_editor_lsp`, with paths mirrored (`lsp_ui`, `completion`, `commands`, `settings::{LspConfig, Suggest}`, `EditorLspPlugin`); the editor exposes `FocusedQueueFilter`, `hit_to_local_px` and `require_plugin` for it. Decision: the completion model moved with the adapter for now, because it is tied to the LSP snippet/tabstop session and to `LspConfig`. Splitting the provider-agnostic menu (and `WordCompletion`) back into the editor is a follow-up, 21b. 20d done: popup views in `bevscode` behind its `lsp` feature: completion, hover, signature help, code actions and rename, each a card under a `TextAnchor` placed by Bevy's `Popover`, drawn from the adapter's state and rebuilt only when what it shows changes. One generic view (`PopupView`, crate-private) per model, and one generic sync for `ThemedBackground`/`ThemedText`/`ThemedBorder`, not macros. Decision: the views leave dismissal to the adapter, which already closes its popups on Escape, blur, caret moves and presses; the editor's `Dismiss`/`HoverIntent`/`ListController` behaviours wait for 21b, when the completion menu becomes provider-agnostic. Decision: rows aren't Bevy `ListBox` items yet, for the same reason (the adapter owns the selection and the keys). Decision: D4's "no `ThemedText`" holds for widget roots, which `ThemedEditor`/`ThemedMarkdown` sync whole; `ThemedText` (and `ThemedBorder`) are for nodes bevscode spawns itself, such as popup labels, which no widget sync covers. Decision: a list's selection moves in place, without rebuilding its rows. Decision: `BevscodePlugin` asserts `PopoverPlugin` in `finish()` rather than adding it, since `DefaultPlugins` already includes it with `bevy_ui_widgets`. Bold for the active parameter waits for a bold font in the theme; it uses `TEXT_MAIN` against `TEXT_DIM`. Visual check deferred to item 27. 21b done: the provider-agnostic menu (`CompletionMenu`, entries, `CompletionFilter`, `WordCompletion`, `CompletionAccepted`) and its commands moved into `bevy_code_editor::completion`, run by `CompletionPlugin` in `CodeEditorPlugins`. Word completion works with no server. Decision: snippets cross the boundary as a public `PendingSnippet` component, inserted on accept and consumed by the adapter's tabstop session, so the editor has no tabstop code. Decision: the editor's `CompletionMenu` doesn't require `LspConfig`; the adapter registers that requirement, so its keys still find the row count. Not moved, and left as a follow-up: opening after typing (it reads the adapter's `Suggest`), the menu's keys (with `LspPopupsPresented` and `AcceptSuggestionOnEnter`), and bevscode's completion view, which stays behind its `lsp` feature until the keys move. Next: 22.)*

**Phase 6 — bevsterm**
22. Rename `bevsterm` → `bevy_terminal_emulator` (D8) and split into `TerminalScreen` / `TerminalSession` / `TerminalView` types, moving code without behaviour change (D18); B4, B5, B6, plugin adds (incl. render group), leafwing dep, upstream `register_type`. *(22a done: the rename, B5 (`TerminalExited` written once from a thread waiting on the child, with its exit code, so a background job holding the PTY open doesn't delay it; the reader is no longer joined on despawn), B6 (a failed spawn leaves `TerminalSessionFailed` on the host's entity instead of despawning it, and isn't retried every frame), no plugin adds (`TerminalPlugin` asserts the focus, text and `InstancedTextWidgetsPlugin::<String>` prerequisites in `finish`; `TerminalPlugins` is just the terminal and its PTY backend), the leafwing dep, and no upstream `register_type`. B4 was already gone: the widgets-plugin add had become guarded. Decision: `TerminalExited` carries a plain `exit_code: Option<u32>` rather than a platform `ExitStatus`. 22b done: `TerminalScreen { vt, size, alerts }` (model), `TerminalSession { input, output }` (transport; `TerminalEventChannel` merged in) and `TerminalView` (was `BevyTerminal`, same `#[require]` list, so still one spawn); `TerminalScreen::new` makes a screen for any transport; the PTY backend skips a view that already has a screen or session. Decisions: the VT writes its replies straight to the writer it was made with, so the screen holds that writer's other end and the session shares it; the mirrored screen state (`TerminalShellInfo`, `TerminalInputMode`, `TerminalGridSnapshot`, `TerminalBlockState`) stays on the view entity for now, and `TerminalView { target }` is left out until a second view of one screen is wanted, per D18's own note.)*
23. `PrimaryWindow` removal + B8; terminal embedding harness + headless `TerminalScreen` test; `EntityCursor` (focus and a11y from upstream). *(done: the grid is sized from the node's `ComputedNode::inverse_scale_factor` through one `terminal_size` helper; B8 fixed (pixel sizes physical, `dpi` = 72 × scale, the basis wezterm's iTerm2 cell-size report divides by); `TerminalView` requires `EntityCursor::System(Text)`; `TabIndex` and `AccessibilityNode` already came from `SelectableText`; `tests/embedding.rs` builds `TerminalPlugins` then its prerequisites with no window. Decision: the `bevy_window` feature stays, since `SystemCursorIcon` lives there and `bevy_picking` depends on `bevy_window` anyway.)*
24. `PtyHandle` component (B7), `Local` caches; no default shell (D9). *(done: `PtyHandle` is a private component whose `Drop` sends the hang-up and joins nothing, replacing `TerminalEventLoopRegistry`; removing `TerminalView` removes it. B7 was worse than "doesn't exit promptly": portable-pty's `kill` is only `SIGHUP`, so a shell ignoring it blocked the frame until it exited. The rebuild cache and the scroll-follow report state are components; the old follow `Local` was pruned against a `Changed` query and re-reported unchanged values. No default shell: `TerminalConfig::shell: None` fails with `TerminalSessionFailed`. Decision: an unset `cwd` is the app's working directory, as with `std::process::Command`, rather than portable-pty's `$HOME`; the examples pick `$SHELL` themselves.)*
25. Messages → `EntityEvent`s; `TerminalInput` opt-in with pure `encode_key`; `CommandBlocks` data on the screen; ANSI palette component; `bevscode.terminal.*` tokens in `bevscode`. *(25a done: all 21 terminal messages are `EntityEvent`s with their existing `entity` field; inbound ones are `on_*` observers, outbound ones `commands.trigger`ed; examples observe them. Decision: the module keeps its name `messages` (renaming it would be churn for no behaviour). 25b done: `TerminalInput` gates keyboard input on the view, `encode_key` is the pure Bevy-key-to-VT-key mapping, `CommandBlocks` (was `TerminalBlockState`) is opt-in data on the screen entity, `TerminalPalette` (was `TerminalColorPalette`). Decisions: `TerminalInput` is required by `TerminalView` (remove it for a read-only view) rather than opt-in, since a terminal that ignores typing is the exception; `encode_key` stops at the VT key, not bytes, because wezterm keeps the modes the bytes depend on private (`application_cursor_keys`, `newline_mode`, `modify_other_keys` in `terminalstate/mod.rs`), so bytes from outside the VT would be wrong in vim or less. Mouse reporting is still not implemented. 25c done: `bevscode.terminal.{bg,text,caret,selection,ansi.*}` tokens, dark-theme defaults (pane surface/text, accent selection, xterm ANSI) and `terminal_colors()`. Decision: bevscode reads the tokens but doesn't write the terminal's components, because `bevy_terminal_emulator` is `publish = false` (wezterm's crates aren't on crates.io) and cargo won't publish a crate with a path-only dependency, optional or not; the app copies `TerminalColors` in (`examples/common/src/terminal.rs`, and `apps/bevscode` in item 26). A test in `examples_common` keeps bevscode's xterm defaults equal to `TerminalPalette::default()`.)*

**Phase 7 — apps and examples**
26. `apps/bevscode` bin (all policy: keymap via leafwing, shell, file I/O, LSP server spawn, window, theme); `examples/common`; scenario examples: `editor_min`, `terminal_min`, `panel` (flex sub-panel, tab focus between editor and terminal), `two_windows`, `render_to_texture`, `host_input`, `feathers_host`, `light_host`; merge perf examples; `wasm_lsp` uses `common`. *(26a done: `apps/bevscode`, package `bevscode_app` (the library already has the name `bevscode`), binary `bevscode`. `WidgetPlugins`, `PolicyPlugin` (no layout or window, so it is tested headless) and `IdePlugin`. Decisions: the leafwing keymap lives on one entity, because leafwing 0.22 reads `ActionState` only from entities with an `InputMap`, and one system sends each action to the focused editor, so the editor's keys do nothing while the terminal has focus; leafwing's `keyboard` feature only (its defaults pull gilrs); `PrioritizeLongest` keeps Ctrl+Space from firing with Ctrl+Shift+Space. One editor, no tabs: go-to-definition into another file opens it in the same editor, refused while the text differs from the file on disk. A workspace edit's leftover parts are applied on disk in order; a failure stops there, keeps the parts before it, and answers `applied: false` with the reason. Language servers come from a table by extension, one per language, started on the first open; a missing one is logged from `LspServerCrashed`. The app carries its own copy of the examples' terminal-theme system (bevscode can't depend on the terminal crate). The layout is one camera and a flex column, not `terminal_editor`'s camera per pane. Known gap: Ctrl+` also reaches the terminal, which sends the shell a NUL; fixing it needs the terminal to let an app reserve keys (follow-up). A startup test runs the whole app with `DefaultPlugins` minus winit and no wgpu backend. Visual check in item 27. 26b done: `examples/common` is a crate (`examples_common`) rather than `#[path]` includes, so `wasm_lsp` shares it with its `lsp` feature and without the terminal. `ExamplePlugins` holds the editor's prerequisite list that every example repeated; `editor_min` (26c) spells it out instead. The perf overlay, the shell and the font are shared; `editor_perf_screenshot` is `editor_perf --screenshot`. Decision: the app keeps its own terminal-theme copy instead of depending on `examples_common`, because examples are teaching code an app copies, and an app depending on them would be backwards. 26c done: the eight scenario examples. Decisions: `panel` moves focus with F6 / Shift+F6 (VS Code's "focus next part") through Bevy's `TabNavigation::navigate`, because Tab is the editor's indent and the shell's completion and both widgets consume it. `render_to_texture` shows keyboard input only; pointer input into the image needs the host to map the sprite's hit point, which is the host's code. `feathers_host` lists the prerequisites without `CursorIconPlugin`, which Feathers adds unguarded. `light_host` uses a theme without bevscode's tokens, to show the derived fallback (§9's light/dark risk). Starting and looking right are checked in item 27, since nothing here has a display.)*
27. Visual pass on every example (`ui-test` skill). Screenshots render headlessly the way upstream's `examples/support/headless.rs` does (render to an image, read back through `gpu_readback`; `Screenshot::image` returned black), so the pass runs without a display. *(27 done: `BEVSCODE_SCREENSHOT` in `examples_common::default_plugins` disables winit, renders the primary window's cameras into an image and takes Bevy's `Screenshot::image` of it. The black result earlier was not `Screenshot`: Bevy UI's `DefaultUiCamera` falls back only to cameras targeting a window, so the harness marks the retargeted camera `IsDefaultUiCamera`. Every example was screenshotted except `editor_lsp` (needs rust-analyzer) and the app (it doesn't use `examples_common`; its pieces are `panel`'s). Found and fixed: `spawn_code_editor` lost the editor's background to `Node`'s required transparent one (library bug, regression test); gutter parts now take the editor's background; `editor_multi` and `terminal_editor` stacked every pane on one camera, now one camera and a flex row; `light_host` stayed dark (decision: keep the widget fallback for themes without bevscode's tokens, and have the example assign the two background/text tokens, the least a light theme needs); `text_input` laid out empty; `host_input`'s label sat under the editor. The `ui-test` interaction pass needs a display and is left for a session with one.)*
28. Embeddable web editor (owner request, 2026-12-07): a wasm32 build that a web page embeds as a code editor, the way CodeMirror or Monaco are used. First a feasibility check (canvas, keyboard and IME, clipboard, fonts, bundle size, start-up time, resizing with its container), then a small JS-facing API: mount on an element, get and set the text, change events, language and theme. `examples/wasm_lsp` is the starting point. *(28 done: `apps/bevscode_web`, with `EmbedPlugin` (plain Bevy, tested natively) and a `wasm-bindgen` API, `BevscodeEditor`: mount, `text`, `onChange`, `setLanguage`, `focus`, `destroy`. Decision: it lives in `apps/`, not `crates/`: like the desktop app it picks the theme and makes windows, and only `bevscode` among the crates may depend on Feathers. Decisions: one Bevy app per page (one winit loop), each editor a `Window` on its own canvas with a camera and `UiTargetCamera`; the first editor's canvas is the primary window, made with the app, because Bevy's web renderer is built from it, and later mounts adopt it. Commands queue on a shared bridge applied in `First`; text is copied back in `Last`, and `onChange` fires for the user's edits only. The WebGL2 build (default) draws one editor per page at a time and reuses the canvas on remount: WebGL2 ties wgpu to its first canvas, a known Bevy limit ([bevy#20453](https://github.com/bevyengine/bevy/issues/20453), open). The `webgpu` build draws several editors, but keyboard and pointer presses don't reach the app yet (follow-up 28b). Theme and font options, IME and mobile keyboards, accessibility and clipboard reads are follow-ups; the documented route to the input ones is a canvas plugin that forwards DOM events in place of winit. Size: 35 MB of wasm, 7.2 MB gzipped. Found and fixed on the way: a press on the gutter cleared the editor's focus.)*
28b. WebGPU input in `apps/bevscode_web`: the `webgpu` build renders several editors, but keyboard and pointer presses don't reach the app (follow-up from 28). *(28b done. Two causes, neither WebGPU's. The test browser: headless Chrome with ANGLE's SwiftShader destroys every WebGPU device after its first frame (a plain-JS page shows it too), and Bevy quits its loop; Bevy logs that with `console.log`, so the smoke test passed it as no errors. It now renders on SwiftShader's Vulkan and counts Bevy's `ERROR` lines. Then a real bug, in both builds: the test's click landed on the pixel column where two gutter parts meet, which neither part's hit test takes, so the press went to the row and bubbled to the window, clearing focus; `focus_editor_from_row` focuses the editor from its row. Both builds pass the smoke test, the `webgpu` one with typing into a second editor.)*
29. Style pass (owner request, 2026-12-07): compare the editor, gutter, terminal and popups with modern editors (Monaco/VS Code, Zed, CodeMirror 6): spacing, line height, fonts, colours, current-line and selection treatment, gutter, scrollbars, popup cards. Change what looks dated, keeping the styling in `bevscode`'s tokens and scenes, not in the unstyled crates. *(29 done: the biggest gap was colour, not layout. Bevy blends in linear light, so every translucent tint was several times stronger than in a CSS editor (the caret line's band was `#404040` on `#09090b`); `settings::tint` solves for the perceptual look, with an alpha floor because `bevy_instanced_text` discards quads under 1%. An unset gutter separator is the background (no line, no hole); the dark theme corrects the selection the same way; the styled editor's rows are 1.4× the font (19.6 px at 14 px, near VS Code's 19 px; Bevy's 1.2× stays the unstyled default); popup cards get Feathers' menu shadow and roomier rows; `terminal_editor`'s panes match. Not changed: scrollbars (Bevy's `Scrollbar`, which the host adds and styles) and the gutter's widths.)*
30. Composition in `bsn!` (owner request, 2026-12-07: "are all the components behaving as proper Bevy widgets, composable with BSN?"). An audit plus `bsn!` probes found the editor, gutter and markdown compose, and four gaps: `TerminalView` and `TextEditor` weren't `Clone`; an editor's text (`InstancedText<RopeBuffer>` isn't `Clone`) and grammar (`ts::Language` has no `Default`) couldn't be scene entries; `spawn_code_editor` and `bevscode::code_editor()` repeated the assembly. Done before 29, so the style pass lands in the scenes. *(30 done: the derives; `TextSource` and `GrammarName` with `grammars::by_name`/`NAMES`; `bevy_code_editor::gutter::code_editor(editor)` as the one scene, which `bevscode::code_editor(editor)` themes; the app's layout is one scene with the terminal; `apps/bevscode/tests/scenes.rs`. Decisions: `TextSource` is applied by a system, not an insert observer, so it works whichever of it and the editor a scene inserts first. `spawn_code_editor` stays, for code that needs the entities (a scene's entities exist only once it applies); a test keeps it and the scene alike. No `bevscode::terminal()` scene or `ThemedTerminal`: `bevscode` can't depend on the terminal (wezterm git deps), so the app colours it as before. Left as is: the PTY opens and highlighting starts by per-frame queries filtered on their own state (they pick up late inserts, which is what scenes need); the language-server adapter's runtime state isn't `Reflect`; the web app's `Embed` keeps entity ids rather than relationships, since its primary window outlives the editors.)*
31. Styled terminal crate (owner request, 2026-12-07): `crates/bevscode_terminal`, on `bevscode` and the terminal, with a `ThemedTerminal` marker and its sync (replacing the copies in the app and `examples_common`) and a `terminal(config)` scene. *(31 done. Decisions: a separate unpublished crate, because crates.io refuses a git dependency even behind a feature, so `bevscode` can't take the terminal; it folds into `bevscode` behind a feature if wezterm publishes. The layering test lists the styled crates instead of naming `bevscode` alone. The sync colours only marked terminals, as `ThemedEditor` does for editors; the user's shell stays the app's (policy).)*
32. Language server interaction and style (owner request, 2026-12-07: "test the style and interaction with more things on, like the lsp"; "does our app not have lsp?"). Split in three. 32a: interaction, found by driving an editor against rust-analyzer headlessly. 32b: popup and gutter style against Monaco (popup font, completion row details, the rename field, inlay hint spacing, diagnostics out of the gutter by default, crisp icons, a wavy squiggle). 32c: the app shows when a language server can't start, and gets a headless screenshot and scripted tour mode. *(32a done. Every file opened with a server was doubled in the server's copy (the opening `SetText` went out as an insertion after `didOpen`); signature help never showed (asked for before the `(` was emitted, and requests outside `Update` went ahead of the pending `didChange`); inlay hints were asked for every frame (a range past the text, refused and retried); code actions were empty (no `codeActionLiteralSupport`); hover cards were empty (no app added `BevyMarkdownPlugin`, now checked at start-up), stayed open on an empty answer, and laid markdown out in a row; and every card was taller than its content (laid out against the caret-wide anchor). Decisions: the hover card shows the diagnostics under the pointer, as Monaco does; completion after `(` stays, since rust-analyzer lists it as a trigger and VS Code honours it.)* *(32b done. Popup cards use the editor's font; completion rows show label details and a clipped type; rename starts with the name selected; inlay hints keep the server's padding; the gutter shows no diagnostics unless `RenderSettings` asks; icons baked at 32 px. Left for `bevy_instanced_text`: a smooth wavy squiggle (now a zigzag of sheared quads) and the extra gap after a scaled inlay hint, which the engine lays out in full-size cells.)* *(32c done. The app's status bar shows the file's server and why it isn't running (the server's last stderr line, now on `LspServerCrashed`); a server crash no longer despawns the editor; the layout fits the window; hover past a line's end shows nothing. `bevscode_headless` runs the examples and the app headless, with screenshots and scripts of real keys and pointer input; `apps/bevscode/tour/lsp.txt` tours the LSP features. Found and left for 32d: go-to-line has no field (Ctrl+G toggles a state nothing draws, so the digits go into the text), and the app's editor uses Bevy's subset font, so `…` is a missing glyph.)* 32d. Text in the popups and a context menu (owner request, 2026-12-08: "clipboard and selection in the popups? submenus?"): the rename and go-to-line fields on Bevy's text input (caret, selection, clipboard, IME), selectable hover and diagnostic text, the editor's context menu on `MenuPopup`, code actions grouped by kind, and the app's font; tested through real pointer input. *(32d done, split: go to line and rename are Bevy text inputs, drawn by bevscode and driven by the behaviour crates' field markers (`GotoLineField`, `RenameField`); keys bubbling from a field no longer reach the editor; the app embeds Fira Mono. Left for 32e: selectable hover and diagnostic text (`TextReadWriteMode::ReadOnly`), the context menu, code actions grouped by kind, and their picking tests. Found: `examples/assets/fonts/FiraMono-Regular.ttf` is Fira Code and `FiraMono-Medium.ttf` is DejaVu Sans, with no licence files.)* *(32e done: the editor's context menu (`bevy_code_editor::context_menu`, entries in groups from the editor, the LSP adapter and the app) drawn by bevscode on Bevy's `MenuPopup`, opened by a right-click (caret moved unless in the selection) or Shift+F10; code actions grouped by kind under headings; any press closes the hover. Bevy's menu focuses only items visibility has reached and closes a menu that hasn't taken focus, so the menu is spawned before `VisibilityPropagate`, and one reopened where it is is set opening again rather than respawned. Left for 32g: selectable hover and diagnostic text (Bevy's `TextInput` read-only, with focus in the hover card not closing it), and selection in markdown hovers, which Bevy's `Text` doesn't have.)* *(32f, owner request 2026-12-08: "does bevy ship with any [fonts] that would fit code editors and terminals? if so that'd be the best". Done: every font is Feathers' (Fira Mono Medium, Fira Sans); the scenes set Fira Mono; the mislabelled, unlicensed and non-redistributable font files are deleted. Nerd Font icons in shell prompts stay boxes: no Bevy font has them, and an installed-font fallback (`system_font_discovery` plus a family list, which works) is left to the app.)* *(32g done: diagnostic messages and plain-text hovers are read-only `TextInput`s (`HoverText`), and a hover with focus in it stays open until Escape or focus leaves. Bevy sizes a `TextInput` by line and digit counts, so a hidden `Text` twin gives it its room. Found: 32d's fields had no `TabIndex`, so a click in one focused the editor and closed it. Left: markdown hovers, which need selection in Bevy's `Text`; until then `copy_plain_text()` and per-code-block Copy (§2), neither built yet.)* *(32h done: context menu entries have conditions (`ContextMenuEntry::when`), asked as the menu opens; the LSP entries mirror what their commands check.)* *(32i done: the app's terminal falls back from Fira Mono to installed Nerd Fonts by name (a `FontSource::List` with `system_font_discovery`) for prompt icons. Left: the terminal draws a row as running text, so a glyph whose advance isn't its cells' (CJK, emoji) shifts what follows off the grid and the caret; it needs glyphs placed by column.)* *(32j done: `MarkdownDocument::plain_text()` (§2's `copy_plain_text()`) and a Copy button on markdown hovers. Per-code-block Copy isn't built: a hover is short, and a host can copy a block from the `MarkdownDocument`.)*

## 9. Pressure test
- *Lower PRs change APIs bevscode uses* → each PR migrates its bevscode callers in the same PR.
- *Duplicate-plugin regressions creep back* → embedding harnesses add every prerequisite after ours; until U1 ships, they can't pass for anything using `InstancedTextInteractionPlugin`.
- *Popups invisible between PR 18 and PR 20* (no visuals in the unstyled crate, D21) → acceptable mid-stack; examples that need popups pin the previous tag until PR 20.
- *`ListBox` doesn't navigate without focus* → the editor drives `ActiveDescendant`; verify in PR 18 before committing to it (`ListController`).
- *Derived colours look poor on some backgrounds* → `light_host`/dark examples in the visual pass; contrast check helper using `bevy_color` luminance.
- *Feathers API churn between Bevy versions* → only the styled crate touches Feathers; unstyled crates are unaffected (the proof the split is right).
- *Apps replace `UiTheme` and lose our tokens* → token reads fall back to the widget's derived default; never fuchsia.
- *`Popover` flips/margins differ from hand anchoring* → keep a placement test for in-bounds cases; visual check.
- *Messages → EntityEvents silently break hosts* → CHANGELOG notes; pick one kind per type, no dual derive.
- *Upstream atlas scale* → tracked upstream; `two_windows` example shows it.
- *Multi-selection apply loop diverges from upstream's single-selection semantics* (D23) → the loop calls upstream's `apply_text_edit` per selection, so per-command behaviour is upstream's by construction; tests compare one-selection results against `apply_text_edit_queue` on the same input.
- *Journal grows if no emit system runs* (a host using `RopeBuffer` without the editor plugin) → the journal is drained by `InstancedTextEditPlugin`'s emit system and capped/cleared when no one reads it; documented on `RopeBuffer`.
