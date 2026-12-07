//! Syntax highlighting for fenced code blocks.
//!
//! A [`CodeHighlighter`] names the tokens of a block (`keyword`, `string`,
//! `function`, ...); the view's [`CodeColors`] turns names into colours. The
//! highlighter is per view ([`MarkdownHighlighter`]); with the `syntect`
//! feature the default is a shared [`SyntectHighlighter`], otherwise blocks
//! stay plain until the host plugs one in (a tree-sitter one built from its
//! editor's grammars, say).
//!
//! Highlighting runs off the main thread: a block whose result isn't cached
//! is drawn plain, highlighted on the `AsyncComputeTaskPool`, then
//! recoloured. Results are cached per highlighter, so rebuilding a view (a
//! theme change, a streamed reply re-inserted every frame) recolours at once.
//!
//! [`SyntectHighlighter`]: crate::syntect::SyntectHighlighter

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};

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

type CacheKey = (Option<String>, String);

/// Cached results above this many blocks are dropped and found again.
const CACHE_LIMIT: usize = 512;

/// A view's code highlighter, with its cache of results. Clones share both.
#[derive(Component, Clone)]
pub struct MarkdownHighlighter {
    highlighter: Arc<dyn CodeHighlighter>,
    cache: Arc<Mutex<HashMap<CacheKey, Arc<[CodeSpan]>>>>,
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
        let cache = self.cache.lock().ok()?;
        cache
            .get(&(lang.map(str::to_owned), code.to_owned()))
            .cloned()
    }

    /// Highlights `code` and caches the result.
    fn highlight(&self, lang: Option<&str>, code: &str) -> Arc<[CodeSpan]> {
        let spans: Arc<[CodeSpan]> = self.highlighter.highlight(lang, code).into();
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE_LIMIT {
                cache.clear();
            }
            cache.insert((lang.map(str::to_owned), code.to_owned()), spans.clone());
        }
        spans
    }
}

impl Default for MarkdownHighlighter {
    /// The shared [`SyntectHighlighter`](crate::syntect::SyntectHighlighter)
    /// with the `syntect` feature, [`NoHighlight`] without.
    fn default() -> Self {
        #[cfg(feature = "syntect")]
        {
            use std::sync::OnceLock;
            // One syntax set and one cache for every view that keeps the
            // default: loading the syntaxes isn't free.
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
}

impl CodeColors {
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
    out
}

/// On a code block's `Text` drawn plain: highlight it off the main thread,
/// then recolour.
#[derive(Component)]
pub(crate) struct PendingHighlight {
    pub lang: Option<String>,
    pub code: String,
    pub highlighter: MarkdownHighlighter,
    pub style: CodeStyle,
    pub task: Option<Task<Arc<[CodeSpan]>>>,
}

impl Drop for PendingHighlight {
    /// A block despawned mid-highlight (its view rebuilt) lets its task
    /// finish: the result lands in the cache, so the rebuilt block, or the
    /// next one, is coloured at once.
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.detach();
        }
    }
}

/// Starts each pending block's highlight task.
pub(crate) fn start_highlights(mut pending: Query<&mut PendingHighlight, Added<PendingHighlight>>) {
    let pool = AsyncComputeTaskPool::get();
    for mut block in &mut pending {
        let (lang, code, highlighter) = (
            block.lang.clone(),
            block.code.clone(),
            block.highlighter.clone(),
        );
        block.task = Some(pool.spawn(async move { highlighter.highlight(lang.as_deref(), &code) }));
    }
}

/// Recolours each block whose highlight finished.
pub(crate) fn finish_highlights(
    mut pending: Query<(Entity, &mut PendingHighlight)>,
    mut commands: Commands,
) {
    for (entity, mut block) in &mut pending {
        let Some(task) = block.task.as_mut() else {
            continue;
        };
        let Some(spans) = block_on(future::poll_once(task)) else {
            continue;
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
