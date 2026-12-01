//! Completion popup state, fuzzy filtering, word completion fallback, and resolve state.

use crate::settings::WordsCompletionMode;
use bevy::prelude::*;
use bevy_lsp::{CharOffset, LspRequestId};
use lsp_types::*;
use std::collections::{HashMap, VecDeque};

pub const COMPLETION_MAX_VISIBLE_DEFAULT: usize = 10;

/// Maximum number of remembered recently-accepted labels.
pub const RECENT_LABELS_CAP: usize = 32;

/// Prefix length used to key `LspCompletionPopup::recent_by_prefix`.
pub const RECENT_PREFIX_LEN: usize = 3;

#[derive(Clone, Debug)]
pub struct WordCompletionItem {
    pub word: String,
}

/// Semantic kind of a completion item, independent of host icon font/glyph styling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompletionKind {
    Function,
    Variable,
    StructOrClass,
    Interface,
    Module,
    Property,
    Constant,
    Enum,
    EnumMember,
    Keyword,
    Snippet,
    TypeParameter,
    Word,
    Other,
}

impl CompletionKind {
    pub fn from_lsp(kind: Option<CompletionItemKind>) -> Self {
        match kind {
            Some(CompletionItemKind::FUNCTION) | Some(CompletionItemKind::METHOD) => Self::Function,
            Some(CompletionItemKind::VARIABLE) => Self::Variable,
            Some(CompletionItemKind::CLASS) | Some(CompletionItemKind::STRUCT) => {
                Self::StructOrClass
            }
            Some(CompletionItemKind::INTERFACE) => Self::Interface,
            Some(CompletionItemKind::MODULE) => Self::Module,
            Some(CompletionItemKind::PROPERTY) | Some(CompletionItemKind::FIELD) => Self::Property,
            Some(CompletionItemKind::CONSTANT) => Self::Constant,
            Some(CompletionItemKind::ENUM) => Self::Enum,
            Some(CompletionItemKind::ENUM_MEMBER) => Self::EnumMember,
            Some(CompletionItemKind::KEYWORD) => Self::Keyword,
            Some(CompletionItemKind::SNIPPET) => Self::Snippet,
            Some(CompletionItemKind::TYPE_PARAMETER) => Self::TypeParameter,
            _ => Self::Other,
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Function => "ƒ",
            Self::Variable => "𝑥",
            Self::StructOrClass => "○",
            Self::Interface => "◇",
            Self::Module => "□",
            Self::Property => "▪",
            Self::Constant => "𝐶",
            Self::Enum => "∈",
            Self::EnumMember => "∋",
            Self::Keyword => "⌘",
            Self::Snippet => "✂",
            Self::TypeParameter => "𝑇",
            Self::Word => "𝑤",
            Self::Other => "•",
        }
    }
}

#[derive(Clone, Debug)]
pub enum UnifiedCompletionItem {
    Lsp(Box<CompletionItem>),
    Word(WordCompletionItem),
}

impl UnifiedCompletionItem {
    pub fn label(&self) -> &str {
        match self {
            UnifiedCompletionItem::Lsp(item) => &item.label,
            UnifiedCompletionItem::Word(item) => &item.word,
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            UnifiedCompletionItem::Lsp(item) => item.detail.as_deref(),
            UnifiedCompletionItem::Word(_) => Some("word"),
        }
    }

    pub fn insert_text(&self) -> &str {
        match self {
            UnifiedCompletionItem::Lsp(item) => item.insert_text.as_deref().unwrap_or(&item.label),
            UnifiedCompletionItem::Word(item) => &item.word,
        }
    }

    pub fn is_word(&self) -> bool {
        matches!(self, UnifiedCompletionItem::Word(_))
    }

    pub fn kind(&self) -> CompletionKind {
        match self {
            UnifiedCompletionItem::Lsp(item) => CompletionKind::from_lsp(item.kind),
            UnifiedCompletionItem::Word(_) => CompletionKind::Word,
        }
    }

    pub fn kind_icon(&self) -> &'static str {
        self.kind().icon()
    }
}

/// In-flight state of a `completionItem/resolve` request.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum CompletionResolveState {
    #[default]
    Idle,
    InFlight {
        label: String,
        request_id: LspRequestId,
    },
}

#[derive(Component, Default)]
pub struct LspCompletionPopup {
    pub visible: bool,
    pub items: Vec<CompletionItem>,
    pub word_items: Vec<WordCompletionItem>,
    pub selected_index: usize,
    pub scroll_offset: usize,
    pub start_char_index: usize,
    pub filter: String,
    pub is_incomplete: bool,
    /// Initial filter at the time the menu was opened.
    pub initial_query: String,
    /// Mirror of `LspConfig::completion::words_mode`.
    pub words_mode: WordsCompletionMode,
    /// Cache of `completionItem/resolve` results, keyed by item label.
    pub resolved: HashMap<String, CompletionItem>,
    /// Active `completionItem/resolve` request state.
    pub resolve_state: CompletionResolveState,
    /// Most-recently-accepted completion labels, newest at the front.
    pub recent_labels: VecDeque<String>,
    /// Last-accepted label per `RECENT_PREFIX_LEN`-char prefix.
    pub recent_by_prefix: HashMap<String, String>,
}

impl LspCompletionPopup {
    /// Hide the popup and clear active query/selection/resolve caches while preserving
    /// acceptance history (`recent_labels`, `recent_by_prefix`).
    pub fn dismiss(&mut self) {
        self.visible = false;
        self.filter.clear();
        self.initial_query.clear();
        self.selected_index = 0;
        self.scroll_offset = 0;
        self.is_incomplete = false;
        self.invalidate_resolves();
    }

    /// Clear popup state including fetched `items` and `word_items`.
    pub fn reset(&mut self) {
        self.items.clear();
        self.word_items.clear();
        self.dismiss();
    }

    pub fn invalidate_resolves(&mut self) {
        self.resolve_state = CompletionResolveState::Idle;
        self.resolved.clear();
    }

    pub fn ensure_selected_visible(&mut self) {
        self.ensure_selected_visible_with_max(COMPLETION_MAX_VISIBLE_DEFAULT);
    }

    pub fn ensure_selected_visible_with_max(&mut self, max_visible: usize) {
        let filtered_count = self.filtered_items().len();
        self.clamp_scroll_for_count(filtered_count, max_visible);
    }

    pub fn clamp_scroll_for_count(&mut self, filtered_count: usize, max_visible: usize) {
        if filtered_count == 0 {
            self.scroll_offset = 0;
            return;
        }

        self.selected_index = self.selected_index.min(filtered_count.saturating_sub(1));

        if self.selected_index < self.scroll_offset {
            self.scroll_offset = self.selected_index;
        } else if self.selected_index >= self.scroll_offset + max_visible {
            self.scroll_offset = self.selected_index - max_visible + 1;
        }

        let max_scroll = filtered_count.saturating_sub(max_visible);
        self.scroll_offset = self.scroll_offset.min(max_scroll);
    }

    pub fn filtered_items(&self) -> Vec<UnifiedCompletionItem> {
        use fuzzy_matcher::skim::SkimMatcherV2;
        use fuzzy_matcher::FuzzyMatcher;
        use std::collections::HashSet;

        let matcher = SkimMatcherV2::default();

        let mut lsp_scored: Vec<(UnifiedCompletionItem, i64)> = if self.filter.is_empty() {
            self.items
                .iter()
                .map(|item| (UnifiedCompletionItem::Lsp(Box::new(item.clone())), 0))
                .collect()
        } else {
            self.items
                .iter()
                .filter_map(|item| {
                    let score = matcher.fuzzy_match(&item.label, &self.filter).or_else(|| {
                        item.filter_text
                            .as_ref()
                            .and_then(|f| matcher.fuzzy_match(f, &self.filter))
                    });
                    score.map(|s| (UnifiedCompletionItem::Lsp(Box::new(item.clone())), s))
                })
                .collect()
        };

        lsp_scored.sort_by_key(|b| std::cmp::Reverse(b.1));

        let include_words = match self.words_mode {
            WordsCompletionMode::Disabled => false,
            WordsCompletionMode::Always => true,
            WordsCompletionMode::Fallback => self.items.is_empty() || self.is_incomplete,
        };

        let lsp_labels: HashSet<&str> = self.items.iter().map(|i| i.label.as_str()).collect();

        let mut word_scored: Vec<(UnifiedCompletionItem, i64)> =
            if !include_words || self.filter.is_empty() {
                Vec::new()
            } else {
                self.word_items
                    .iter()
                    .filter(|item| !lsp_labels.contains(item.word.as_str()))
                    .filter_map(|item| {
                        matcher
                            .fuzzy_match(&item.word, &self.filter)
                            .map(|s| (UnifiedCompletionItem::Word(item.clone()), s))
                    })
                    .collect()
            };

        word_scored.sort_by_key(|b| std::cmp::Reverse(b.1));

        let mut result: Vec<UnifiedCompletionItem> =
            lsp_scored.into_iter().map(|(item, _)| item).collect();
        result.extend(word_scored.into_iter().map(|(item, _)| item));

        result
    }

    /// Update word completions by streaming rope chunks without allocating
    /// a copy of the whole buffer.
    pub fn update_word_completions(&mut self, rope: &ropey::Rope, cursor_pos: CharOffset) {
        use std::collections::HashSet;

        if self.words_mode == WordsCompletionMode::Disabled {
            self.word_items.clear();
            return;
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut words: Vec<WordCompletionItem> = Vec::new();
        let cursor_word = get_word_at_position(rope, cursor_pos.get());
        let mut current = String::new();

        let mut flush_word = |current: &mut String| {
            if current.len() >= 2
                && cursor_word.as_deref() != Some(current.as_str())
                && seen.insert(current.clone())
            {
                words.push(WordCompletionItem {
                    word: current.clone(),
                });
            }
            current.clear();
        };

        for chunk in rope.chunks() {
            for c in chunk.chars() {
                if c.is_alphanumeric() || c == '_' {
                    current.push(c);
                } else if !current.is_empty() {
                    flush_word(&mut current);
                }
            }
        }
        if !current.is_empty() {
            flush_word(&mut current);
        }

        self.word_items = words;
    }

    /// Record the acceptance of `label` against the typed prefix `query`.
    pub fn remember_acceptance(&mut self, label: &str, query: &str) {
        self.recent_labels.retain(|l| l != label);
        self.recent_labels.push_front(label.to_string());
        while self.recent_labels.len() > RECENT_LABELS_CAP {
            self.recent_labels.pop_back();
        }
        let prefix_key: String = query.chars().take(RECENT_PREFIX_LEN).collect();
        if !prefix_key.is_empty() {
            self.recent_by_prefix.insert(prefix_key, label.to_string());
        }
    }

    /// Return the index in `filtered` of the item to preselect under `mode`.
    pub fn preselect_index(
        &self,
        filtered: &[UnifiedCompletionItem],
        mode: crate::settings::SuggestSelection,
    ) -> Option<usize> {
        use crate::settings::SuggestSelection;
        match mode {
            SuggestSelection::First => None,
            SuggestSelection::RecentlyUsed => self.recent_match(filtered),
            SuggestSelection::RecentlyUsedByPrefix => {
                let prefix_key: String = self.filter.chars().take(RECENT_PREFIX_LEN).collect();
                if !prefix_key.is_empty() {
                    if let Some(label) = self.recent_by_prefix.get(&prefix_key) {
                        if let Some(idx) = filtered.iter().position(|it| it.label() == label) {
                            return Some(idx);
                        }
                    }
                }
                self.recent_match(filtered)
            }
        }
    }

    fn recent_match(&self, filtered: &[UnifiedCompletionItem]) -> Option<usize> {
        for label in &self.recent_labels {
            if let Some(idx) = filtered.iter().position(|it| it.label() == label) {
                return Some(idx);
            }
        }
        None
    }
}

fn get_word_at_position(rope: &ropey::Rope, char_pos: usize) -> Option<String> {
    if char_pos == 0 || char_pos > rope.len_chars() {
        return None;
    }

    let line_idx = rope.char_to_line(char_pos);
    let line = rope.line(line_idx);
    let line_start_char = rope.line_to_char(line_idx);
    let pos_in_line = char_pos - line_start_char;

    let line_text: String = line.chars().collect();

    let byte_pos_in_line = line_text
        .char_indices()
        .nth(pos_in_line)
        .map(|(i, _)| i)
        .unwrap_or(line_text.len());

    let start = line_text[..byte_pos_in_line]
        .rfind(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|i| i + 1)
        .unwrap_or(0);

    let end = line_text[byte_pos_in_line..]
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|i| byte_pos_in_line + i)
        .unwrap_or(line_text.len());

    if start < end {
        Some(line_text[start..end].to_string())
    } else {
        None
    }
}
