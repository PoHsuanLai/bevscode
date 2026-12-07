//! A [`CodeHighlighter`] on [syntect](https://crates.io/crates/syntect):
//! Sublime Text / TextMate grammars run by a pure-Rust regex engine, so no
//! C toolchain is needed and it builds for `wasm32`.
//!
//! syntect names tokens with TextMate scopes (`keyword.control.rust`,
//! `entity.name.function`); [`SyntectHighlighter`] maps them onto the
//! capture-style names [`CodeColors`](crate::CodeColors) understands
//! (`keyword`, `function`, ...), so one colour map serves every highlighter.

use std::sync::{Arc, OnceLock};

use syntect::easy::ScopeRangeIterator;
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::highlight::{CodeHighlighter, CodeSpan};

/// Highlights with a syntect [`SyntaxSet`]: syntect's bundled syntaxes by
/// default, or your own (`SyntaxSet` can load `.sublime-syntax` files).
pub struct SyntectHighlighter {
    syntaxes: OnceLock<SyntaxSet>,
}

impl SyntectHighlighter {
    pub fn new(syntaxes: SyntaxSet) -> Self {
        Self {
            syntaxes: OnceLock::from(syntaxes),
        }
    }

    fn syntaxes(&self) -> &SyntaxSet {
        self.syntaxes.get_or_init(SyntaxSet::load_defaults_newlines)
    }
}

impl Default for SyntectHighlighter {
    /// syntect's bundled syntaxes, loaded on the first highlight (inside a
    /// highlight task, so off the main thread).
    fn default() -> Self {
        Self {
            syntaxes: OnceLock::new(),
        }
    }
}

impl CodeHighlighter for SyntectHighlighter {
    fn highlight(&self, lang: Option<&str>, code: &str) -> Vec<CodeSpan> {
        // The info string's first word: "rust,ignore" and "py title" count.
        let Some(token) = lang
            .and_then(|l| l.split([',', ' ']).next())
            .filter(|l| !l.is_empty())
        else {
            return Vec::new();
        };
        let syntaxes = self.syntaxes();
        let Some(syntax) = syntaxes.find_syntax_by_token(token) else {
            return Vec::new();
        };

        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let mut spans: Vec<CodeSpan> = Vec::new();
        let mut line_start = 0;
        for line in LinesWithEndings::from(code) {
            let Ok(ops) = state.parse_line(line, syntaxes) else {
                break;
            };
            for (range, op) in ScopeRangeIterator::new(&ops, line) {
                if stack.apply(op).is_err() {
                    return spans;
                }
                if range.is_empty() {
                    continue;
                }
                let Some(name) = token_name(&stack) else {
                    continue;
                };
                let range = line_start + range.start..line_start + range.end;
                match spans.last_mut() {
                    Some(last) if last.range.end == range.start && *last.token == *name => {
                        last.range.end = range.end;
                    }
                    _ => spans.push(CodeSpan {
                        range,
                        token: Arc::from(name),
                    }),
                }
            }
            line_start += line.len();
        }
        spans
    }
}

/// TextMate scope prefixes and the capture-style name each maps to, most
/// specific first.
const SCOPE_NAMES: &[(&str, &str)] = &[
    ("comment", "comment"),
    ("constant.character.escape", "escape"),
    ("string", "string"),
    ("constant.numeric", "number"),
    ("constant.language", "boolean"),
    ("constant", "constant"),
    ("support.constant", "constant"),
    ("keyword.operator", "operator"),
    ("keyword", "keyword"),
    ("storage", "keyword"),
    ("entity.name.function", "function"),
    ("support.function", "function"),
    ("variable.function", "function"),
    ("entity.name.namespace", "namespace"),
    ("entity.name.module", "module"),
    ("entity.name.tag", "tag"),
    ("entity.name.label", "label"),
    ("entity.name", "type"),
    ("entity.other.inherited-class", "type"),
    ("entity.other.attribute-name", "attribute"),
    ("support.type", "type"),
    ("support.class", "type"),
    ("variable.parameter", "parameter"),
    ("variable.other.member", "property"),
    ("variable.other.property", "property"),
    ("variable", "variable"),
    ("support.variable", "variable"),
    ("punctuation", "punctuation"),
];

/// The name of the innermost scope on `stack` that maps to one, except
/// that delimiters (`punctuation.definition.comment`, a string's quotes)
/// take the comment or string they open or close.
fn token_name(stack: &ScopeStack) -> Option<&'static str> {
    let mut names = stack.as_slice().iter().rev().filter_map(|scope| {
        let scope = scope.build_string();
        SCOPE_NAMES.iter().find_map(|(prefix, name)| {
            let matches = scope == *prefix
                || (scope.starts_with(prefix) && scope.as_bytes().get(prefix.len()) == Some(&b'.'));
            matches.then_some(*name)
        })
    });
    let innermost = names.next()?;
    if innermost == "punctuation" {
        if let Some(outer) = names.find(|n| matches!(*n, "comment" | "string")) {
            return Some(outer);
        }
    }
    Some(innermost)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(lang: &str, code: &str) -> Vec<(String, String)> {
        SyntectHighlighter::default()
            .highlight(Some(lang), code)
            .into_iter()
            .map(|s| (code[s.range].to_string(), s.token.to_string()))
            .collect()
    }

    #[test]
    fn rust_keywords_strings_and_comments_are_named() {
        let found = tokens("rust", "fn main() { let s = \"hi\"; } // done\n");
        let has =
            |text: &str, token: &str| found.iter().any(|(t, n)| t.contains(text) && n == token);
        assert!(has("fn", "keyword"), "{found:?}");
        assert!(has("let", "keyword"), "{found:?}");
        assert!(has("hi", "string"), "{found:?}");
        assert!(has("done", "comment"), "{found:?}");
        assert!(has("main", "function"), "{found:?}");
        // Delimiters take their comment's or string's colour.
        assert!(has("//", "comment"), "{found:?}");
        assert!(has("\"", "string"), "{found:?}");
        assert!(
            !found
                .iter()
                .any(|(t, n)| (t.contains("//") || t.contains('"')) && n == "punctuation"),
            "{found:?}"
        );
    }

    #[test]
    fn the_info_strings_first_word_picks_the_syntax() {
        assert!(!tokens("rust,ignore", "fn f() {}\n").is_empty());
        assert!(!tokens("py title", "def f(): pass\n").is_empty());
    }

    #[test]
    fn an_unknown_language_is_left_plain() {
        assert!(tokens("no-such-language", "fn f() {}\n").is_empty());
    }

    #[test]
    fn spans_are_sorted_and_disjoint_byte_ranges() {
        let code = "let x = 1; // ü\nlet y = \"ä\";\n";
        let spans = SyntectHighlighter::default().highlight(Some("rs"), code);
        for pair in spans.windows(2) {
            assert!(pair[0].range.end <= pair[1].range.start);
        }
        for span in &spans {
            assert!(code.is_char_boundary(span.range.start));
            assert!(code.is_char_boundary(span.range.end));
        }
    }
}
