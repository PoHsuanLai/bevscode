//! Block tree to `bevy_ui` entity tree.
//!
//! Each [`Block`] becomes a flex child of the markdown root. Inline
//! runs become `TextSpan` children of a parent `Text` entity (how
//! `bevy_text` composes multi-style paragraphs).

use bevy::prelude::*;

use crate::blocks::{
    CodeBlock, Heading, ImageBlock, List, ListItem, Paragraph, Quote, Rule, Table, TableCell,
    TaskCheckbox,
};
use crate::highlight::{code_spans, CodeStyle, MarkdownHighlighter, PendingHighlight};
use crate::parse::{Block, ColumnAlignment, Inline, InlineStyle, ListEntry};
use crate::theme::{MarkdownFonts, MarkdownTheme};

/// Href marker on link [`TextSpan`]s for click-handler systems.
#[derive(Component, Clone, Debug)]
pub struct MarkdownLink(pub String);

/// Spawns `blocks` under `parent`, drawn with `theme`; fenced code is
/// highlighted by `highlighter`, through its cache.
pub fn spawn_markdown(
    parent: &mut ChildSpawnerCommands<'_>,
    blocks: &[Block],
    theme: &MarkdownTheme<'_>,
    highlighter: &MarkdownHighlighter,
) {
    for block in blocks {
        spawn_block(parent, block, theme, highlighter);
    }
}

fn spawn_block(
    parent: &mut ChildSpawnerCommands<'_>,
    block: &Block,
    theme: &MarkdownTheme<'_>,
    highlighter: &MarkdownHighlighter,
) {
    match block {
        Block::Heading { level, inlines } => spawn_heading(parent, *level, inlines, theme),
        Block::Paragraph(inlines) => spawn_paragraph(parent, inlines, theme),
        Block::CodeBlock { lang, text } => {
            spawn_code_block(parent, lang.as_deref(), text, theme, highlighter)
        }
        Block::List { start, items } => spawn_list(parent, *start, items, theme, highlighter),
        Block::Blockquote(children) => spawn_blockquote(parent, children, theme, highlighter),
        Block::Rule => spawn_rule(parent, theme),
        Block::Table {
            alignments,
            head,
            rows,
        } => spawn_table(parent, alignments, head, rows, theme),
    }
}

fn spawn_heading(
    parent: &mut ChildSpawnerCommands<'_>,
    level: u8,
    inlines: &[Inline],
    theme: &MarkdownTheme<'_>,
) {
    let scale = theme.scales.0[(level.clamp(1, 6) as usize) - 1];
    let size = theme.spacing.base_font_size * scale;
    parent
        .spawn((
            Heading { level },
            Text::default(),
            TextFont {
                font: FontSource::Handle(
                    theme
                        .fonts
                        .bold
                        .clone()
                        .unwrap_or_else(|| theme.fonts.body.clone()),
                ),
                font_size: bevy::text::FontSize::Px(size),
                ..default()
            },
            TextColor(theme.colors.text),
            Node {
                margin: UiRect {
                    top: Val::Px(theme.spacing.block_gap * 1.5),
                    bottom: Val::Px(theme.spacing.block_gap * 0.5),
                    ..default()
                },
                ..default()
            },
        ))
        .with_children(|text_parent| {
            for inline in inlines {
                spawn_inline_span(text_parent, inline, theme, size, true);
            }
        });
}

fn spawn_paragraph(
    parent: &mut ChildSpawnerCommands<'_>,
    inlines: &[Inline],
    theme: &MarkdownTheme<'_>,
) {
    if is_image_line(inlines) {
        spawn_images(parent, inlines, theme);
        return;
    }
    let size = theme.spacing.base_font_size;
    parent
        .spawn((
            Paragraph,
            Text::default(),
            TextFont {
                font: FontSource::Handle(theme.fonts.body.clone()),
                font_size: bevy::text::FontSize::Px(size),
                ..default()
            },
            TextColor(theme.colors.text),
            Node {
                margin: UiRect {
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                ..default()
            },
        ))
        .with_children(|text_parent| {
            for inline in inlines {
                spawn_inline_span(text_parent, inline, theme, size, false);
            }
        });
}

fn spawn_code_block(
    parent: &mut ChildSpawnerCommands<'_>,
    lang: Option<&str>,
    text: &str,
    theme: &MarkdownTheme<'_>,
    highlighter: &MarkdownHighlighter,
) {
    let border_visible = theme.colors.code_border.alpha() > 0.0;
    let style = CodeStyle {
        font: TextFont {
            font: FontSource::Handle(theme.fonts.mono.clone()),
            font_size: bevy::text::FontSize::Px(theme.spacing.base_font_size),
            ..default()
        },
        text: theme.colors.text,
        colors: theme.code.clone(),
    };
    // A block highlighted before is coloured now; any other is drawn plain
    // and recoloured when its highlight task finishes.
    let cached = highlighter.cached(lang, text);
    parent
        .spawn((
            CodeBlock {
                lang: lang.map(str::to_owned),
            },
            Node {
                padding: theme.spacing.code_padding,
                margin: UiRect {
                    top: Val::Px(theme.spacing.block_gap * 0.5),
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                width: Val::Percent(100.0),
                border: if border_visible {
                    UiRect::all(Val::Px(1.0))
                } else {
                    UiRect::ZERO
                },
                border_radius: BorderRadius::all(Val::Px(theme.spacing.code_corner_radius)),
                ..default()
            },
            BackgroundColor(theme.colors.code_bg),
            BorderColor::all(theme.colors.code_border),
        ))
        .with_children(|outer| {
            let mut code = outer.spawn((
                Text::default(),
                style.font.clone(),
                TextColor(theme.colors.text),
            ));
            code.with_children(|t| {
                for span in code_spans(text, cached.as_deref().unwrap_or_default(), &style) {
                    t.spawn(span);
                }
            });
            if cached.is_none() {
                code.insert(PendingHighlight {
                    lang: lang.map(str::to_owned),
                    code: text.to_owned(),
                    highlighter: highlighter.clone(),
                    style,
                });
            }
        });
}

fn spawn_list(
    parent: &mut ChildSpawnerCommands<'_>,
    start: Option<u64>,
    items: &[ListEntry],
    theme: &MarkdownTheme<'_>,
    highlighter: &MarkdownHighlighter,
) {
    let size = theme.spacing.base_font_size;
    parent
        .spawn((
            List { start },
            Node {
                flex_direction: FlexDirection::Column,
                margin: UiRect {
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                ..default()
            },
        ))
        .with_children(|list| {
            for (i, item) in items.iter().enumerate() {
                list.spawn((
                    ListItem {
                        checked: item.checked,
                    },
                    Node {
                        flex_direction: FlexDirection::Row,
                        margin: UiRect {
                            left: Val::Px(theme.spacing.list_indent),
                            ..default()
                        },
                        ..default()
                    },
                ))
                .with_children(|row| {
                    let gap = UiRect {
                        right: Val::Px(size * 0.4),
                        ..default()
                    };
                    if let Some(checked) = item.checked {
                        spawn_checkbox(row, checked, theme, gap);
                    } else {
                        let marker = match start {
                            Some(first) => format!("{}.", first.saturating_add(i as u64)),
                            None => "•".to_string(),
                        };
                        row.spawn((
                            Text::new(marker),
                            TextFont {
                                font: FontSource::Handle(theme.fonts.body.clone()),
                                font_size: bevy::text::FontSize::Px(size),
                                ..default()
                            },
                            TextColor(theme.colors.text),
                            Node {
                                margin: gap,
                                ..default()
                            },
                        ));
                    }
                    row.spawn((Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        ..default()
                    },))
                        .with_children(|content| {
                            for block in &item.blocks {
                                spawn_block(content, block, theme, highlighter);
                            }
                        });
                });
            }
        });
}

/// A task-list box: drawn with nodes, not glyphs, so it needs no font
/// coverage. Filled with the text colour when ticked.
fn spawn_checkbox(
    row: &mut ChildSpawnerCommands<'_>,
    checked: bool,
    theme: &MarkdownTheme<'_>,
    mut margin: UiRect,
) {
    let size = theme.spacing.base_font_size;
    let side = (size * 0.75).round();
    // Centre the box on the first line of text.
    margin.top = Val::Px(((size * theme.spacing.line_height_mul - side) / 2.0).max(0.0));
    let mut checkbox = row.spawn((
        TaskCheckbox,
        Node {
            width: Val::Px(side),
            height: Val::Px(side),
            flex_shrink: 0.0,
            margin,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(side * 0.2)),
            ..default()
        },
        BorderColor::all(theme.colors.text),
    ));
    if checked {
        checkbox.insert((bevy::ui::Checked, BackgroundColor(theme.colors.text)));
    }
}

fn spawn_blockquote(
    parent: &mut ChildSpawnerCommands<'_>,
    children: &[Block],
    theme: &MarkdownTheme<'_>,
    highlighter: &MarkdownHighlighter,
) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                border: UiRect {
                    left: Val::Px(theme.spacing.blockquote_border_width),
                    ..default()
                },
                padding: UiRect {
                    left: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                margin: UiRect {
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                ..default()
            },
            BorderColor::all(theme.colors.blockquote_border),
            Quote,
        ))
        .with_children(|q| {
            q.spawn((Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..default()
            },))
                .with_children(|inner| {
                    for block in children {
                        spawn_block(inner, block, theme, highlighter);
                    }
                });
        });
}

fn spawn_rule(parent: &mut ChildSpawnerCommands<'_>, theme: &MarkdownTheme<'_>) {
    parent.spawn((
        Rule,
        Node {
            height: Val::Px(1.0),
            width: Val::Percent(100.0),
            margin: UiRect::vertical(Val::Px(theme.spacing.block_gap)),
            ..default()
        },
        BackgroundColor(theme.colors.hr),
    ));
}

fn spawn_table(
    parent: &mut ChildSpawnerCommands<'_>,
    alignments: &[ColumnAlignment],
    head: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    theme: &MarkdownTheme<'_>,
) {
    let columns = alignments
        .len()
        .max(head.len())
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if columns == 0 {
        return;
    }
    let size = theme.spacing.base_font_size;
    let border = theme.colors.code_border;
    parent
        .spawn((
            Table { columns },
            Node {
                display: Display::Grid,
                grid_template_columns: vec![RepeatedGridTrack::auto(
                    u16::try_from(columns).unwrap_or(u16::MAX),
                )],
                align_self: AlignSelf::Start,
                // Wider than its parent, cells wrap instead.
                max_width: Val::Percent(100.0),
                margin: UiRect {
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(border),
        ))
        .with_children(|grid| {
            let all_rows = std::iter::once(head).chain(rows.iter().map(Vec::as_slice));
            for (row, cells) in all_rows.enumerate() {
                let header = row == 0;
                // Short rows are padded, so the grid stays rectangular.
                for column in 0..columns {
                    let inlines = cells.get(column).map(Vec::as_slice).unwrap_or_default();
                    let justify = match alignments.get(column) {
                        Some(ColumnAlignment::Center) => JustifyContent::Center,
                        Some(ColumnAlignment::Right) => JustifyContent::End,
                        _ => JustifyContent::Start,
                    };
                    grid.spawn((
                        TableCell {
                            row,
                            column,
                            header,
                        },
                        Node {
                            justify_content: justify,
                            padding: UiRect::axes(Val::Px(size * 0.6), Val::Px(size * 0.3)),
                            border: UiRect::all(Val::Px(0.5)),
                            ..default()
                        },
                        BorderColor::all(border),
                        BackgroundColor(if header {
                            theme.colors.code_bg
                        } else {
                            Color::NONE
                        }),
                    ))
                    .with_children(|cell| {
                        cell.spawn((
                            Text::default(),
                            TextFont {
                                font: FontSource::Handle(theme.fonts.body.clone()),
                                font_size: bevy::text::FontSize::Px(size),
                                ..default()
                            },
                            TextColor(theme.colors.text),
                        ))
                        .with_children(|text| {
                            for inline in inlines {
                                spawn_inline_span(text, inline, theme, size, header);
                            }
                        });
                    });
                }
            }
        });
}

/// A paragraph of only images, linked or not (and the breaks between).
fn is_image_line(inlines: &[Inline]) -> bool {
    let mut images = 0;
    for inline in inlines {
        match inline {
            Inline::Image { .. } => images += 1,
            Inline::Link { children, .. }
                if !children.is_empty()
                    && children.iter().all(|c| matches!(c, Inline::Image { .. })) =>
            {
                images += children.len()
            }
            Inline::SoftBreak | Inline::HardBreak => {}
            Inline::Text { text, .. } if text.trim().is_empty() => {}
            _ => return false,
        }
    }
    images > 0
}

fn spawn_images(
    parent: &mut ChildSpawnerCommands<'_>,
    inlines: &[Inline],
    theme: &MarkdownTheme<'_>,
) {
    let images = inlines.iter().flat_map(|inline| match inline {
        Inline::Image { .. } => vec![(inline, None)],
        Inline::Link { href, children } => children.iter().map(|c| (c, Some(href))).collect(),
        _ => Vec::new(),
    });
    for (image, href) in images {
        let Inline::Image { src, title, alt } = image else {
            continue;
        };
        // The alt text is on the block itself, not a child, so a host's
        // `On<Add<ImageBlock>>` observer can swap it for the picture.
        let mut block = parent.spawn((
            ImageBlock {
                src: src.clone(),
                title: title.clone(),
                alt: alt.clone(),
            },
            Text::new(alt.clone()),
            TextFont {
                font: pick_face(
                    InlineStyle {
                        italic: true,
                        ..default()
                    },
                    theme.fonts,
                    false,
                ),
                font_size: bevy::text::FontSize::Px(theme.spacing.base_font_size),
                ..default()
            },
            TextColor(theme.colors.text),
            Node {
                margin: UiRect {
                    bottom: Val::Px(theme.spacing.block_gap),
                    ..default()
                },
                ..default()
            },
        ));
        // A linked image (a README badge) keeps its link.
        if let Some(href) = href {
            block.insert(MarkdownLink(href.clone()));
        }
    }
}

fn spawn_inline_span(
    parent: &mut ChildSpawnerCommands<'_>,
    inline: &Inline,
    theme: &MarkdownTheme<'_>,
    size: f32,
    heading: bool,
) {
    match inline {
        Inline::Text { text, style } => {
            parent.spawn((
                TextSpan::new(text.clone()),
                TextFont {
                    font: pick_face(*style, theme.fonts, heading),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.text),
            ));
        }
        Inline::Code(code) => {
            // `TextSpan` has no per-span background in Bevy 0.18, so
            // inline code uses mono font + `inline_code_bg` as foreground.
            parent.spawn((
                TextSpan::new(code.clone()),
                TextFont {
                    font: FontSource::Handle(theme.fonts.mono.clone()),
                    font_size: bevy::text::FontSize::Px(size * 0.92),
                    ..default()
                },
                TextColor(theme.colors.inline_code_bg),
            ));
        }
        Inline::Link { href, children } => {
            for child in children {
                spawn_link_child(parent, child, theme, size, heading, href);
            }
        }
        Inline::Image { alt, .. } => {
            // Among text an image is its alt text, in italics.
            parent.spawn((
                TextSpan::new(alt.clone()),
                TextFont {
                    font: pick_face(
                        InlineStyle {
                            italic: true,
                            ..default()
                        },
                        theme.fonts,
                        heading,
                    ),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.text),
            ));
        }
        Inline::SoftBreak => {
            parent.spawn((
                TextSpan::new(" ".to_string()),
                TextFont {
                    font: FontSource::Handle(theme.fonts.body.clone()),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.text),
            ));
        }
        Inline::HardBreak => {
            parent.spawn((
                TextSpan::new("\n".to_string()),
                TextFont {
                    font: FontSource::Handle(theme.fonts.body.clone()),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.text),
            ));
        }
    }
}

fn spawn_link_child(
    parent: &mut ChildSpawnerCommands<'_>,
    inline: &Inline,
    theme: &MarkdownTheme<'_>,
    size: f32,
    heading: bool,
    href: &str,
) {
    match inline {
        Inline::Text { text, style } => {
            parent.spawn((
                TextSpan::new(text.clone()),
                TextFont {
                    font: pick_face(*style, theme.fonts, heading),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.link),
                MarkdownLink(href.to_string()),
            ));
        }
        Inline::Code(code) => {
            parent.spawn((
                TextSpan::new(code.clone()),
                TextFont {
                    font: FontSource::Handle(theme.fonts.mono.clone()),
                    font_size: bevy::text::FontSize::Px(size * 0.92),
                    ..default()
                },
                TextColor(theme.colors.link),
                MarkdownLink(href.to_string()),
            ));
        }
        Inline::Link { .. } => {
            // Nested links are non-standard; ignored.
        }
        Inline::Image { alt, .. } => {
            parent.spawn((
                TextSpan::new(alt.clone()),
                TextFont {
                    font: pick_face(InlineStyle::default(), theme.fonts, heading),
                    font_size: bevy::text::FontSize::Px(size),
                    ..default()
                },
                TextColor(theme.colors.link),
                MarkdownLink(href.to_string()),
            ));
        }
        Inline::SoftBreak | Inline::HardBreak => {
            spawn_inline_span(parent, inline, theme, size, heading);
        }
    }
}

fn pick_face(style: InlineStyle, fonts: &MarkdownFonts, heading: bool) -> FontSource {
    FontSource::Handle(pick_face_handle(style, fonts, heading))
}

fn pick_face_handle(style: InlineStyle, fonts: &MarkdownFonts, heading: bool) -> Handle<Font> {
    if style.bold && style.italic {
        if let Some(h) = fonts.bold_italic.clone() {
            return h;
        }
    }
    if style.bold {
        if let Some(h) = fonts.bold.clone() {
            return h;
        }
    }
    if style.italic {
        if let Some(h) = fonts.italic.clone() {
            return h;
        }
    }
    if heading {
        if let Some(h) = fonts.bold.clone() {
            return h;
        }
    }
    fonts.body.clone()
}
