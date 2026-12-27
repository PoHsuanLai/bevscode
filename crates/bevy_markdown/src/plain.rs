//! A document as plain text, for copying: Bevy's `Text`, which a view is
//! made of, has no selection.

use crate::parse::{Block, Inline, ListEntry};

/// `blocks` as they read, without markup: code verbatim, list items with
/// their marker, quotes behind `> `, a table's cells separated by tabs, an
/// image's alt text and a link's text. Blocks are a blank line apart.
pub fn plain_text(blocks: &[Block]) -> String {
    join(blocks, false)
}

/// Blocks a blank line apart, but in a list `item` a nested list follows on
/// the next line. Blocks that read as nothing (a rule) leave no gap.
fn join(blocks: &[Block], item: bool) -> String {
    let mut joined = String::new();
    for child in blocks {
        let text = block(child);
        if text.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            let nested = item && matches!(child, Block::List { .. });
            joined.push_str(if nested { "\n" } else { "\n\n" });
        }
        joined.push_str(&text);
    }
    joined
}

fn block(block: &Block) -> String {
    match block {
        Block::Heading { inlines: text, .. } | Block::Paragraph(text) => inlines(text),
        Block::CodeBlock { text, .. } => text.trim_end_matches('\n').to_owned(),
        Block::List { start, items } => {
            let items: Vec<String> = items
                .iter()
                .enumerate()
                .map(|(i, item)| list_item(*start, i, item))
                .collect();
            items.join("\n")
        }
        Block::Blockquote(children) => prefix_lines(&join(children, false), "> ", "> "),
        Block::Rule => String::new(),
        Block::Table { head, rows, .. } => {
            let rows: Vec<String> = std::iter::once(head)
                .chain(rows)
                .map(|row| {
                    let cells: Vec<String> = row.iter().map(|cell| inlines(cell)).collect();
                    cells.join("\t")
                })
                .collect();
            rows.join("\n")
        }
    }
}

fn list_item(start: Option<u64>, index: usize, item: &ListEntry) -> String {
    let marker = match (item.checked, start) {
        (Some(true), _) => "[x] ".to_owned(),
        (Some(false), _) => "[ ] ".to_owned(),
        (None, Some(first)) => format!("{}. ", first.saturating_add(index as u64)),
        (None, None) => "- ".to_owned(),
    };
    let indent = " ".repeat(marker.len());
    prefix_lines(&join(&item.blocks, true), &marker, &indent)
}

/// `text` with `first` before its first line and `rest` before the others;
/// no spaces are left at a line's end.
fn prefix_lines(text: &str, first: &str, rest: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .enumerate()
        .map(|(i, line)| {
            let prefix = if i == 0 { first } else { rest };
            if line.is_empty() {
                prefix.trim_end().to_owned()
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect();
    lines.join("\n")
}

fn inlines(inlines_: &[Inline]) -> String {
    inlines_
        .iter()
        .map(|inline| match inline {
            Inline::Text { text, .. } | Inline::Code(text) => text.clone(),
            Inline::Link { children, .. } => inlines(children),
            Inline::Image { alt, .. } => alt.clone(),
            Inline::SoftBreak => " ".to_owned(),
            Inline::HardBreak => "\n".to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::MarkdownDocument;

    fn plain(source: &str) -> String {
        MarkdownDocument::parse(source).plain_text()
    }

    #[test]
    fn a_hover_reads_as_its_code_and_prose() {
        assert_eq!(
            plain("```rust\nfn f() {\n    g()\n}\n```\n\n---\n\nCalls **`g`**, see\n[g](x.html)."),
            "fn f() {\n    g()\n}\n\nCalls g, see g."
        );
    }

    #[test]
    fn lists_keep_their_markers_and_nesting() {
        assert_eq!(
            plain("3. c\n4. d\n   - e\n\n- [x] done\n- [ ] todo"),
            "3. c\n4. d\n   - e\n\n[x] done\n[ ] todo"
        );
    }

    #[test]
    fn an_items_paragraphs_stay_apart() {
        assert_eq!(plain("- a\n\n  b\n  - c"), "- a\n\n  b\n  - c");
    }

    #[test]
    fn quotes_tables_images_and_breaks() {
        assert_eq!(plain("> a\n>\n> b"), "> a\n>\n> b");
        assert_eq!(plain("| a | *b* |\n|-|-|\n| 1 | `2` |"), "a\tb\n1\t2");
        assert_eq!(plain("# T\n\n![a cat](c.png)  \nx"), "T\n\na cat\nx");
        assert_eq!(plain(""), "");
    }
}
