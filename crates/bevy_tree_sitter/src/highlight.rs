//! Highlight types and query execution.

use crate::ts;
use crate::ts::{Query, QueryCursor, Tree};
use ropey::Rope;
use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;
use streaming_iterator::StreamingIterator;

/// One contiguous run of text sharing a single capture name (`keyword`,
/// `string`, `function.method`, ...), whoever found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightRange {
    pub byte_range: Range<usize>,
    pub capture_name: Arc<str>,
}

/// Highlights a provider found for an entity's text, as capture names over
/// byte ranges: a host lexer, a language server's semantic tokens, or
/// anything else that classifies text. Sorted by start, not overlapping.
///
/// A consumer maps capture names to colours with the same map it uses for
/// tree-sitter's captures; where an entity also has a [`crate::SyntaxTree`],
/// these are laid over its highlights ([`overlay_highlights`]).
#[derive(bevy_ecs::component::Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HighlightSpans(pub Vec<HighlightRange>);

impl HighlightSpans {
    /// The spans that overlap `byte_range`, clipped to it.
    pub fn within(&self, byte_range: Range<usize>) -> Vec<HighlightRange> {
        let first = self
            .0
            .partition_point(|h| h.byte_range.end <= byte_range.start);
        self.0[first..]
            .iter()
            .take_while(|h| h.byte_range.start < byte_range.end)
            .map(|h| HighlightRange {
                byte_range: h.byte_range.start.max(byte_range.start)
                    ..h.byte_range.end.min(byte_range.end),
                capture_name: h.capture_name.clone(),
            })
            .filter(|h| !h.byte_range.is_empty())
            .collect()
    }
}

/// `ranges` (sorted by start, possibly nested, like tree-sitter's captures)
/// made non-overlapping the way a renderer walking them in order reads
/// them: an earlier (outer) range keeps its text; a later one keeps only
/// what's past it.
fn outer_first(ranges: &[HighlightRange]) -> Vec<HighlightRange> {
    let mut out: Vec<HighlightRange> = Vec::with_capacity(ranges.len());
    let mut covered = 0;
    for h in ranges {
        let start = h.byte_range.start.max(covered);
        if start < h.byte_range.end {
            out.push(HighlightRange {
                byte_range: start..h.byte_range.end,
                capture_name: h.capture_name.clone(),
            });
            covered = h.byte_range.end;
        }
    }
    out
}

/// `top` laid over `base`: where a `top` range covers text, its capture
/// wins; `base` keeps the rest. Both sorted by start; `base` may nest
/// (tree-sitter's captures do: an outer capture keeps its text, as when
/// they're drawn alone), `top` doesn't. The result is sorted and not
/// overlapping.
pub fn overlay_highlights(base: &[HighlightRange], top: &[HighlightRange]) -> Vec<HighlightRange> {
    if top.is_empty() {
        return base.to_vec();
    }
    let base = outer_first(base);
    let mut out = Vec::with_capacity(base.len() + top.len());
    let mut t = 0;
    for b in &base {
        let mut start = b.byte_range.start;
        // Skip the top ranges that end before this base range.
        while t < top.len() && top[t].byte_range.end <= start {
            t += 1;
        }
        let mut i = t;
        while start < b.byte_range.end {
            match top.get(i).filter(|h| h.byte_range.start < b.byte_range.end) {
                Some(h) => {
                    if h.byte_range.start > start {
                        out.push(HighlightRange {
                            byte_range: start..h.byte_range.start,
                            capture_name: b.capture_name.clone(),
                        });
                    }
                    start = start.max(h.byte_range.end);
                    i += 1;
                }
                None => {
                    out.push(HighlightRange {
                        byte_range: start..b.byte_range.end,
                        capture_name: b.capture_name.clone(),
                    });
                    start = b.byte_range.end;
                }
            }
        }
    }
    out.extend(top.iter().cloned());
    out.sort_by_key(|h| h.byte_range.start);
    out
}

pub(crate) struct RopeProvider<'a>(pub(crate) &'a Rope);

pub(crate) struct RopeChunks<'a> {
    pub(crate) chunks: ropey::iter::Chunks<'a>,
}

impl<'a> ts::TextProvider<&'a [u8]> for RopeProvider<'a> {
    type I = RopeChunks<'a>;

    fn text(&mut self, node: ts::Node) -> Self::I {
        let byte_range = node.byte_range();
        let start_char = self.0.byte_to_char(byte_range.start);
        let end_char = self.0.byte_to_char(byte_range.end.min(self.0.len_bytes()));
        RopeChunks {
            chunks: self.0.slice(start_char..end_char).chunks(),
        }
    }
}

impl<'a> Iterator for RopeChunks<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<Self::Item> {
        self.chunks.next().map(|s| s.as_bytes())
    }
}

/// A capture of [`highlight_ranges`]; of those with the same `range` the one
/// with the highest `wins` is kept: its rank and depth ([`capture_rank`]),
/// then its pattern's place in the query.
struct Found {
    range: Range<usize>,
    wins: (u8, usize, usize),
    capture_name: Arc<str>,
}

/// How much capture `name` says about its text, for the patterns that
/// capture the same: grammars don't agree on whether the general rule or the
/// exception comes first, so the order in the query can't decide alone.
///
/// "Any identifier is a variable" and "any field is a property" say least. A
/// constructor (a capitalized name) says more than the call it is in, and a
/// longer name (`string.special.key`) more than a shorter one. A rule for
/// names that aren't local (`unproven`) says nothing here: locals aren't
/// tracked.
fn capture_rank(name: &str, unproven: bool) -> (u8, usize) {
    let rank = match name {
        _ if unproven => 0,
        "variable" | "property" => 1,
        _ if name.starts_with("function") => 2,
        _ => 3,
    };
    (rank, name.matches('.').count())
}

/// Whether `pattern` holds only for names that aren't local
/// (`#is-not? local`), which the query cursor doesn't check.
fn asks_for_locals(query: &Query, pattern: usize) -> bool {
    query
        .property_predicates(pattern)
        .iter()
        .any(|(property, positive)| !positive && &*property.key == "local")
}

/// The captures of `query` over `byte_range`, clipped to it, sorted by start.
/// Outer captures come before the ones nested in them. Where several
/// patterns capture the same text the most telling name wins (see
/// [`capture_rank`]), then the pattern later in the query.
pub fn highlight_ranges(
    tree: &Tree,
    rope: &Rope,
    query: &Query,
    capture_names: &[Arc<str>],
    query_cursor: &mut QueryCursor,
    byte_range: Range<usize>,
) -> Vec<HighlightRange> {
    let end_byte = byte_range.end;

    query_cursor.set_byte_range(byte_range.clone());
    // Cap in-flight match states to prevent O(n²) blowup on deeply-nested
    // patterns (long initializer lists, macro expansions). Dropped matches
    // lose their highlight color for that frame only.
    query_cursor.set_match_limit(64);

    let mut captures = query_cursor.captures(query, tree.root_node(), RopeProvider(rope));

    let mut found: Vec<Found> = Vec::new();

    while let Some((match_ref, capture_index)) = captures.next() {
        let capture = &match_ref.captures[*capture_index];
        let Some(name) = capture_names.get(capture.index as usize) else {
            continue;
        };
        let pattern = match_ref.pattern_index;
        let (rank, depth) = capture_rank(name, asks_for_locals(query, pattern));
        found.push(Found {
            range: capture.node.byte_range(),
            wins: (rank, depth, pattern),
            capture_name: Arc::clone(name),
        });
    }

    found.sort_by_key(|f| (f.range.start, Reverse(f.range.end), Reverse(f.wins)));
    found.dedup_by(|next, kept| next.range == kept.range);
    found
        .into_iter()
        .map(|f| HighlightRange {
            byte_range: f.range.start.max(byte_range.start)..f.range.end.min(end_byte),
            capture_name: f.capture_name,
        })
        .filter(|h| !h.byte_range.is_empty())
        .collect()
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    fn h(range: Range<usize>, name: &str) -> HighlightRange {
        HighlightRange {
            byte_range: range,
            capture_name: name.into(),
        }
    }

    #[test]
    fn the_top_wins_where_it_covers_and_the_base_keeps_the_rest() {
        let base = [h(0..10, "string"), h(12..15, "keyword")];
        let top = [h(3..5, "escape"), h(9..13, "variable")];
        assert_eq!(
            overlay_highlights(&base, &top),
            [
                h(0..3, "string"),
                h(3..5, "escape"),
                h(5..9, "string"),
                h(9..13, "variable"),
                h(13..15, "keyword"),
            ]
        );
    }

    #[test]
    fn a_nested_base_reads_outer_first() {
        let base = [h(0..10, "string"), h(2..4, "escape")];
        let top = [h(8..12, "variable")];
        assert_eq!(
            overlay_highlights(&base, &top),
            [h(0..8, "string"), h(8..12, "variable")]
        );
    }

    /// What `query` makes of `word`, wherever it is in `text`.
    #[cfg(feature = "lang-rust")]
    fn captures_of(language: ts::Language, query: &str, text: &str, word: &str) -> Vec<String> {
        let query = Query::new(&language, query).unwrap();
        let names: Vec<Arc<str>> = query.capture_names().iter().map(|n| (*n).into()).collect();
        let mut parser = ts::Parser::new();
        parser.set_language(&language).unwrap();
        highlight_ranges(
            &parser.parse(text, None).unwrap(),
            &Rope::from_str(text),
            &query,
            &names,
            &mut QueryCursor::new(),
            0..text.len(),
        )
        .iter()
        .filter(|r| &text[r.byte_range.clone()] == word)
        .map(|r| r.capture_name.to_string())
        .collect()
    }

    /// A name has one capture, the telling one, whether the grammar's query
    /// has its catch-all rules first (Rust, Python's variables) or last (Go,
    /// Python's attributes).
    #[test]
    #[cfg(feature = "lang-rust")]
    fn a_catch_all_rule_loses_wherever_it_is() {
        use crate::grammars::rust;
        let rust =
            |text, word| captures_of(rust::language().into(), rust::HIGHLIGHTS_QUERY, text, word);
        let text = "fn f() { a.len(); a.field; Some(1); }";
        assert_eq!(rust(text, "len"), ["function.method"]);
        assert_eq!(rust(text, "field"), ["property"]);
        assert_eq!(rust(text, "Some"), ["constructor"]);
        #[cfg(feature = "lang-go")]
        {
            use crate::grammars::go;
            let go =
                |text, word| captures_of(go::language().into(), go::HIGHLIGHTS_QUERY, text, word);
            let text = "package p\nfunc run() { fmt.Println(x.field) }\n";
            assert_eq!(go(text, "run"), ["function"]);
            assert_eq!(go(text, "Println"), ["function.method"]);
            assert_eq!(go(text, "field"), ["property"]);
            assert_eq!(go(text, "x"), ["variable"]);
        }
        #[cfg(feature = "lang-python")]
        {
            use crate::grammars::python;
            let python = |text, word| {
                captures_of(
                    python::language().into(),
                    python::HIGHLIGHTS_QUERY,
                    text,
                    word,
                )
            };
            let text = "def run(): a.go(b.field, Point())\n";
            assert_eq!(python(text, "run"), ["function"]);
            assert_eq!(python(text, "go"), ["function.method"]);
            assert_eq!(python(text, "field"), ["property"]);
            assert_eq!(python(text, "Point"), ["constructor"]);
        }
        #[cfg(feature = "lang-ruby")]
        {
            use crate::grammars::ruby;
            let query: &str = ruby::HIGHLIGHTS_QUERY;
            let ruby = |text, word| captures_of(ruby::language().into(), query, text, word);
            assert_eq!(ruby("count = 1\n", "count"), ["variable"]);
            assert_eq!(ruby("def run\nend\n", "run"), ["function.method"]);
        }
        #[cfg(feature = "lang-json")]
        {
            use crate::grammars::json;
            let json = |text, word| {
                captures_of(json::language().into(), json::HIGHLIGHTS_QUERY, text, word)
            };
            assert_eq!(json(r#"{"a": "b"}"#, "\"a\""), ["string.special.key"]);
        }
    }

    #[test]
    fn spans_within_a_window_are_clipped_to_it() {
        let spans = HighlightSpans(vec![h(0..4, "a"), h(6..12, "b"), h(20..22, "c")]);
        assert_eq!(spans.within(2..8), [h(2..4, "a"), h(6..8, "b")]);
        assert!(spans.within(12..20).is_empty());
    }
}
