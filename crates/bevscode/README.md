# bevscode

The styled layer for [`bevy_code_editor`](../bevy_code_editor) and
[`bevy_markdown`](../bevy_markdown), built on Bevy's Feathers. It plays the
role for these widgets that `bevy_feathers` plays for `bevy_ui_widgets`.
The unstyled crates have no theme dependency. This crate maps a Feathers
`UiTheme` onto their plain colour components.

```rust,no_run
use bevy::feathers::{theme::UiTheme, FeathersPlugins};
use bevy::prelude::*;

App::new()
    .add_plugins((DefaultPlugins, FeathersPlugins))
    // ... the widgets' own plugins (`CodeEditorPlugins`, `BevyMarkdownPlugin`).
    .add_plugins(bevscode::BevscodePlugin)
    .insert_resource(UiTheme(bevscode::dark_theme()))
    .add_systems(Startup, |mut commands: Commands| {
        commands.spawn(Camera2d);
        commands.spawn_scene(bevscode::code_editor(()));
        commands.spawn_scene(bevscode::markdown("# Hello"));
    })
    .run();
```

- **Tokens** (`bevscode::tokens`): `bevscode.editor.*`,
  `bevscode.diagnostic.*`, `bevscode.syntax.*`, `bevscode.markdown.*` and
  `bevscode.terminal.*`, in Feathers' token namespace.
- **Terminal colours**: `terminal_colors(&theme, surface)` reads the
  terminal tokens. bevscode doesn't depend on the (unpublished)
  `bevy_terminal_emulator`; `bevscode_terminal` in the repository applies
  them (`ThemedTerminal`, `BevscodeTerminalPlugin`) and has a
  `terminal(config)` scene.
- **Dark theme**: `extend_dark_theme(&mut props)` adds dark defaults for
  them to a dark theme, keeping tokens it already has (a light theme sets
  its own syntax tokens, or none, and the editor picks its light preset). `dark_theme()` is Feathers' dark theme
  with them. The editor's background and text follow Feathers' pane surface
  and text. Decoration and markdown accent colours are left to the widgets,
  which derive them from text and background.
- **Sync**: put `ThemedEditor` on a `CodeEditor` or `ThemedMarkdown` on a
  `Markdown` view to style it. The theme then owns those colours. A token
  the theme lacks falls back to the widget's own colour, not Feathers'
  fuchsia, so a theme written without bevscode's tokens still looks right.
  Containers' `ThemeContext` picks surface overrides.
- **Scenes**: `code_editor(editor)` is the editor with its standard gutter row; `editor` adds to the editor (`TextSource`, `GrammarName`, settings).
  `markdown(source)` is a markdown view. Both are themed; the editor row's
  background (behind the gutter) follows `bevscode.editor.bg` through
  `ThemedBackground`, which any node can use. `ThemedText` and
  `ThemedBorder` do the same for `TextColor` and `BorderColor`.

- **Gutter**: the editor's fold toggles and glyph-margin icons are
  unstyled nodes; `BevscodePlugin` gives them images (embedded Iconoir
  icons, tinted with each node's colour) and turns the chevron with its
  fold over 120 ms. The images are in `gutter::IconAtlas`.

- **Popups** (the `lsp` feature): views of the language-server adapter's
  popups (`bevy_code_editor_lsp`): the completion menu, hover card,
  signature help, code actions list and rename field. The adapter keeps
  each popup's state on the editor and decides when it opens, closes and
  which row is selected. A view draws that state as a card under a
  `TextAnchor` on the editor, placed by Bevy's `Popover` next to the
  character it is about, and rebuilt only when what it shows changes (a
  list's selection moves in place; a card taller than 320 px scrolls). A
  click on a row triggers the adapter's `ApplyCompletion` /
  `ApplyCodeAction`. Cards use Feathers' menu tokens (`MENU_BG`,
  `MENU_BORDER`, `LISTROW_BG_SELECTED`, `TEXT_MAIN`, `TEXT_DIM`) with
  fallbacks, through `ThemedBackground`, `ThemedBorder` and `ThemedText`.
  The plugin inserts the adapter's `LspPopupsPresented`, so the popups
  take their keys.
- The editor's context menu (`context_menu`), on Bevy's `MenuPopup`: the
  entries `bevy_code_editor::context_menu` lists, by group, with their keys.

Popups and the menu need Bevy's `PopoverPlugin` and `MenuPlugin`, with or
without `lsp`; with it, a hover's Copy button needs `ButtonPlugin`. All are in
`UiWidgetsPlugins`, which `DefaultPlugins`
includes when Bevy's `bevy_ui_widgets` feature is on (Feathers turns it on).

With `bevy_winit`, enable Bevy's `custom_cursor` feature (in Bevy's
defaults): Feathers turns on custom cursors in `bevy_window`, and
`bevy_winit` doesn't build without the matching feature.

`BevscodePlugin` adds no other crate's plugins. Add Feathers
(`FeathersPlugins`, which also registers the Fira Mono the `code_editor`
scene uses) and the widgets' plugins yourself; it checks for `bevy_markdown::BevyMarkdownPlugin`
and Bevy's `PopoverPlugin`, `MenuPlugin` and (with `lsp`) `ButtonPlugin` when the app starts, and names
what's missing.
