//! Block tree to `bevy_ui` entity tree.
//!
//! Each [`Block`] becomes a flex child of the markdown root. Inline
//! runs become `TextSpan` children of a parent `Text` entity (how
//! `bevy_text` composes multi-style paragraphs).
//!
//! Sizes follow the view's `TextFont`: text is a multiple of its
//! `font_size` (in whatever unit it has), and every node carries the
//! `TextFont` of its scale so its margins and padding, in `Val::Em`, are
//! relative to it. Hairlines (borders, rules) stay in pixels.

use bevy::prelude::*;
use bevy::text::LineHeight;

use crate::blocks::{
    CodeBlock, Heading, ImageBlock, List, ListItem, Paragraph, Quote, Rule, Table, TableCell,
    TaskCheckbox,
};
use crate::highlight::{code_spans, CodeStyle, MarkdownHighlighter, PendingHighlight};
use crate::links::LinkTarget;
use crate::parse::{Block, ColumnAlignment, Inline, InlineStyle, ListEntry};
use crate::theme::{MarkdownTheme, HEADING_SCALES, INLINE_CODE_SCALE};

/// The gap below a block, in ems of its own font.
const BLOCK_GAP: Val = Val::Em(0.6);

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

/// A `Text` node: its text (empty when spans follow), font, colour and
/// line height.
fn text_node(theme: &MarkdownTheme<'_>, text: Text, font: TextFont) -> impl Bundle {
    (text, font, TextColor(theme.colors.text), theme.line_height)
}

fn spawn_heading(
    parent: &mut ChildSpawnerCommands<'_>,
    level: u8,
    inlines: &[Inline],
    theme: &MarkdownTheme<'_>,
) {
    let scale = HEADING_SCALES[(level.clamp(1, 6) as usize) - 1];
    parent
        .spawn((
            Heading { level },
            text_node(
                theme,
                Text::default(),
                theme.face(InlineStyle::default(), true, scale),
            ),
            Node {
                // In body ems (divided by the scale, since `Em` here is the
                // heading's size), so every level has the same gaps.
                margin: UiRect {
                    top: Val::Em(0.85 / scale),
                    bottom: Val::Em(0.3 / scale),
                    ..default()
                },
                ..default()
            },
        ))
        .with_children(|text_parent| {
            for inline in inlines {
                spawn_inline_span(text_parent, inline, theme, scale, true);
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
    parent
        .spawn((
            Paragraph,
            text_node(theme, Text::default(), theme.body(1.0)),
            Node {
                margin: UiRect::bottom(BLOCK_GAP),
                ..default()
            },
        ))
        .with_children(|text_parent| {
            for inline in inlines {
                spawn_inline_span(text_parent, inline, theme, 1.0, false);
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
        font: theme.mono(1.0),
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
            theme.mono(1.0),
            Node {
                padding: UiRect::axes(Val::Em(0.7), Val::Em(0.55)),
                margin: UiRect {
                    top: Val::Em(0.3),
                    bottom: BLOCK_GAP,
                    ..default()
                },
                width: Val::Percent(100.0),
                border: if border_visible {
                    UiRect::all(Val::Px(1.0))
                } else {
                    UiRect::ZERO
                },
                border_radius: BorderRadius::all(Val::Em(0.3)),
                ..default()
            },
            BackgroundColor(theme.colors.code_bg),
            BorderColor::all(theme.colors.code_border),
        ))
        .with_children(|outer| {
            let mut code = outer.spawn(text_node(theme, Text::default(), style.font.clone()));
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
    parent
        .spawn((
            List { start },
            theme.body(1.0),
            Node {
                flex_direction: FlexDirection::Column,
                margin: UiRect::bottom(BLOCK_GAP),
                ..default()
            },
        ))
        .with_children(|list| {
            for (i, item) in items.iter().enumerate() {
                list.spawn((
                    ListItem {
                        checked: item.checked,
                    },
                    theme.body(1.0),
                    Node {
                        flex_direction: FlexDirection::Row,
                        margin: UiRect::left(Val::Em(1.4)),
                        ..default()
                    },
                ))
                .with_children(|row| {
                    let gap = UiRect::right(Val::Em(0.4));
                    if let Some(checked) = item.checked {
                        spawn_checkbox(row, checked, theme, gap);
                    } else {
                        let marker = match start {
                            Some(first) => format!("{}.", first.saturating_add(i as u64)),
                            None => "•".to_string(),
                        };
                        row.spawn((
                            text_node(theme, Text::new(marker), theme.body(1.0)),
                            Node {
                                margin: gap,
                                ..default()
                            },
                        ));
                    }
                    row.spawn((
                        theme.body(1.0),
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            ..default()
                        },
                    ))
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
    const SIDE: f32 = 0.75;
    // Whole pixels when the size is known, so the border is crisp; ems
    // otherwise. Centred on the first line of text.
    let (side, radius, top) = match theme.text.font_size {
        bevy::text::FontSize::Px(font) => {
            let side = (font * SIDE).round();
            let line = match theme.line_height {
                LineHeight::RelativeToFont(line) => font * line,
                LineHeight::Px(line) => line,
            };
            (
                Val::Px(side),
                Val::Px((side * 0.2).round()),
                Val::Px(((line - side) / 2.0).max(0.0).round()),
            )
        }
        _ => (
            Val::Em(SIDE),
            Val::Em(SIDE * 0.2),
            match theme.line_height {
                LineHeight::RelativeToFont(line) => Val::Em(((line - SIDE) / 2.0).max(0.0)),
                // A pixel line height with a relative font: approximate.
                LineHeight::Px(_) => Val::Em(0.25),
            },
        ),
    };
    margin.top = top;
    let mut checkbox = row.spawn((
        TaskCheckbox,
        theme.body(1.0),
        Node {
            width: side,
            height: side,
            flex_shrink: 0.0,
            margin,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(radius),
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
            Quote,
            theme.body(1.0),
            Node {
                flex_direction: FlexDirection::Row,
                border: UiRect::left(Val::Px(3.0)),
                padding: UiRect::left(Val::Em(0.6)),
                margin: UiRect::bottom(BLOCK_GAP),
                ..default()
            },
            BorderColor::all(theme.colors.blockquote_border),
        ))
        .with_children(|q| {
            q.spawn((
                theme.body(1.0),
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    ..default()
                },
            ))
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
        theme.body(1.0),
        Node {
            height: Val::Px(1.0),
            width: Val::Percent(100.0),
            margin: UiRect::vertical(BLOCK_GAP),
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
    let border = theme.colors.code_border;
    parent
        .spawn((
            Table { columns },
            theme.body(1.0),
            Node {
                display: Display::Grid,
                grid_template_columns: vec![RepeatedGridTrack::auto(
                    u16::try_from(columns).unwrap_or(u16::MAX),
                )],
                align_self: AlignSelf::Start,
                // Wider than its parent, cells wrap instead.
                max_width: Val::Percent(100.0),
                margin: UiRect::bottom(BLOCK_GAP),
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
                        theme.body(1.0),
                        Node {
                            justify_content: justify,
                            padding: UiRect::axes(Val::Em(0.6), Val::Em(0.3)),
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
                        cell.spawn(text_node(
                            theme,
                            Text::default(),
                            theme.face(InlineStyle::default(), header, 1.0),
                        ))
                        .with_children(|text| {
                            for inline in inlines {
                                spawn_inline_span(text, inline, theme, 1.0, header);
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
    let italic = InlineStyle {
        italic: true,
        ..default()
    };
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
            text_node(
                theme,
                Text::new(alt.clone()),
                theme.face(italic, false, 1.0),
            ),
            Node {
                margin: UiRect::bottom(BLOCK_GAP),
                ..default()
            },
        ));
        // A linked image (a README badge) keeps its link.
        if let Some(href) = href {
            block.insert(LinkTarget(href.clone()));
        }
    }
}

/// Spawns one inline run as `TextSpan`s; `scale` is the enclosing text's
/// size as a multiple of the body size.
fn spawn_inline_span(
    parent: &mut ChildSpawnerCommands<'_>,
    inline: &Inline,
    theme: &MarkdownTheme<'_>,
    scale: f32,
    heading: bool,
) {
    let text = TextColor(theme.colors.text);
    match inline {
        Inline::Text { text: run, style } => {
            let mut span = parent.spawn((
                TextSpan::new(run.clone()),
                theme.face(*style, heading, scale),
                text,
            ));
            if style.strike {
                span.insert(Strikethrough);
            }
        }
        Inline::Code(code) => {
            parent.spawn((
                TextSpan::new(code.clone()),
                theme.mono(scale * INLINE_CODE_SCALE),
                text,
                TextBackgroundColor(theme.colors.inline_code_bg),
            ));
        }
        Inline::Link { href, children } => {
            for child in children {
                spawn_link_child(parent, child, theme, scale, heading, href);
            }
        }
        Inline::Image { alt, .. } => {
            // Among text an image is its alt text, in italics.
            let italic = InlineStyle {
                italic: true,
                ..default()
            };
            parent.spawn((
                TextSpan::new(alt.clone()),
                theme.face(italic, heading, scale),
                text,
            ));
        }
        Inline::SoftBreak => {
            parent.spawn((TextSpan::new(" "), theme.body(scale), text));
        }
        Inline::HardBreak => {
            parent.spawn((TextSpan::new("\n"), theme.body(scale), text));
        }
    }
}

fn spawn_link_child(
    parent: &mut ChildSpawnerCommands<'_>,
    inline: &Inline,
    theme: &MarkdownTheme<'_>,
    scale: f32,
    heading: bool,
    href: &str,
) {
    let link = (
        TextColor(theme.colors.link),
        LinkTarget(href.to_string()),
        Underline,
    );
    match inline {
        Inline::Text { text, style } => {
            let mut span = parent.spawn((
                TextSpan::new(text.clone()),
                theme.face(*style, heading, scale),
                link,
            ));
            if style.strike {
                span.insert(Strikethrough);
            }
        }
        Inline::Code(code) => {
            parent.spawn((
                TextSpan::new(code.clone()),
                theme.mono(scale * INLINE_CODE_SCALE),
                link,
                TextBackgroundColor(theme.colors.inline_code_bg),
            ));
        }
        Inline::Link { .. } => {
            // Nested links are non-standard; ignored.
        }
        Inline::Image { alt, .. } => {
            parent.spawn((
                TextSpan::new(alt.clone()),
                theme.face(InlineStyle::default(), heading, scale),
                link,
            ));
        }
        Inline::SoftBreak | Inline::HardBreak => {
            spawn_inline_span(parent, inline, theme, scale, heading);
        }
    }
}
