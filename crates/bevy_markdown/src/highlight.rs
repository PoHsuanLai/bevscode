//! Syntax highlighting for fenced code blocks.
//!
//! A [`CodeHighlighter`] names the tokens of a block (`keyword`, `string`,
//! `function`, ...); the view's [`CodeColors`] turns names into colours. The
//! highlighter is per view ([`MarkdownHighlighter`]); with the `syntect`
//! feature the default is a shared `SyntectHighlighter`, otherwise blocks
//! stay plain until the host plugs one in (a tree-sitter one built from its
//! editor's grammars, say).
//!
//! Highlighting runs off the main thread: a block whose result isn't cached
//! is drawn plain, highlighted on the `AsyncComputeTaskPool`, then
//! recoloured. Results are cached per highlighter, so rebuilding a view (a
//! theme change, a streamed reply re-inserted every frame) recolours at once.
//! Each highlighter runs one task per distinct block, and at most
//! [`MAX_IN_FLIGHT`] at a time: a block whose text changes every frame (the
//! last block of a streamed reply) waits for a free slot instead of queueing
//! a task per frame, and is highlighted once it settles. Without a task pool
//! (no `TaskPoolPlugin`), blocks are highlighted on the main thread.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::tasks::AsyncComputeTaskPool;

/// One highlighted token of a code block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSpan {
    /// Byte range into the block's text.
    pub range: Range<usize>,
    /// What the token is, as a tree-sitter style capture name (`keyword`,
    /// `string`, `function.method`, ...); [`CodeColors`] maps it to a
    /// colour by its first segment.
    pub token: Arc<str>,
}

/// Names the tokens of a fenced code block.
pub trait CodeHighlighter: Send + Sync + 'static {
    /// Tokens of `code`, sorted by start, not overlapping. `lang` is the
    /// fence's info string (`rust`, `py`, ...), if any. Bytes outside every
    /// span keep the text colour.
    fn highlight(&self, lang: Option<&str>, code: &str) -> Vec<CodeSpan>;
}

/// Leaves every block plain.
pub struct NoHighlight;

impl CodeHighlighter for NoHighlight {
    fn highlight(&self, _lang: Option<&str>, _code: &str) -> Vec<CodeSpan> {
        Vec::new()
    }
}

/// Cached results per generation; see [`ResultCache`].
const CACHE_GENERATION: usize = 256;

/// Highlight tasks one highlighter runs at once.
pub const MAX_IN_FLIGHT: usize = 4;

/// A block's identity: a hash of its language and text.
fn block_key(lang: Option<&str>, code: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (lang, code).hash(&mut hasher);
    hasher.finish()
}

struct CachedBlock {
    lang: Option<Box<str>>,
    code: Box<str>,
    spans: Arc<[CodeSpan]>,
}

impl CachedBlock {
    fn is(&self, lang: Option<&str>, code: &str) -> bool {
        self.lang.as_deref() == lang && &*self.code == code
    }
}

/// Results by block, in two generations: when the current one fills it
/// becomes the previous one, and a hit there moves back. Blocks in use
/// stay; ones not seen for a generation are dropped.
#[derive(Default)]
struct ResultCache {
    current: HashMap<u64, CachedBlock>,
    previous: HashMap<u64, CachedBlock>,
    /// Blocks whose task is running.
    in_flight: HashSet<u64>,
}

impl ResultCache {
    fn get(&mut self, key: u64, lang: Option<&str>, code: &str) -> Option<Arc<[CodeSpan]>> {
        if let Some(block) = self.current.get(&key).filter(|b| b.is(lang, code)) {
            return Some(block.spans.clone());
        }
        let block = self.previous.remove(&key).filter(|b| b.is(lang, code))?;
        let spans = block.spans.clone();
        self.insert(key, block);
        Some(spans)
    }

    fn insert(&mut self, key: u64, block: CachedBlock) {
        if self.current.len() >= CACHE_GENERATION {
            self.previous = std::mem::take(&mut self.current);
        }
        self.current.insert(key, block);
    }
}

/// A view's code highlighter, with its cache of results. Clones share both.
#[derive(Component, Clone)]
pub struct MarkdownHighlighter {
    highlighter: Arc<dyn CodeHighlighter>,
    cache: Arc<Mutex<ResultCache>>,
}

impl MarkdownHighlighter {
    pub fn new(highlighter: impl CodeHighlighter) -> Self {
        Self::from_arc(Arc::new(highlighter))
    }

    pub fn from_arc(highlighter: Arc<dyn CodeHighlighter>) -> Self {
        Self {
            highlighter,
            cache: Default::default(),
        }
    }

    /// The cached tokens of `code`, if it was highlighted before.
    pub(crate) fn cached(&self, lang: Option<&str>, code: &str) -> Option<Arc<[CodeSpan]>> {
        self.cache
            .lock()
            .ok()?
            .get(block_key(lang, code), lang, code)
    }

    /// Highlights `code` and caches the result.
    fn highlight(&self, lang: Option<&str>, code: &str) -> Arc<[CodeSpan]> {
        let spans: Arc<[CodeSpan]> = self.highlighter.highlight(lang, code).into();
        if let Ok(mut cache) = self.cache.lock() {
            let key = block_key(lang, code);
            cache.in_flight.remove(&key);
            cache.insert(
                key,
                CachedBlock {
                    lang: lang.map(Into::into),
                    code: code.into(),
                    spans: spans.clone(),
                },
            );
        }
        spans
    }

    /// Makes sure `code` is being highlighted: starts a task unless one is
    /// running for it or [`MAX_IN_FLIGHT`] are. Without a task pool,
    /// highlights it now. Returns whether it is under way (or done).
    fn start(&self, lang: Option<&str>, code: &str) -> bool {
        let Some(pool) = AsyncComputeTaskPool::try_get() else {
            self.highlight(lang, code);
            return true;
        };
        let key = block_key(lang, code);
        {
            let Ok(mut cache) = self.cache.lock() else {
                return false;
            };
            if cache.in_flight.contains(&key) {
                return true;
            }
            if cache.in_flight.len() >= MAX_IN_FLIGHT {
                return false;
            }
            cache.in_flight.insert(key);
        }
        let (this, lang, code) = (self.clone(), lang.map(str::to_owned), code.to_owned());
        // Detached: it fills the cache, which the block polls, so it still
        // pays off if the block is rebuilt (or despawned) meanwhile.
        pool.spawn(async move {
            this.highlight(lang.as_deref(), &code);
        })
        .detach();
        true
    }
}

impl Default for MarkdownHighlighter {
    /// The shared `SyntectHighlighter` with the `syntect` feature,
    /// [`NoHighlight`] without. Its syntaxes load on first use, inside a
    /// highlight task.
    fn default() -> Self {
        #[cfg(feature = "syntect")]
        {
            use std::sync::OnceLock;
            // One syntax set and one cache for every view that keeps the
            // default.
            static SHARED: OnceLock<MarkdownHighlighter> = OnceLock::new();
            SHARED
                .get_or_init(|| Self::new(crate::syntect::SyntectHighlighter::default()))
                .clone()
        }
        #[cfg(not(feature = "syntect"))]
        Self::new(NoHighlight)
    }
}

/// Colours of code tokens by name: the first segment of a [`CodeSpan`]'s
/// token picks the field (`function.method` is a `function`).
///
/// Optional on a view: without one, [`CodeColors::dark`] or
/// [`CodeColors::light`] applies, picked by the view's `TextColor`
/// ([`CodeColors::for_text`]). `Default` is the dark preset.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct CodeColors {
    pub keyword: Color,
    pub function: Color,
    pub type_name: Color,
    pub variable: Color,
    pub constant: Color,
    pub string: Color,
    pub comment: Color,
    pub operator: Color,
    pub punctuation: Color,
    pub property: Color,
    pub constructor: Color,
    pub label: Color,
    pub escape: Color,
    pub embedded: Color,
}

impl Default for CodeColors {
    fn default() -> Self {
        Self::dark()
    }
}

impl CodeColors {
    /// For light text on a dark background.
    pub fn dark() -> Self {
        Self {
            keyword: Color::srgb(0.78, 0.55, 0.92),
            function: Color::srgb(0.40, 0.70, 1.00),
            type_name: Color::srgb(0.90, 0.78, 0.46),
            variable: Color::srgb(0.90, 0.90, 0.92),
            constant: Color::srgb(0.95, 0.62, 0.50),
            string: Color::srgb(0.62, 0.85, 0.55),
            comment: Color::srgb(0.45, 0.50, 0.58),
            operator: Color::srgb(0.85, 0.55, 0.62),
            punctuation: Color::srgb(0.70, 0.72, 0.78),
            property: Color::srgb(0.55, 0.82, 0.85),
            constructor: Color::srgb(0.90, 0.78, 0.46),
            label: Color::srgb(0.95, 0.62, 0.50),
            escape: Color::srgb(0.95, 0.62, 0.50),
            embedded: Color::srgb(0.85, 0.55, 0.62),
        }
    }

    /// For dark text on a light background.
    pub fn light() -> Self {
        let keyword = Color::srgb(0.0, 0.0, 1.0);
        let type_name = Color::srgb(0.149, 0.498, 0.600);
        let variable = Color::srgb(0.0, 0.063, 0.502);
        let plain = Color::srgb(0.2, 0.2, 0.2);
        Self {
            keyword,
            function: Color::srgb(0.475, 0.369, 0.149),
            type_name,
            variable,
            constant: Color::srgb(0.035, 0.525, 0.345),
            string: Color::srgb(0.639, 0.082, 0.082),
            comment: Color::srgb(0.0, 0.502, 0.0),
            operator: plain,
            punctuation: plain,
            property: variable,
            constructor: type_name,
            label: keyword,
            escape: Color::srgb(0.933, 0.0, 0.0),
            embedded: Color::srgb(0.686, 0.0, 0.859),
        }
    }

    /// The preset for `text`: [`Self::dark`] for light text, [`Self::light`]
    /// for dark.
    pub fn for_text(text: Color) -> Self {
        if crate::theme::is_light_text(text) {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// The colour for a token name, or `None` to keep the text colour.
    pub fn color_for(&self, token: &str) -> Option<Color> {
        let base = token.split('.').next().unwrap_or(token);
        let color = match base {
            "keyword" | "conditional" | "repeat" | "exception" => self.keyword,
            "function" | "method" => self.function,
            "type" | "class" | "interface" | "struct" | "enum" | "namespace" | "module" => {
                self.type_name
            }
            "variable" | "parameter" | "field" => self.variable,
            "constant" | "boolean" | "number" | "float" => self.constant,
            "string" | "character" => self.string,
            "comment" | "note" | "warning" | "danger" => self.comment,
            "operator" => self.operator,
            "punctuation" | "delimiter" | "bracket" | "special" => self.punctuation,
            "property" | "attribute" | "tag" | "decorator" => self.property,
            "constructor" => self.constructor,
            "label" => self.label,
            "escape" => self.escape,
            "embedded" | "include" | "preproc" => self.embedded,
            _ => return None,
        };
        Some(color)
    }
}

/// How a code block's text is drawn: what [`code_spans`] needs.
#[derive(Clone)]
pub(crate) struct CodeStyle {
    pub font: TextFont,
    pub text: Color,
    pub colors: CodeColors,
}

/// The `TextSpan` bundles drawing `code` with `spans` (plain where none).
pub(crate) fn code_spans(
    code: &str,
    spans: &[CodeSpan],
    style: &CodeStyle,
) -> Vec<(TextSpan, TextFont, TextColor)> {
    let mut out = Vec::new();
    let mut push = |text: &str, color: Color| {
        if !text.is_empty() {
            out.push((TextSpan::new(text), style.font.clone(), TextColor(color)));
        }
    };
    let mut cursor = 0;
    for span in spans {
        let start = span.range.start.min(code.len()).max(cursor);
        let end = span.range.end.min(code.len()).max(start);
        if start == end || !code.is_char_boundary(start) || !code.is_char_boundary(end) {
            continue;
        }
        push(&code[cursor..start], style.text);
        let color = style.colors.color_for(&span.token).unwrap_or(style.text);
        push(&code[start..end], color);
        cursor = end;
    }
    push(&code[cursor..], style.text);
    if out.is_empty() {
        // An empty block keeps one span, as any other text block does.
        out.push((
            TextSpan::default(),
            style.font.clone(),
            TextColor(style.text),
        ));
    }
    out
}

/// On a code block's `Text` drawn plain: highlight it, then recolour.
#[derive(Component)]
pub(crate) struct PendingHighlight {
    pub lang: Option<String>,
    pub code: String,
    pub highlighter: MarkdownHighlighter,
    pub style: CodeStyle,
}

/// Starts (or waits for) each pending block's highlight, and recolours the
/// blocks whose result is in.
pub(crate) fn highlight_pending(
    pending: Query<(Entity, &PendingHighlight)>,
    mut commands: Commands,
) {
    for (entity, block) in &pending {
        let lang = block.lang.as_deref();
        let spans = match block.highlighter.cached(lang, &block.code) {
            Some(spans) => spans,
            None => {
                if !block.highlighter.start(lang, &block.code) {
                    continue;
                }
                // Done already when there is no task pool.
                let Some(spans) = block.highlighter.cached(lang, &block.code) else {
                    continue;
                };
                spans
            }
        };
        let bundles = code_spans(&block.code, &spans, &block.style);
        // Skipped if the block was despawned (its view rebuilt) meanwhile.
        commands.entity(entity).queue_silenced(
            move |mut text: bevy::ecs::world::EntityWorldMut| {
                text.remove::<PendingHighlight>()
                    .despawn_related::<Children>()
                    .with_children(|t| {
                        for bundle in bundles {
                            t.spawn(bundle);
                        }
                    });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fn;

    impl CodeHighlighter for Fn {
        fn highlight(&self, _lang: Option<&str>, code: &str) -> Vec<CodeSpan> {
            code.find("fn")
                .map(|i| CodeSpan {
                    range: i..i + 2,
                    token: "keyword".into(),
                })
                .into_iter()
                .collect()
        }
    }

    // A unit test, not in the harness: this binary never sets up the task
    // pools (they are process globals), so the fallback is what runs.
    #[test]
    fn without_a_task_pool_blocks_are_highlighted_on_the_main_thread() {
        assert!(AsyncComputeTaskPool::try_get().is_none());
        let mut app = App::new();
        app.add_plugins(crate::BevyMarkdownPlugin);
        let view = app
            .world_mut()
            .spawn((
                crate::MarkdownSource::from("```rs\nfn f() {}\n```\n\nNo code."),
                MarkdownHighlighter::new(Fn),
            ))
            .id();
        app.update();
        app.update();
        let keyword = CodeColors::default().keyword;
        let world = app.world_mut();
        let mut found = false;
        let mut stack = vec![view];
        while let Some(e) = stack.pop() {
            let e = world.entity(e);
            if let (Some(span), Some(color)) = (e.get::<TextSpan>(), e.get::<TextColor>()) {
                found |= span.0 == "fn" && color.0 == keyword;
            }
            stack.extend(e.get::<Children>().into_iter().flatten());
        }
        assert!(found);
    }

    #[test]
    fn the_cache_keeps_blocks_in_use_across_generations() {
        let hl = MarkdownHighlighter::new(Fn);
        hl.highlight(Some("rs"), "fn kept() {}");
        for i in 0..CACHE_GENERATION * 3 {
            hl.highlight(None, &format!("block {i}"));
            assert!(
                hl.cached(Some("rs"), "fn kept() {}").is_some(),
                "lost at {i}"
            );
        }
        assert!(hl.cached(None, "block 0").is_none());
        assert!(hl.cached(Some("py"), "fn kept() {}").is_none());
    }

    #[test]
    fn an_empty_block_keeps_one_span() {
        let style = CodeStyle {
            font: TextFont::default(),
            text: Color::WHITE,
            colors: CodeColors::default(),
        };
        assert_eq!(code_spans("", &[], &style).len(), 1);
    }
}
