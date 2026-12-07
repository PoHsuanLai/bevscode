//! CommonMark → typed block tree.
//!
//! Wraps `pulldown-cmark` so the rest of the crate works against a tree
//! of [`Block`] / [`Inline`] values it owns, not borrowed parser events.
//!
//! Supported: headings, paragraphs, code blocks, lists (ordered from any
//! start, GFM task lists), blockquote, hr, GFM tables, emphasis
//! (bold/italic/strikethrough), inline code, links, images, hard/soft breaks. Footnotes,
//! HTML and math collapse to plain text or are dropped.

use bevy::reflect::Reflect;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Reflect)]
pub enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    CodeBlock {
        lang: Option<String>,
        text: String,
    },
    List {
        /// The first item's number for an ordered list, `None` for a
        /// bulleted one.
        start: Option<u64>,
        items: Vec<ListEntry>,
    },
    Blockquote(Vec<Block>),
    Rule,
    /// A GFM table: a header row and body rows of cells, each cell's
    /// inlines; `alignments` has one entry per column.
    Table {
        alignments: Vec<ColumnAlignment>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
}

/// One item of a [`Block::List`].
#[derive(Debug, Clone, Default, PartialEq, Reflect)]
pub struct ListEntry {
    /// `Some` for a GFM task-list item (`- [x] done`): whether it is ticked.
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

/// How a [`Block::Table`] column's cells are aligned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub enum ColumnAlignment {
    #[default]
    None,
    Left,
    Center,
    Right,
}

impl From<Alignment> for ColumnAlignment {
    fn from(alignment: Alignment) -> Self {
        match alignment {
            Alignment::None => Self::None,
            Alignment::Left => Self::Left,
            Alignment::Center => Self::Center,
            Alignment::Right => Self::Right,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Reflect)]
pub enum Inline {
    Text {
        text: String,
        style: InlineStyle,
    },
    Code(String),
    Link {
        href: String,
        children: Vec<Inline>,
    },
    /// `![alt](src "title")`. A paragraph of only images is drawn as image
    /// blocks; an image among text is drawn as its alt text.
    Image {
        src: String,
        title: String,
        alt: String,
    },
    SoftBreak,
    HardBreak,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

/// Parse a CommonMark string into a sequence of top-level blocks.
pub fn parse(source: &str) -> Vec<Block> {
    let mut walker = Walker::default();
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    for event in Parser::new_ext(source, options) {
        walker.feed(event);
    }
    walker.finish()
}

/// Recursive-descent state machine driven by pulldown-cmark events.
/// Block/inline stacks track nesting; pushed on `Start`, popped on `End`.
#[derive(Default)]
struct Walker {
    blocks: Vec<Block>,
    block_stack: Vec<BlockFrame>,
    inline_stack: Vec<InlineFrame>,
    style: InlineStyle,
    code_buf: Option<CodeBuf>,
    /// The last block pushed is a paragraph opened for stray inlines (a
    /// tight list item has no paragraph tags), still taking more.
    implicit_paragraph: bool,
}

enum BlockFrame {
    List {
        start: Option<u64>,
        items: Vec<ListEntry>,
    },
    Item(ListEntry),
    Table {
        alignments: Vec<ColumnAlignment>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
        in_head: bool,
    },
    Blockquote {
        children: Vec<Block>,
    },
}

enum InlineFrame {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        inlines: Vec<Inline>,
    },
    Link {
        href: String,
        children: Vec<Inline>,
    },
    Image {
        src: String,
        title: String,
        alt: String,
    },
    Cell(Vec<Inline>),
}

struct CodeBuf {
    lang: Option<String>,
    text: String,
}

impl Walker {
    fn feed(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(end) => self.end(end),
            Event::Text(s) => {
                if let Some(code) = self.code_buf.as_mut() {
                    code.text.push_str(&s);
                } else if let Some(InlineFrame::Image { alt, .. }) = self.inline_stack.last_mut() {
                    alt.push_str(&s);
                } else {
                    self.push_inline(Inline::Text {
                        text: s.into_string(),
                        style: self.style,
                    });
                }
            }
            Event::Code(s) => self.push_inline(Inline::Code(s.into_string())),
            Event::SoftBreak => self.push_inline(Inline::SoftBreak),
            Event::HardBreak => self.push_inline(Inline::HardBreak),
            Event::Rule => self.push_block(Block::Rule),
            Event::Html(_) | Event::InlineHtml(_) => {}
            Event::FootnoteReference(_) => {}
            Event::TaskListMarker(checked) => {
                if let Some(BlockFrame::Item(entry)) = self.block_stack.last_mut() {
                    entry.checked = Some(checked);
                }
            }
            Event::InlineMath(s) | Event::DisplayMath(s) => {
                self.push_inline(Inline::Code(s.into_string()))
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => self.inline_stack.push(InlineFrame::Paragraph(Vec::new())),
            Tag::Heading { level, .. } => self.inline_stack.push(InlineFrame::Heading {
                level: heading_to_u8(level),
                inlines: Vec::new(),
            }),
            Tag::BlockQuote(_) => self.block_stack.push(BlockFrame::Blockquote {
                children: Vec::new(),
            }),
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(s) => {
                        let s = s.into_string();
                        if s.is_empty() {
                            None
                        } else {
                            Some(s)
                        }
                    }
                    CodeBlockKind::Indented => None,
                };
                self.code_buf = Some(CodeBuf {
                    lang,
                    text: String::new(),
                });
            }
            Tag::List(start) => self.block_stack.push(BlockFrame::List {
                start,
                items: Vec::new(),
            }),
            Tag::Item => self
                .block_stack
                .push(BlockFrame::Item(ListEntry::default())),
            Tag::Emphasis => self.style.italic = true,
            Tag::Strong => self.style.bold = true,
            Tag::Strikethrough => self.style.strike = true,
            Tag::Link { dest_url, .. } => self.inline_stack.push(InlineFrame::Link {
                href: dest_url.into_string(),
                children: Vec::new(),
            }),
            Tag::Image {
                dest_url, title, ..
            } => self.inline_stack.push(InlineFrame::Image {
                src: dest_url.into_string(),
                title: title.into_string(),
                alt: String::new(),
            }),
            Tag::Table(alignments) => self.block_stack.push(BlockFrame::Table {
                alignments: alignments.into_iter().map(Into::into).collect(),
                head: Vec::new(),
                rows: Vec::new(),
                in_head: false,
            }),
            Tag::TableHead => {
                if let Some(BlockFrame::Table { in_head, .. }) = self.block_stack.last_mut() {
                    *in_head = true;
                }
            }
            Tag::TableRow => {
                if let Some(BlockFrame::Table { rows, .. }) = self.block_stack.last_mut() {
                    rows.push(Vec::new());
                }
            }
            Tag::TableCell => self.inline_stack.push(InlineFrame::Cell(Vec::new())),
            Tag::FootnoteDefinition(_) => {}
            Tag::HtmlBlock => {}
            Tag::DefinitionList | Tag::DefinitionListTitle | Tag::DefinitionListDefinition => {}
            Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Paragraph => {
                if let Some(InlineFrame::Paragraph(inlines)) = self.inline_stack.pop() {
                    self.push_block(Block::Paragraph(inlines));
                }
            }
            TagEnd::Heading(_) => {
                if let Some(InlineFrame::Heading { level, inlines }) = self.inline_stack.pop() {
                    self.push_block(Block::Heading { level, inlines });
                }
            }
            TagEnd::BlockQuote(_) => {
                if let Some(BlockFrame::Blockquote { children }) = self.block_stack.pop() {
                    self.push_block(Block::Blockquote(children));
                }
            }
            TagEnd::CodeBlock => {
                if let Some(CodeBuf { lang, mut text }) = self.code_buf.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    self.push_block(Block::CodeBlock { lang, text });
                }
            }
            TagEnd::List(_) => {
                if let Some(BlockFrame::List { start, items }) = self.block_stack.pop() {
                    self.push_block(Block::List { start, items });
                }
            }
            TagEnd::Item => {
                if let Some(BlockFrame::Item(entry)) = self.block_stack.pop() {
                    if let Some(BlockFrame::List { items, .. }) = self.block_stack.last_mut() {
                        items.push(entry);
                    }
                }
            }
            TagEnd::Image => {
                if let Some(InlineFrame::Image { src, title, alt }) = self.inline_stack.pop() {
                    self.push_inline(Inline::Image { src, title, alt });
                }
            }
            TagEnd::TableHead => {
                if let Some(BlockFrame::Table { in_head, .. }) = self.block_stack.last_mut() {
                    *in_head = false;
                }
            }
            TagEnd::TableCell => {
                let Some(InlineFrame::Cell(cell)) = self.inline_stack.pop() else {
                    return;
                };
                if let Some(BlockFrame::Table {
                    head,
                    rows,
                    in_head,
                    ..
                }) = self.block_stack.last_mut()
                {
                    if *in_head {
                        head.push(cell);
                    } else if let Some(row) = rows.last_mut() {
                        row.push(cell);
                    }
                }
            }
            TagEnd::Table => {
                if let Some(BlockFrame::Table {
                    alignments,
                    head,
                    rows,
                    ..
                }) = self.block_stack.pop()
                {
                    self.push_block(Block::Table {
                        alignments,
                        head,
                        rows,
                    });
                }
            }
            TagEnd::Emphasis => self.style.italic = false,
            TagEnd::Strong => self.style.bold = false,
            TagEnd::Strikethrough => self.style.strike = false,
            TagEnd::Link => {
                if let Some(InlineFrame::Link { href, children }) = self.inline_stack.pop() {
                    self.push_inline(Inline::Link { href, children });
                }
            }
            _ => {}
        }
    }

    fn push_inline(&mut self, inline: Inline) {
        match self.inline_stack.last_mut() {
            Some(InlineFrame::Paragraph(v))
            | Some(InlineFrame::Heading { inlines: v, .. })
            | Some(InlineFrame::Link { children: v, .. })
            | Some(InlineFrame::Cell(v)) => v.push(inline),
            Some(InlineFrame::Image { alt, .. }) => match inline {
                // Markup inside alt text (`![a *b*](x)`) keeps its text.
                Inline::Text { text, .. } | Inline::Code(text) => alt.push_str(&text),
                Inline::SoftBreak | Inline::HardBreak => alt.push(' '),
                _ => {}
            },
            None => {
                // Stray inlines outside any paragraph (a tight list item's
                // text) gather into one paragraph until another block.
                if self.implicit_paragraph {
                    if let Some(Block::Paragraph(inlines)) =
                        self.container().and_then(|c| c.last_mut())
                    {
                        inlines.push(inline);
                        return;
                    }
                }
                self.push_block(Block::Paragraph(vec![inline]));
                self.implicit_paragraph = true;
            }
        }
    }

    /// The blocks the next block goes into, if it is kept.
    fn container(&mut self) -> Option<&mut Vec<Block>> {
        match self.block_stack.last_mut() {
            Some(BlockFrame::Item(ListEntry { blocks, .. }))
            | Some(BlockFrame::Blockquote { children: blocks }) => Some(blocks),
            Some(BlockFrame::List { .. }) | Some(BlockFrame::Table { .. }) => None,
            None => Some(&mut self.blocks),
        }
    }

    fn push_block(&mut self, block: Block) {
        self.implicit_paragraph = false;
        match self.block_stack.last_mut() {
            Some(BlockFrame::Item(ListEntry {
                blocks: children, ..
            }))
            | Some(BlockFrame::Blockquote { children }) => children.push(block),
            Some(BlockFrame::List { .. }) | Some(BlockFrame::Table { .. }) => {
                // A bare block directly inside a list (not in an item) —
                // shouldn't happen with well-formed CommonMark; drop it.
            }
            None => self.blocks.push(block),
        }
    }

    fn finish(self) -> Vec<Block> {
        self.blocks
    }
}

fn heading_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: &str) -> Inline {
        Inline::Text {
            text: s.into(),
            style: InlineStyle::default(),
        }
    }

    fn styled(s: &str, style: InlineStyle) -> Inline {
        Inline::Text {
            text: s.into(),
            style,
        }
    }

    #[test]
    fn parses_bold_italic_code() {
        let blocks = parse("**bold** *em* `code`");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!()
        };
        assert!(inlines.contains(&styled(
            "bold",
            InlineStyle {
                bold: true,
                ..default_style()
            }
        )));
        assert!(inlines.contains(&styled(
            "em",
            InlineStyle {
                italic: true,
                ..default_style()
            }
        )));
        assert!(inlines.contains(&Inline::Code("code".into())));
        // The spaces between runs may be merged with adjacent text or
        // emitted as standalone " " runs — what matters is the styled
        // payloads are distinct.
    }

    #[test]
    fn parses_combined_bold_italic() {
        let blocks = parse("***both***");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!()
        };
        assert!(inlines
            .iter()
            .any(|i| matches!(i, Inline::Text { text, style } if text == "both" && style.bold && style.italic)));
    }

    #[test]
    fn parses_strikethrough() {
        let blocks = parse("~~gone~~");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!()
        };
        assert_eq!(
            inlines,
            &vec![styled(
                "gone",
                InlineStyle {
                    strike: true,
                    ..default_style()
                }
            )]
        );
    }

    #[test]
    fn parses_fenced_code_block_with_lang() {
        let blocks = parse("```rust\nfn x() {}\n```");
        assert_eq!(blocks.len(), 1);
        match &blocks[0] {
            Block::CodeBlock { lang, text } => {
                assert_eq!(lang.as_deref(), Some("rust"));
                assert_eq!(text, "fn x() {}");
            }
            other => panic!("expected CodeBlock, got {other:?}"),
        }
    }

    #[test]
    fn parses_nested_list_and_blockquote() {
        let src = "- outer\n  - inner\n\n> quoted";
        let blocks = parse(src);
        assert_eq!(blocks.len(), 2);
        match &blocks[0] {
            Block::List { start: None, items } => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].checked, None);
                assert!(matches!(items[0].blocks.last(), Some(Block::List { .. })));
            }
            other => panic!("expected List, got {other:?}"),
        }
        match &blocks[1] {
            Block::Blockquote(children) => assert_eq!(children.len(), 1),
            other => panic!("expected Blockquote, got {other:?}"),
        }
    }

    #[test]
    fn parses_hard_and_soft_break() {
        let blocks = parse("a  \nb\nc");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!()
        };
        assert!(inlines.contains(&Inline::HardBreak));
        assert!(inlines.contains(&Inline::SoftBreak));
    }

    #[test]
    fn parses_link() {
        let blocks = parse("[bevy](https://bevyengine.org)");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!()
        };
        match &inlines[0] {
            Inline::Link { href, children } => {
                assert_eq!(href, "https://bevyengine.org");
                assert_eq!(children, &vec![plain("bevy")]);
            }
            other => panic!("expected Link, got {other:?}"),
        }
    }

    #[test]
    fn parses_hr() {
        let blocks = parse("a\n\n---\n\nb");
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule)));
    }

    #[test]
    fn an_ordered_list_keeps_its_start() {
        let blocks = parse("3. c\n4. d");
        assert!(matches!(&blocks[0], Block::List { start: Some(3), items } if items.len() == 2));
    }

    #[test]
    fn parses_task_list_items() {
        let blocks = parse("- [x] done\n- [ ] todo\n- plain");
        let Block::List { items, .. } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        let checked: Vec<_> = items.iter().map(|i| i.checked).collect();
        assert_eq!(checked, [Some(true), Some(false), None]);
    }

    #[test]
    fn parses_a_table() {
        let blocks = parse("| a | *b* |\n|:-|-:|\n| 1 | 2 |\n| 3 | `4` |");
        let Block::Table {
            alignments,
            head,
            rows,
        } = &blocks[0]
        else {
            panic!("{blocks:?}")
        };
        assert_eq!(alignments, &[ColumnAlignment::Left, ColumnAlignment::Right]);
        assert_eq!(head.len(), 2);
        assert_eq!(head[0], vec![plain("a")]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1], vec![Inline::Code("4".into())]);
    }

    #[test]
    fn parses_an_image_with_its_alt_text() {
        let blocks = parse("![a *cat*](cat.png \"Cat\")");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(
            inlines,
            &vec![Inline::Image {
                src: "cat.png".into(),
                title: "Cat".into(),
                alt: "a cat".into(),
            }]
        );
    }

    #[test]
    fn a_tight_list_items_inlines_stay_one_paragraph() {
        let blocks = parse("- see ![logo](logo.png) **here**\n- next");
        let Block::List { items, .. } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(items[0].blocks.len(), 1, "{:?}", items[0].blocks);
        let Block::Paragraph(inlines) = &items[0].blocks[0] else {
            panic!("{:?}", items[0].blocks)
        };
        assert!(inlines.len() >= 3, "{inlines:?}");
        assert_eq!(items[1].blocks.len(), 1);
    }

    #[test]
    fn a_tight_item_with_a_nested_list_starts_a_new_paragraph_after_it() {
        let blocks = parse("- a\n  - b\n- c");
        let Block::List { items, .. } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert!(matches!(
            items[0].blocks.as_slice(),
            [Block::Paragraph(_), Block::List { .. }]
        ));
    }

    #[test]
    fn breaks_in_alt_text_become_spaces() {
        let blocks = parse("![first\nsecond](x.png)");
        let Block::Paragraph(inlines) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert!(matches!(&inlines[0], Inline::Image { alt, .. } if alt == "first second"));
    }

    fn default_style() -> InlineStyle {
        InlineStyle::default()
    }
}
