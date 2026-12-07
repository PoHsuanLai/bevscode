//! Completion: a menu model on the editor that any provider fills (D13, D15).
//!
//! A [`CompletionMenu`] opens on [`RequestCompletion`] (a key the app binds,
//! or a provider's own trigger after typing). Providers answer with
//! [`CompletionEntry`]s through [`CompletionMenu::set_entries`]: buffer
//! words through the opt-in [`WordCompletion`], a language server through
//! `bevy_code_editor_lsp`, or the app's own. The editor owns the rest: it
//! follows the typed word, filters ([`CompletionFilter`]), and accepts
//! through one path, [`ApplyCompletion`], whether a key or a click asked,
//! which edits the text once ([`CodeEdit::Complete`]). An entry's snippet
//! stops are left in [`PendingSnippet`] for a tabstop session to take up.
//!
//! Nothing here reads LSP types or settings. Adding [`WordCompletion`] (or
//! [`CompletionMenu`]) to an editor is enough to open, fill and accept it.
//! The editor maps no keys to it: without `bevy_code_editor_lsp`, which
//! opens it after typing and gives it Up/Down/Enter/Tab/Escape, the app
//! binds keys to [`RequestCompletion`], [`ApplyCompletion`] and
//! [`DismissCompletion`] (the selection moves with
//! [`CompletionMenu::select_next`] and kin).

use std::ops::Range;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_instanced_text_editor::{
    CodeEdit, CodeEditQueue, RopeBuffer, SelectionState, TextRevision,
};

use crate::input::commands::{ApplyCompletion, DismissCompletion, RequestCompletion};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

/// What an entry completes to, for its glyph and for accept rules
/// (such as `bevy_code_editor_lsp`'s smart accept on Enter).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, PartialEq)]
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
    #[default]
    Other,
}

/// Which provider an entry came from. A provider replaces only its own
/// entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum CompletionSource {
    /// The language service.
    #[default]
    Service,
    /// Words of the buffer ([`WordCompletion`]).
    Words,
}

/// A tabstop of a snippet, in chars within its text. Id `0` is the final
/// stop.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct SnippetStop {
    pub id: u32,
    pub range: Range<usize>,
}

/// The text an entry puts in place of the word being completed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
pub struct CompletionEdit {
    /// The chars replaced, in today's text. Identifier chars typed after
    /// its end, up to the caret, are replaced too.
    pub range: Range<usize>,
    /// The text inserted, with any snippet syntax already taken out.
    pub text: String,
    /// The snippet's tabstops, if it is one: the first is selected after
    /// accept and Tab walks the rest.
    pub stops: Vec<SnippetStop>,
}

/// One item of a [`CompletionMenu`].
#[derive(Clone, Debug, Default, Reflect)]
pub struct CompletionEntry {
    pub label: String,
    /// Shown right after the label, dimmed: a signature or where it's from
    /// (`(as Clone)`, LSP's `labelDetails.detail`).
    pub label_detail: Option<String>,
    /// Shown at the row's end, dimmed: a short description, such as a
    /// module path (LSP's `labelDetails.description`).
    pub description: Option<String>,
    /// More about the entry, such as its type; shown at the row's end
    /// when there's no description.
    pub detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    pub kind: CompletionKind,
    /// Matched against what was typed; the label when `None`.
    pub filter_text: Option<String>,
    /// Orders the entries; the label when `None`.
    pub sort_text: Option<String>,
    /// Selected when the menu shows, over the first entry.
    pub preselect: bool,
    pub edit: CompletionEdit,
    /// Edits elsewhere applied with it, such as an import, in today's text.
    pub additional_edits: Vec<(Range<usize>, String)>,
    /// Typing one of these accepts the entry, then types the char.
    pub commit_characters: Vec<char>,
    pub source: CompletionSource,
    /// Shown only while no entry of another source matches.
    pub fallback: bool,
    /// The provider's own id for the entry.
    pub key: usize,
}

impl CompletionEntry {
    pub fn filter_text(&self) -> &str {
        self.filter_text.as_deref().unwrap_or(&self.label)
    }

    pub fn sort_text(&self) -> &str {
        self.sort_text.as_deref().unwrap_or(&self.label)
    }
}

/// Scores an entry's filter text against what was typed.
pub trait CompletionMatcher: Send + Sync + 'static {
    /// `None` hides the entry. Higher scores show first; equal scores keep
    /// the entries' sort order.
    fn score(&self, query: &str, candidate: &str) -> Option<i64>;
}

/// The default matcher: the typed chars appear in order in the filter text,
/// ignoring case, and the entries keep the provider's sort order. A server
/// that matched `hm` to `HashMap` stays matched as you type on.
#[derive(Clone, Copy, Debug, Default)]
pub struct SubsequenceMatcher;

impl CompletionMatcher for SubsequenceMatcher {
    fn score(&self, query: &str, candidate: &str) -> Option<i64> {
        let mut candidate = candidate.chars().flat_map(char::to_lowercase);
        query
            .chars()
            .flat_map(char::to_lowercase)
            .all(|q| candidate.any(|c| c == q))
            .then_some(0)
    }
}

/// Fuzzy ranking: the best match first, whatever the provider's order.
#[cfg(feature = "fuzzy")]
#[derive(Default)]
pub struct FuzzyMatcher(fuzzy_matcher::skim::SkimMatcherV2);

#[cfg(feature = "fuzzy")]
impl CompletionMatcher for FuzzyMatcher {
    fn score(&self, query: &str, candidate: &str) -> Option<i64> {
        use fuzzy_matcher::FuzzyMatcher as _;
        if query.is_empty() {
            return Some(0);
        }
        self.0.fuzzy_match(candidate, query)
    }
}

/// How an editor filters its [`CompletionMenu`]. Without one,
/// [`SubsequenceMatcher`].
#[derive(Component, Clone)]
pub struct CompletionFilter(pub Arc<dyn CompletionMatcher>);

impl Default for CompletionFilter {
    fn default() -> Self {
        Self(Arc::new(SubsequenceMatcher))
    }
}

impl CompletionFilter {
    fn matcher(filter: Option<&Self>) -> &dyn CompletionMatcher {
        filter.map_or(&SubsequenceMatcher, |f| &*f.0)
    }
}

/// Offer the buffer's words in the completion menu. Opt-in: add it to an
/// editor.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(CompletionMenu)]
pub struct WordCompletion {
    /// Show words only while the language service has nothing that matches.
    pub fallback_only: bool,
    /// Shortest word offered, in chars.
    pub min_len: usize,
}

impl Default for WordCompletion {
    fn default() -> Self {
        Self {
            fallback_only: true,
            min_len: 2,
        }
    }
}

/// An editor's completion menu.
///
/// Open from [`RequestCompletion`] until the caret leaves the word being
/// completed, an entry is accepted, it is dismissed, or the editor loses
/// focus. While open it follows the typed word (its [`query`](Self::query))
/// and shows the entries matching it, if any. Run by [`CompletionPlugin`]
/// (in `CodeEditorPlugins`): without it the menu never opens.
#[derive(Component, Default, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct CompletionMenu {
    open: bool,
    anchor: usize,
    at: TextRevision,
    query: String,
    entries: Vec<CompletionEntry>,
    incomplete: bool,
    requests: u64,
    visible: Vec<usize>,
    active: usize,
    scroll: usize,
}

impl CompletionMenu {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open with entries to show.
    pub fn is_shown(&self) -> bool {
        self.open && !self.visible.is_empty()
    }

    /// Where the word being completed starts, in chars.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// The typed word: the text from the anchor to the caret.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn entries(&self) -> &[CompletionEntry] {
        &self.entries
    }

    /// For a provider updating its entries in place (resolved details).
    pub fn entries_mut(&mut self) -> &mut [CompletionEntry] {
        &mut self.entries
    }

    /// Whether the provider said more entries exist: the menu then asks
    /// again ([`requests`](Self::requests)) as the query grows.
    pub fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    /// Bumped each time the menu wants entries from its providers: on open,
    /// and on a query change while [`is_incomplete`](Self::is_incomplete).
    pub fn requests(&self) -> u64 {
        self.requests
    }

    /// Indices into [`entries`](Self::entries), in display order.
    pub fn visible(&self) -> &[usize] {
        &self.visible
    }

    /// The selected position in [`visible`](Self::visible).
    pub fn active(&self) -> usize {
        self.active
    }

    pub fn active_entry(&self) -> Option<&CompletionEntry> {
        self.visible_entry(self.active)
    }

    /// The entry at position `index` of [`visible`](Self::visible).
    pub fn visible_entry(&self, index: usize) -> Option<&CompletionEntry> {
        self.visible.get(index).map(|&i| &self.entries[i])
    }

    /// The first position of [`visible`](Self::visible) on screen.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Open for the word from `anchor` to `caret`, dropping old entries.
    pub fn open(&mut self, buffer: &RopeBuffer, anchor: usize, caret: usize) {
        let rope = buffer.rope();
        let caret = caret.min(rope.len_chars());
        let anchor = anchor.min(caret);
        *self = Self {
            open: true,
            anchor,
            at: buffer.revision(),
            query: rope.slice(anchor..caret).to_string(),
            requests: self.requests + 1,
            ..default()
        };
    }

    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.entries.clear();
            self.visible.clear();
            self.query.clear();
            self.incomplete = false;
        }
    }

    /// Replace the entries from `source` with `entries` (ranges in today's
    /// text: call [`sync`](Self::sync) first if it may have changed).
    pub fn set_entries(
        &mut self,
        source: CompletionSource,
        entries: Vec<CompletionEntry>,
        incomplete: bool,
        filter: Option<&CompletionFilter>,
    ) {
        if !self.open {
            return;
        }
        self.entries.retain(|e| e.source != source);
        self.entries.extend(entries.into_iter().map(|mut e| {
            e.source = source;
            e
        }));
        // Stable: equal sort texts keep the provider's order.
        self.entries
            .sort_by(|a, b| (a.source, a.sort_text()).cmp(&(b.source, b.sort_text())));
        if source == CompletionSource::Service {
            self.incomplete = incomplete;
        }
        self.refilter(filter);
    }

    fn refilter(&mut self, filter: Option<&CompletionFilter>) {
        let matcher = CompletionFilter::matcher(filter);
        let mut scored: Vec<(usize, i64)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| matcher.score(&self.query, e.filter_text()).map(|s| (i, s)))
            .collect();
        // Words: not before anything is typed, and not twice.
        let served: std::collections::HashSet<&str> = self
            .entries
            .iter()
            .filter(|e| e.source != CompletionSource::Words)
            .map(|e| e.label.as_str())
            .collect();
        scored.retain(|&(i, _)| {
            let e = &self.entries[i];
            e.source != CompletionSource::Words
                || (!self.query.is_empty() && !served.contains(e.label.as_str()))
        });
        if scored.iter().any(|&(i, _)| !self.entries[i].fallback) {
            scored.retain(|&(i, _)| !self.entries[i].fallback);
        }
        scored.sort_by_key(|&(i, score)| (self.entries[i].source, std::cmp::Reverse(score)));
        self.visible = scored.into_iter().map(|(i, _)| i).collect();
        self.active = self
            .visible
            .iter()
            .position(|&i| self.entries[i].preselect)
            .unwrap_or(0);
        self.scroll = 0;
    }

    /// Select position `index` of [`visible`](Self::visible), scrolling so
    /// it is among the `max_visible` rows on screen.
    pub fn select(&mut self, index: usize, max_visible: usize) {
        let count = self.visible.len();
        if count == 0 {
            return;
        }
        self.active = index.min(count - 1);
        let rows = max_visible.max(1);
        if self.active < self.scroll {
            self.scroll = self.active;
        } else if self.active >= self.scroll + rows {
            self.scroll = self.active + 1 - rows;
        }
        self.scroll = self.scroll.min(count.saturating_sub(rows));
    }

    /// Scroll the list by `rows` (down when positive) with `max_visible`
    /// rows on screen, leaving the selection where it is, as the wheel does
    /// in VS Code.
    pub fn scroll_by(&mut self, rows: isize, max_visible: usize) {
        let last = self.visible.len().saturating_sub(max_visible.max(1));
        self.scroll = self.scroll.saturating_add_signed(rows).min(last);
    }

    /// Select the next entry, wrapping around.
    pub fn select_next(&mut self, max_visible: usize) {
        let count = self.visible.len().max(1);
        self.select((self.active + 1) % count, max_visible);
    }

    /// Select the previous entry, wrapping around.
    pub fn select_previous(&mut self, max_visible: usize) {
        let count = self.visible.len().max(1);
        self.select((self.active + count - 1) % count, max_visible);
    }

    /// Carry the anchor and the entries' ranges across the edits made since
    /// the last sync. `false` (and closed) if they can't be.
    pub fn sync(&mut self, buffer: &RopeBuffer) -> bool {
        if !self.open {
            return false;
        }
        let Some(since) = buffer.edits_since(self.at) else {
            self.close();
            return false;
        };
        let map = |offset: usize, end: bool| {
            since.iter().fold(offset, |o, edit| {
                bevy_instanced_text_editor::map_char_offset(o, edit, end)
            })
        };
        // Text inserted where a non-empty range starts goes before it; at an
        // empty one (a caret) it is typing, which the range takes in.
        let map_range = |range: &Range<usize>| {
            let start = map(range.start, !range.is_empty());
            start..map(range.end, false).max(start)
        };
        if !since.is_empty() {
            self.anchor = map(self.anchor, !self.query.is_empty());
            for entry in &mut self.entries {
                entry.edit.range = map_range(&entry.edit.range);
                for (range, _) in &mut entry.additional_edits {
                    *range = map_range(range);
                }
            }
        }
        self.at = buffer.revision();
        true
    }

    /// Follow the caret: close if it left the word, else refilter for the
    /// new query.
    fn follow(&mut self, buffer: &RopeBuffer, caret: usize, filter: Option<&CompletionFilter>) {
        let rope = buffer.rope();
        let word = caret >= self.anchor
            && caret <= rope.len_chars()
            && rope.slice(self.anchor..caret).chars().all(is_word_char);
        if !word {
            self.close();
            return;
        }
        let query = rope.slice(self.anchor..caret).to_string();
        // Backspacing the word away closes the menu; one opened on an
        // empty word (after a trigger character) stays.
        if query.is_empty() && !self.query.is_empty() {
            self.close();
            return;
        }
        if query != self.query {
            self.query = query;
            if self.incomplete {
                self.requests += 1;
            }
            self.refilter(filter);
        }
    }
}

/// Whether `c` is part of a word the menu completes (letters, digits, `_`).
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where the word ending at `caret` starts.
pub fn word_start(buffer: &RopeBuffer, caret: usize) -> usize {
    let rope = buffer.rope();
    let mut start = caret.min(rope.len_chars());
    while start > 0 && is_word_char(rope.char(start - 1)) {
        start -= 1;
    }
    start
}

/// An entry was accepted: its provider may follow up (a language server's
/// late `additionalTextEdits`).
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct CompletionAccepted {
    /// The editor.
    pub entity: Entity,
    pub source: CompletionSource,
    /// The entry's [`key`](CompletionEntry::key).
    pub key: usize,
}

/// An accepted entry's snippet, waiting for its text to land before its
/// tabstops start. [`ApplyCompletion`] inserts it when the entry has
/// [`stops`](CompletionEdit::stops); a tabstop session (such as
/// `bevy_code_editor_lsp`'s) removes it once the edit applied, after
/// [`follow_completion_query`]. One nobody claimed is dropped at the end
/// of the frame its edit applied in. The next accept replaces it.
#[derive(Component, Clone, Debug)]
pub struct PendingSnippet {
    /// The revision `start` is in.
    pub at: TextRevision,
    /// Where the snippet's text starts, in chars, in revision `at`.
    pub start: usize,
    /// The text inserted.
    pub text: String,
    /// Its stops, relative to `start`.
    pub stops: Vec<SnippetStop>,
}

fn primary_head(selection: &SelectionState) -> usize {
    selection.selections.primary().head_offset().0
}

type OpenQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CompletionMenu,
        &'static InstancedText<RopeBuffer>,
        &'static SelectionState,
        &'static crate::settings::Misc,
        Option<&'static WordCompletion>,
        Option<&'static CompletionFilter>,
    ),
    With<CodeEditor>,
>;

/// Open the menu for a [`RequestCompletion`] at the primary caret, with
/// the buffer's words if the editor has [`WordCompletion`].
pub(crate) fn on_request_completion(
    trigger: On<RequestCompletion>,
    mut editors: OpenQuery,
    modal: crate::input::handlers::ModalGuard,
) {
    let entity = trigger.event().entity;
    let Ok((mut menu, buffer, selection, misc, words, filter)) = editors.get_mut(entity) else {
        return;
    };
    if misc.read_only || modal.blocks(entity) {
        return;
    }
    let caret = primary_head(selection);
    let anchor = word_start(buffer, caret);
    menu.open(buffer, anchor, caret);
    if let Some(words) = words {
        let entries = buffer_words(buffer, anchor, caret, words);
        menu.set_entries(CompletionSource::Words, entries, false, filter);
    }
}

/// The distinct words of `buffer` as entries, but the one being typed.
fn buffer_words(
    buffer: &RopeBuffer,
    anchor: usize,
    caret: usize,
    words: &WordCompletion,
) -> Vec<CompletionEntry> {
    let typed = buffer.rope().slice(anchor..caret).to_string();
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    let mut word = String::new();
    let mut flush = |word: &mut String| {
        if word.chars().count() >= words.min_len && *word != typed && seen.insert(word.clone()) {
            entries.push(CompletionEntry {
                label: word.clone(),
                kind: CompletionKind::Word,
                edit: CompletionEdit {
                    range: anchor..caret,
                    text: word.clone(),
                    stops: Vec::new(),
                },
                fallback: words.fallback_only,
                key: entries.len(),
                ..default()
            });
        }
        word.clear();
    };
    for chunk in buffer.rope().chunks() {
        for c in chunk.chars() {
            if is_word_char(c) {
                word.push(c);
            } else if !word.is_empty() {
                flush(&mut word);
            }
        }
    }
    flush(&mut word);
    entries
}

type FollowQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CompletionMenu,
        &'static InstancedText<RopeBuffer>,
        &'static SelectionState,
        Option<&'static CompletionFilter>,
    ),
    With<CodeEditor>,
>;

/// Keep each open menu on the typed word, after the editor applied this
/// frame's edits. In `PostUpdate`, in
/// [`AfterEditSet`](crate::input::queue_filter::AfterEditSet); a provider
/// orders against it.
pub fn follow_completion_query(mut editors: FollowQuery) {
    for (mut menu, buffer, selection, filter) in &mut editors {
        if !menu.is_open() {
            continue;
        }
        // Only a change the renderer or a provider cares about marks it.
        let inner = menu.bypass_change_detection();
        let before = (
            inner.open,
            inner.anchor,
            inner.requests,
            inner.query.clone(),
        );
        if inner.sync(buffer) {
            inner.follow(buffer, primary_head(selection), filter);
        }
        if before
            != (
                inner.open,
                inner.anchor,
                inner.requests,
                inner.query.clone(),
            )
        {
            menu.set_changed();
        }
    }
}

/// Close the menu of an editor that lost focus.
pub(crate) fn close_completion_on_blur(
    focus: Res<bevy::input_focus::InputFocus>,
    mut last: Local<Option<Entity>>,
    mut menus: Query<&mut CompletionMenu>,
) {
    if !focus.is_changed() {
        return;
    }
    let now = focus.get();
    if let Some(previous) = last.filter(|&p| Some(p) != now) {
        if let Ok(mut menu) = menus.get_mut(previous) {
            if menu.is_open() {
                menu.close();
            }
        }
    }
    *last = now;
}

/// Close the menu for a [`DismissCompletion`].
pub(crate) fn on_dismiss_completion(
    trigger: On<DismissCompletion>,
    mut menus: Query<&mut CompletionMenu, With<CodeEditor>>,
) {
    if let Ok(mut menu) = menus.get_mut(trigger.event().entity) {
        menu.close();
    }
}

type AcceptQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CompletionMenu,
        &'static mut CodeEditQueue,
        &'static crate::settings::Misc,
    ),
    With<CodeEditor>,
>;

/// Accept the entry an [`ApplyCompletion`] names: one [`CodeEdit::Complete`]
/// (the text, then its additional edits, as one undo step), the snippet's
/// tabstops once it has landed, then [`CompletionAccepted`].
pub(crate) fn on_apply_completion(
    trigger: On<ApplyCompletion>,
    mut editors: AcceptQuery,
    mut commands: Commands,
) {
    let ApplyCompletion { entity, item_index } = *trigger.event();
    let Ok((mut menu, mut queue, misc)) = editors.get_mut(entity) else {
        return;
    };
    if misc.read_only {
        return;
    }
    let Some(entry) = menu.visible_entry(item_index).cloned() else {
        return;
    };
    queue.push(CodeEdit::Complete {
        at: menu.at,
        range: entry.edit.range.clone(),
        text: entry.edit.text.clone(),
        additional: entry.additional_edits.clone(),
    });
    if !entry.edit.stops.is_empty() {
        commands.entity(entity).insert(PendingSnippet {
            at: menu.at,
            start: entry.edit.range.start,
            text: entry.edit.text,
            stops: entry.edit.stops,
        });
    }
    menu.close();
    commands.trigger(CompletionAccepted {
        entity,
        source: entry.source,
        key: entry.key,
    });
}

/// Drop a [`PendingSnippet`] no tabstop session took up once its edit has
/// applied (the buffer moved past its revision): the editor has no session
/// of its own, and a stale one mustn't start later.
fn drop_unclaimed_snippets(
    snippets: Query<(Entity, &PendingSnippet, &InstancedText<RopeBuffer>)>,
    mut commands: Commands,
) {
    for (entity, pending, buffer) in &snippets {
        if buffer.revision() != pending.at {
            commands.entity(entity).remove::<PendingSnippet>();
        }
    }
}

/// The completion menu's behaviour: opening on [`RequestCompletion`],
/// following the typed word, closing on blur or [`DismissCompletion`], and
/// accepting through [`ApplyCompletion`]. In
/// [`CodeEditorPlugins`](crate::plugin::CodeEditorPlugins).
pub struct CompletionPlugin;

impl Plugin for CompletionPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<CompletionMenu>()
            .register_type::<WordCompletion>()
            .register_type::<CompletionAccepted>()
            .add_observer(on_request_completion)
            .add_observer(on_apply_completion)
            .add_observer(on_dismiss_completion)
            .add_systems(Update, close_completion_on_blur)
            .add_systems(
                PostUpdate,
                (
                    follow_completion_query.in_set(crate::input::queue_filter::AfterEditSet),
                    drop_unclaimed_snippets.after(crate::input::queue_filter::AfterEditSet),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(label: &str, sort: &str) -> CompletionEntry {
        CompletionEntry {
            label: label.into(),
            sort_text: Some(sort.into()),
            ..default()
        }
    }

    fn open_menu(text: &str) -> (RopeBuffer, CompletionMenu) {
        let buffer = RopeBuffer::new(text);
        let mut menu = CompletionMenu::default();
        let caret = buffer.len_chars();
        menu.open(&buffer, word_start(&buffer, caret), caret);
        (buffer, menu)
    }

    fn labels(menu: &CompletionMenu) -> Vec<&str> {
        menu.visible()
            .iter()
            .map(|&i| menu.entries()[i].label.as_str())
            .collect()
    }

    #[test]
    fn entries_show_in_sort_text_order_filtered_by_subsequence() {
        let (_, mut menu) = open_menu("let x = hm");
        menu.set_entries(
            CompletionSource::Service,
            vec![entry("hmac", "2"), entry("HashMap", "1"), entry("Vec", "0")],
            false,
            None,
        );
        assert_eq!(labels(&menu), vec!["HashMap", "hmac"]);
    }

    /// The wheel scrolls within the list and leaves the selection be.
    #[test]
    fn scrolling_moves_the_rows_on_screen_not_the_selection() {
        let (_, mut menu) = open_menu("x");
        let entries = (0..12).map(|i| entry(&format!("x{i:02}"), &format!("{i:02}")));
        menu.set_entries(CompletionSource::Service, entries.collect(), false, None);
        menu.scroll_by(3, 10);
        assert_eq!(
            (menu.scroll(), menu.active()),
            (2, 0),
            "stops at the last screenful"
        );
        menu.scroll_by(-5, 10);
        assert_eq!(menu.scroll(), 0);
        // The keys bring the selection back on screen.
        menu.scroll_by(2, 10);
        menu.select_next(10);
        assert_eq!((menu.scroll(), menu.active()), (1, 1));
    }

    #[test]
    fn preselect_wins_over_the_first_entry() {
        let (_, mut menu) = open_menu("x");
        let mut b = entry("xb", "1");
        b.preselect = true;
        menu.set_entries(
            CompletionSource::Service,
            vec![entry("xa", "0"), b],
            false,
            None,
        );
        assert_eq!(menu.active_entry().unwrap().label, "xb");
    }

    #[test]
    fn fallback_words_show_only_without_other_matches() {
        let (_, mut menu) = open_menu("fo");
        let mut word = entry("foobar", "0");
        word.fallback = true;
        menu.set_entries(CompletionSource::Words, vec![word], false, None);
        assert_eq!(labels(&menu), vec!["foobar"]);
        menu.set_entries(
            CompletionSource::Service,
            vec![entry("format", "0")],
            false,
            None,
        );
        assert_eq!(labels(&menu), vec!["format"]);
    }

    #[test]
    fn typing_on_an_incomplete_list_asks_again() {
        let (mut buffer, mut menu) = open_menu("fo");
        menu.set_entries(
            CompletionSource::Service,
            vec![entry("foo", "0")],
            true,
            None,
        );
        let asked = menu.requests();
        buffer.replace(2..2, "o");
        assert!(menu.sync(&buffer));
        menu.follow(&buffer, 3, None);
        assert_eq!(menu.query(), "foo");
        assert_eq!(menu.requests(), asked + 1);
    }

    #[test]
    fn a_non_word_char_closes_the_menu() {
        let (mut buffer, mut menu) = open_menu("fo");
        buffer.replace(2..2, "(");
        assert!(menu.sync(&buffer));
        menu.follow(&buffer, 3, None);
        assert!(!menu.is_open());
    }

    #[test]
    fn edits_before_the_word_move_its_ranges() {
        let (mut buffer, mut menu) = open_menu("a fo");
        let mut e = entry("foo", "0");
        e.edit.range = 2..4;
        menu.set_entries(CompletionSource::Service, vec![e], false, None);
        buffer.replace(0..0, "xy");
        assert!(menu.sync(&buffer));
        assert_eq!(menu.anchor(), 4);
        assert_eq!(menu.entries()[0].edit.range, 4..6);
    }

    /// The menu works without any language server: buffer words through
    /// `WordCompletion`, opened by `RequestCompletion`, accepted by
    /// `ApplyCompletion`, with only `bevy_code_editor`'s plugins.
    #[test]
    fn word_completion_works_without_a_language_server() {
        use crate::input::commands::{ApplyCompletion, RequestCompletion};
        use crate::test_support::{input_app, press_key, spawn_focused_editor};
        use bevy::input::keyboard::Key;

        let mut app = input_app();
        let editor = spawn_focused_editor(&mut app, "alphabet beta al");
        app.world_mut().entity_mut(editor).insert(WordCompletion {
            fallback_only: false,
            min_len: 2,
        });
        press_key(&mut app, KeyCode::End, Key::End, None);
        app.update();

        app.world_mut()
            .trigger(RequestCompletion { entity: editor });
        app.update();
        let menu = app.world().get::<CompletionMenu>(editor).unwrap();
        assert!(menu.is_shown());
        assert_eq!(menu.query(), "al");
        assert_eq!(labels(menu), ["alphabet"]);

        app.world_mut().trigger(ApplyCompletion {
            entity: editor,
            item_index: 0,
        });
        app.update();
        let text = app
            .world()
            .get::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .rope()
            .to_string();
        assert_eq!(text, "alphabet beta alphabet");
        assert!(!app.world().get::<CompletionMenu>(editor).unwrap().is_open());
    }

    /// With no tabstop session, an accepted snippet's `PendingSnippet`
    /// doesn't linger.
    #[test]
    fn an_unclaimed_snippet_is_dropped_once_its_text_lands() {
        use crate::input::commands::{ApplyCompletion, RequestCompletion};
        use crate::test_support::{input_app, press_key, spawn_focused_editor};
        use bevy::input::keyboard::Key;

        let mut app = input_app();
        let editor = spawn_focused_editor(&mut app, "f");
        app.world_mut()
            .entity_mut(editor)
            .insert(CompletionMenu::default());
        press_key(&mut app, KeyCode::End, Key::End, None);
        app.update();
        app.world_mut()
            .trigger(RequestCompletion { entity: editor });
        app.update();
        let mut menu = app.world_mut().get_mut::<CompletionMenu>(editor).unwrap();
        menu.set_entries(
            CompletionSource::Service,
            vec![CompletionEntry {
                label: "foo".into(),
                edit: CompletionEdit {
                    range: 0..1,
                    text: "foo()".into(),
                    stops: vec![SnippetStop { id: 1, range: 4..4 }],
                },
                ..default()
            }],
            false,
            None,
        );
        app.world_mut().trigger(ApplyCompletion {
            entity: editor,
            item_index: 0,
        });
        app.world_mut().flush();
        assert!(app.world().get::<PendingSnippet>(editor).is_some());
        app.update();
        let text = app
            .world()
            .get::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .rope()
            .to_string();
        assert_eq!(text, "foo()");
        assert!(app.world().get::<PendingSnippet>(editor).is_none());
    }
}
