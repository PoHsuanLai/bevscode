# bevy_markdown

[![crates.io](https://img.shields.io/crates/v/bevy_markdown.svg)](https://crates.io/crates/bevy_markdown)
[![docs.rs](https://docs.rs/bevy_markdown/badge.svg)](https://docs.rs/bevy_markdown)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/PoHsuanLai/bevscode/blob/main/LICENSE-MIT)
[![Bevy](https://img.shields.io/badge/Bevy-0.20-blue)](https://bevyengine.org)

A CommonMark renderer for Bevy. It parses markdown with [pulldown-cmark](https://crates.io/crates/pulldown-cmark) and builds a `bevy_ui` + `bevy_text` node tree under the entity you put it on.

Use it for LSP hover and documentation popups, README and changelog viewers, in-game help, and patch notes: any short-to-medium document in a Bevy UI.

## Quick start

```rust
use bevy::prelude::*;
use bevy_markdown::prelude::*;

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        MarkdownSource::from("# Hello\n\nSome **bold** text and `code`."),
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(16.0)),
            ..default()
        },
    ));
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(BevyMarkdownPlugin)
        .add_systems(Startup, setup)
        .run();
}
```

`BevyMarkdownPlugin` adds no other plugin.

## Model and view

| Component | What it is |
|---|---|
| **`MarkdownDocument(Vec<Block>)`** | The model: the parsed document. Immutable: insert a new one to change it. `Reflect` and `Clone`. |
| **`MarkdownSource(String)`** | CommonMark text. Each insert parses it into the entity's `MarkdownDocument`. |
| **`Markdown`** | The view: draws the entity's document as `Node`/`Text`/`TextSpan` children. Inserting the view or a new document, or changing a theme component, rebuilds it once that frame, in `MarkdownSystems::Rebuild` (`PostUpdate`, before UI layout). |

Use either a `MarkdownSource` or documents you insert yourself: each source insert replaces the document. `MarkdownSource` brings `Markdown`, and `Markdown` brings an empty document and the theme components, so one `MarkdownSource` is enough. A provider that already has structure (a language server, a chat stream appending to a reply) can skip CommonMark and insert `MarkdownDocument` blocks directly:

```rust
commands.spawn((Markdown, MarkdownDocument::parse("Streaming…")));
// later, as more arrives:
commands.entity(reply).insert(MarkdownDocument(blocks_so_far));
```

## What it renders

- Headings, H1 to H6
- Paragraphs, with **bold** and *italic* (`TextFont` weight and style), ~~strikethrough~~, `inline code` (on a `TextBackgroundColor`) and underlined links
- Fenced code blocks, syntax-highlighted
- Ordered lists (from any start number), bulleted lists, nested lists and GFM task lists
- Blockquotes
- Horizontal rules
- GFM tables, with column alignment
- Images: an image on its own line (linked or not, like a README badge) becomes an `ImageBlock` node showing its alt text, which you can swap for the picture (below); an image among text is drawn as its alt text

### Block markers

Each block node carries a marker component from `bevy_markdown::blocks`: `Heading { level }`, `Paragraph`, `CodeBlock { lang }`, `Quote`, `List { start }`, `ListItem { checked }`, `TaskCheckbox` (plus Bevy's `Checked` when ticked), `Rule`, `Table { columns }`, `TableCell { row, column, header }` and `ImageBlock { src, title, alt }`. Query them to style or replace parts of a document. The crate loads no images, so to show them, observe `ImageBlock`:

```rust
fn load_images(
    added: On<Add<ImageBlock>>,
    blocks: Query<&ImageBlock>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let entity = added.event().entity;
    let Ok(block) = blocks.get(entity) else { return };
    commands
        .entity(entity)
        .remove::<Text>() // the alt text
        .insert(ImageNode::new(assets.load(block.src.clone())));
}
```

## Theming

Sizes come from the view's own Bevy text components, so one `font_size` scales the whole document:

| Component | What it controls |
|---|---|
| **`TextFont`** | The body font and size. Headings are multiples of the size (`HEADING_SCALES`, 2× down to 0.85×) in the same unit, so `FontSize::Rem` documents follow `RemSize`. Gaps and padding are `Val::Em`, so they scale too. |
| **`LineHeight`** | Line height of every text block (default 1.4× the font size). |
| **`MarkdownFonts`** | `mono` for code (Bevy's default font unless set), plus optional `bold`, `italic` and `bold_italic` faces. Without them, bold and italic runs set `TextFont::weight` and `style` on the body font, which a font family or variable font resolves. |
| **`TextColor`** | The text colour (Bevy's default is white, which suits a dark host). Every other colour derives from it, so on a light host set a dark `TextColor` and the rest follows: dark text gets light-background defaults. The view doesn't look at what is behind it. |
| **`MarkdownColors`** | Overrides, each `None` by default: link, code-block background and border, inline-code background, blockquote border, rule. Unset ones are tints of the text colour (the link is a blue for its lightness). |
| **`CodeColors`** | Optional code token colours (see below). Without it, `CodeColors::dark()` or `CodeColors::light()` applies, picked by the text colour. |

Each one defaults on its own, so override only the one you need:

```rust
commands.spawn((
    MarkdownSource::from(doc),
    TextFont { font: assets.load("fonts/Inter.ttf").into(), font_size: FontSize::Px(16.0), ..default() },
    TextColor(Color::srgb(0.1, 0.1, 0.12)), // dark text: light-background colours
    MarkdownColors { code_bg: Some(Color::srgb(0.95, 0.95, 0.97)), ..default() },
));
```

To restyle one kind of block (code-block padding, heading margins), observe its marker (below) and change its `Node`.

## Code highlighting

Each view's `MarkdownHighlighter` component names the tokens of its fenced code blocks, and its `CodeColors` component colours them. With the default `syntect` feature, the highlighter is [syntect](https://crates.io/crates/syntect)'s bundled grammars, chosen by the fence's language tag (`rust`, `py`, `ts`, ...). It is pure Rust, so no C toolchain is needed.

Highlighting runs off the main thread. A block is drawn plain, then recoloured when its highlight finishes. Results are cached, so rebuilding a view (a theme change, a re-inserted document) colours it at once.

To use your own highlighter (your editor's tree-sitter grammars, say), implement `CodeHighlighter` and put it on the view:

```rust
pub trait CodeHighlighter: Send + Sync + 'static {
    /// Tokens of `code` (byte range + name such as `keyword` or
    /// `function.method`), sorted by start, not overlapping.
    fn highlight(&self, lang: Option<&str>, code: &str) -> Vec<CodeSpan>;
}

commands.spawn((
    MarkdownSource::from(doc),
    MarkdownHighlighter::new(MyHighlighter::default()),
    CodeColors { keyword: Color::srgb(0.8, 0.4, 0.9), ..default() },
));
```

`CodeColors` maps a token by its first segment (`function.method` is a `function`). Text outside every span keeps the text colour. `NoHighlight` leaves blocks plain.

## Links

Each link's text spans are underlined and carry a `LinkTarget(href)`. With the `picking` feature, clicking one fires `LinkClicked`, which bubbles from the span up to the view (`clicked.span` is the clicked span wherever you observe it). The crate opens nothing; observe the event and decide:

```rust
commands.spawn(MarkdownSource::from(doc)).observe(|clicked: On<LinkClicked>| {
    info!("open {}", clicked.href);
});
```

The click needs Bevy's UI picking backend in the app (`DefaultPlugins` with the `ui` feature has it).

## Features

| Feature | Default | What it adds |
|---|---|---|
| `picking` | yes | `LinkClicked` on link clicks, through Bevy's UI picking (`bevy/ui_picking`). |
| `syntect` | yes | `syntect::SyntectHighlighter`, the default highlighter for code blocks. |

Without `syntect`, code blocks stay plain unless a view has a `MarkdownHighlighter` of your own. Without `picking`, links are still underlined and tagged but clicks do nothing:

```toml
bevy_markdown = { version = "0.2", default-features = false }
```

The crate enables only the Bevy features it uses (`bevy_ui`, `bevy_text`, `bevy_color` and `bevy_asset`): no renderer and no font. To see anything, your app needs Bevy's UI rendering (`bevy_ui_render`, part of the `ui` feature and of the defaults) and a font (Bevy's `default_font` feature, or set the view's `TextFont` and `MarkdownFonts`).

## Parsing without rendering

`bevy_markdown::parse(source)` (or `MarkdownDocument::parse`) returns the document as a `Vec<Block>` of headings, paragraphs, code blocks, lists, blockquotes, rules and tables, with `Inline` runs. Use it to build your own view, or to inspect a document without spawning anything.

## Example

```sh
cargo run -p bevy_markdown --example markdown_viewer
# or write a screenshot and exit:
cargo run -p bevy_markdown --example markdown_viewer -- out.png
```

## Bevy compatibility

| `bevy_markdown` | Bevy |
|---|---|
| 0.2 | 0.20 |

## License

MIT OR Apache-2.0
