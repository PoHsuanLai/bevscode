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

### Migration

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
