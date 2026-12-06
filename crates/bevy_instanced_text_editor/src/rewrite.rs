//! Per-selection rewrite of typed commands: auto-indent, auto-close,
//! overtype, auto-surround, close-brace dedent and the smart backspaces.
//!
//! [`rewrite`] is a pure function of one command, one selection and the
//! text. The apply loop calls it for every selection before applying the
//! command, so each caret gets the rewrite its own surroundings call for.

use std::ops::Range;

use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text::Selection;
use ropey::Rope;

use crate::text_state::IndentConfig;

/// When an opening bracket or quote also gets its closing partner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum AutoClose {
    #[default]
    Never,
    /// Only when the caret is followed by whitespace or the end of the text.
    BeforeWhitespace,
    Always,
}

/// When typing a closing char steps over the same char instead of inserting
/// it, and when backspace between a pair deletes both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum PairAction {
    #[default]
    Never,
    /// Only between a matching opener and closer (`(|)`).
    BetweenPair,
    Always,
}

/// What Enter copies onto the new line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum AutoIndentMode {
    #[default]
    None,
    /// The current line's leading whitespace.
    Keep,
    /// As `Keep`, plus one level after an opening bracket; a closing bracket
    /// typed on a whitespace-only line removes one level.
    Brackets,
}

/// Typing aids applied by the editor's apply loop. All off by default, so a
/// plain [`TextEditor`](crate::TextEditor) types exactly what is pressed.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct AutoEdits {
    /// Bracket pairs, opener first.
    pub pairs: Vec<(char, char)>,
    /// Quote chars; each closes itself.
    pub quotes: Vec<char>,
    pub close_brackets: AutoClose,
    pub close_quotes: AutoClose,
    pub overtype: PairAction,
    pub delete_pairs: PairAction,
    /// Typing an opening bracket over a selection wraps it.
    pub surround_brackets: bool,
    /// Typing a quote over a selection wraps it.
    pub surround_quotes: bool,
    pub indent: AutoIndentMode,
}

impl Default for AutoEdits {
    fn default() -> Self {
        Self {
            pairs: vec![('(', ')'), ('[', ']'), ('{', '}')],
            quotes: vec!['"', '\'', '`'],
            close_brackets: AutoClose::Never,
            close_quotes: AutoClose::Never,
            overtype: PairAction::Never,
            delete_pairs: PairAction::Never,
            surround_brackets: false,
            surround_quotes: false,
            indent: AutoIndentMode::None,
        }
    }
}

impl AutoEdits {
    fn closer_of(&self, open: char) -> Option<char> {
        self.pairs
            .iter()
            .find(|(o, _)| *o == open)
            .map(|(_, c)| *c)
            .or_else(|| self.quotes.contains(&open).then_some(open))
    }

    fn is_closer(&self, c: char) -> bool {
        self.pairs.iter().any(|(_, close)| *close == c) || self.quotes.contains(&c)
    }

    fn is_pair(&self, open: char, close: char) -> bool {
        self.pairs.contains(&(open, close)) || (open == close && self.quotes.contains(&open))
    }
}

/// What to do for one selection.
#[derive(Clone, Debug, PartialEq)]
pub enum Rewrite {
    /// Apply this command through upstream's `apply_text_edit`.
    Edit(TextEdit),
    /// Replace `range` with `text`, then select `selection` (offsets in the
    /// text after the replacement).
    Replace {
        range: Range<usize>,
        text: String,
        selection: Range<usize>,
    },
    /// Leave the text alone and move the selection.
    Select(Range<usize>),
}

/// Rewrite `edit` for `selection`. Commands without a rule pass through as
/// [`Rewrite::Edit`].
pub fn rewrite(
    edit: &TextEdit,
    selection: &Selection,
    rope: &Rope,
    auto: &AutoEdits,
    indent: &IndentConfig,
) -> Rewrite {
    let len = rope.len_chars();
    let (start, end) = selection.range();
    let (start, end) = (start.0.min(len), end.0.min(len));
    let head = selection.head_offset().0.min(len);
    match edit {
        TextEdit::Insert(text) => {
            if text.as_str() == "\n" && auto.indent != AutoIndentMode::None {
                let indent = newline_indent(rope, start, auto.indent, indent);
                return Rewrite::Edit(TextEdit::Insert(format!("\n{indent}").into()));
            }
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => typed_char(c, start, end, rope, auto, indent)
                    .unwrap_or_else(|| Rewrite::Edit(edit.clone())),
                _ => Rewrite::Edit(edit.clone()),
            }
        }
        TextEdit::Backspace if start == end => {
            backspace(head, rope, auto, indent).unwrap_or_else(|| Rewrite::Edit(edit.clone()))
        }
        _ => Rewrite::Edit(edit.clone()),
    }
}

fn typed_char(
    c: char,
    start: usize,
    end: usize,
    rope: &Rope,
    auto: &AutoEdits,
    indent: &IndentConfig,
) -> Option<Rewrite> {
    let len = rope.len_chars();
    let s = c.to_string();
    if start == end {
        if let Some(width) = close_brace_dedent(c, rope, start, auto, indent) {
            let from = start - width;
            return Some(Rewrite::Replace {
                range: from..start,
                text: s,
                selection: from + 1..from + 1,
            });
        }
        if auto.is_closer(c) && start < len && rope.char(start) == c {
            let step_over = match auto.overtype {
                PairAction::Never => false,
                PairAction::Always => true,
                PairAction::BetweenPair => {
                    start > 0 && auto.is_pair(rope.char(start - 1), rope.char(start))
                }
            };
            if step_over {
                return Some(Rewrite::Select(start + 1..start + 1));
            }
        }
    }
    let closer = auto.closer_of(c)?;
    let is_quote = auto.quotes.contains(&c);
    if start < end {
        let surround = if is_quote {
            auto.surround_quotes
        } else {
            auto.surround_brackets
        };
        if surround {
            let inner = rope.slice(start..end).to_string();
            return Some(Rewrite::Replace {
                range: start..end,
                text: format!("{c}{inner}{closer}"),
                selection: start + 1..end + 1,
            });
        }
    }
    let mode = if is_quote {
        auto.close_quotes
    } else {
        auto.close_brackets
    };
    let allowed = match mode {
        AutoClose::Never => false,
        AutoClose::Always => true,
        AutoClose::BeforeWhitespace => end >= len || rope.char(end).is_whitespace(),
    };
    // A quote right after a word char is an apostrophe (`don't`), not an opener.
    let apostrophe = c == '\'' && start > 0 && rope.char(start - 1).is_alphanumeric();
    if !allowed || apostrophe {
        return None;
    }
    Some(Rewrite::Replace {
        range: start..end,
        text: format!("{c}{closer}"),
        selection: start + 1..start + 1,
    })
}

fn backspace(pos: usize, rope: &Rope, auto: &AutoEdits, indent: &IndentConfig) -> Option<Rewrite> {
    if pos == 0 {
        return None;
    }
    let line = rope.char_to_line(pos);
    let line_start = rope.line_to_char(line);
    let col = pos - line_start;
    let delete = |from: usize, to: usize| Rewrite::Replace {
        range: from..to,
        text: String::new(),
        selection: from..from,
    };

    if indent.sticky_tab_stops && indent.tab_width > 0 && col >= indent.tab_width {
        let all_spaces = rope.slice(line_start..pos).chars().all(|c| c == ' ');
        if all_spaces {
            let stop = ((col - 1) / indent.tab_width) * indent.tab_width;
            return Some(delete(line_start + stop, pos));
        }
    }
    if indent.trim_whitespace_on_delete && col > 1 {
        let is_ws = |c: char| c == ' ' || c == '\t';
        let before: Vec<char> = rope.slice(line_start..pos).chars().collect();
        let run = before.iter().rev().take_while(|c| is_ws(**c)).count();
        if run > 1 {
            return Some(delete(pos - run, pos));
        }
    }
    if pos < rope.len_chars() && auto.is_pair(rope.char(pos - 1), rope.char(pos)) {
        let between = match auto.delete_pairs {
            PairAction::Never => false,
            PairAction::Always | PairAction::BetweenPair => true,
        };
        if between {
            return Some(delete(pos - 1, pos + 1));
        }
    }
    None
}

/// The indent that follows the `\n` of an Enter at `pos`.
pub fn newline_indent(
    rope: &Rope,
    pos: usize,
    mode: AutoIndentMode,
    indent: &IndentConfig,
) -> String {
    let pos = pos.min(rope.len_chars());
    let line = rope.char_to_line(pos);
    let prefix: String = rope.slice(rope.line_to_char(line)..pos).to_string();
    let mut out: String = prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    if mode == AutoIndentMode::Brackets
        && prefix
            .chars()
            .rev()
            .find(|c| !c.is_whitespace())
            .is_some_and(|c| matches!(c, '{' | '(' | '['))
    {
        out.push_str(&indent_unit(indent));
    }
    out
}

/// One level of indentation.
pub fn indent_unit(indent: &IndentConfig) -> String {
    if indent.use_spaces {
        " ".repeat(indent.tab_width)
    } else {
        "\t".to_owned()
    }
}

/// Leading whitespace chars to remove before typing closing bracket `c` at
/// `pos`, when the line is whitespace-only up to the caret.
fn close_brace_dedent(
    c: char,
    rope: &Rope,
    pos: usize,
    auto: &AutoEdits,
    indent: &IndentConfig,
) -> Option<usize> {
    if !matches!(c, '}' | ')' | ']') || auto.indent != AutoIndentMode::Brackets {
        return None;
    }
    let line_start = rope.line_to_char(rope.char_to_line(pos));
    let prefix: String = rope.slice(line_start..pos).chars().collect();
    let all_ws = prefix.chars().all(|ch| ch == ' ' || ch == '\t');
    // One indent unit, and only when the indentation ends with one.
    let unit = indent_unit(indent);
    (all_ws && !unit.is_empty() && prefix.ends_with(&unit)).then(|| unit.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> AutoEdits {
        AutoEdits {
            close_brackets: AutoClose::Always,
            close_quotes: AutoClose::Always,
            overtype: PairAction::BetweenPair,
            delete_pairs: PairAction::BetweenPair,
            surround_brackets: true,
            surround_quotes: true,
            indent: AutoIndentMode::Brackets,
            ..default()
        }
    }

    fn insert(c: &str) -> TextEdit {
        TextEdit::Insert(c.into())
    }

    fn run(edit: TextEdit, text: &str, sel: Selection) -> Rewrite {
        rewrite(
            &edit,
            &sel,
            &Rope::from_str(text),
            &code(),
            &IndentConfig::default(),
        )
    }

    #[test]
    fn plain_editor_types_what_is_pressed() {
        let r = rewrite(
            &insert("("),
            &Selection::cursor(0),
            &Rope::from_str(""),
            &AutoEdits::default(),
            &IndentConfig::default(),
        );
        assert_eq!(r, Rewrite::Edit(insert("(")));
    }

    #[test]
    fn opener_gets_its_closer() {
        assert_eq!(
            run(insert("("), "x", Selection::cursor(1)),
            Rewrite::Replace {
                range: 1..1,
                text: "()".into(),
                selection: 2..2
            }
        );
    }

    #[test]
    fn apostrophe_after_a_word_is_not_closed() {
        assert_eq!(
            run(insert("'"), "don", Selection::cursor(3)),
            Rewrite::Edit(insert("'"))
        );
    }

    #[test]
    fn closer_steps_over_its_auto_inserted_twin() {
        assert_eq!(
            run(insert(")"), "()", Selection::cursor(1)),
            Rewrite::Select(2..2)
        );
    }

    #[test]
    fn opener_over_a_selection_surrounds_it() {
        assert_eq!(
            run(insert("("), "foo", Selection::new(3, 0)),
            Rewrite::Replace {
                range: 0..3,
                text: "(foo)".into(),
                selection: 1..4
            }
        );
    }

    #[test]
    fn enter_keeps_indent_and_adds_a_level_after_a_brace() {
        assert_eq!(
            run(insert("\n"), "    if x {", Selection::cursor(10)),
            Rewrite::Edit(insert("\n        "))
        );
    }

    #[test]
    fn closing_brace_on_a_blank_line_dedents() {
        assert_eq!(
            run(insert("}"), "        ", Selection::cursor(8)),
            Rewrite::Replace {
                range: 4..8,
                text: "}".into(),
                selection: 5..5
            }
        );
    }

    #[test]
    fn closing_brace_dedents_one_tab_with_tab_indentation() {
        let tabs = IndentConfig {
            use_spaces: false,
            ..default()
        };
        let dedent = |line: &str| {
            let len = line.chars().count();
            rewrite(
                &insert("}"),
                &Selection::cursor(len),
                &Rope::from_str(line),
                &code(),
                &tabs,
            )
        };
        assert_eq!(
            dedent("\t"),
            Rewrite::Replace {
                range: 0..1,
                text: "}".into(),
                selection: 1..1
            }
        );
        assert_eq!(
            dedent("\t\t\t"),
            Rewrite::Replace {
                range: 2..3,
                text: "}".into(),
                selection: 3..3
            }
        );
    }

    #[test]
    fn backspace_between_a_pair_deletes_both() {
        assert_eq!(
            run(TextEdit::Backspace, "()", Selection::cursor(1)),
            Rewrite::Replace {
                range: 0..2,
                text: String::new(),
                selection: 0..0
            }
        );
    }
}
