//! The language server as a completion provider: it answers the editor's
//! [`CompletionMenu`] with `textDocument/completion`, and fills in the
//! selected entry with `completionItem/resolve`.

use bevy::prelude::*;
use bevy_instanced_text_editor::{RopeBuffer, SelectionState};
use bevy_lsp::{
    lsp_position_to_rope_char, LspCompletionItemResolveResponse, LspCompletionResponse,
    LspDocument, LspDocumentOf, LspOutbound, LspRequest, LspRequestId, LspServerCapabilities,
    PositionEncoding,
};
use lsp_types::{CompletionItem, CompletionItemKind, CompletionTextEdit, InsertTextFormat};

use crate::completion::{
    CompletionAccepted, CompletionEdit, CompletionEntry, CompletionFilter, CompletionKind,
    CompletionMenu, CompletionSource, SnippetStop,
};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::state::{CompletionLifecycle, LspDidChangeBatcher};
use super::workspace_edit::{text_edits_to_ranges, WorkspaceEdits};

/// The server's items behind an editor's [`CompletionMenu`] entries (an
/// entry's [`key`](CompletionEntry::key) indexes them), and the requests in
/// flight for them.
#[derive(Component, Default, Debug)]
pub struct LspCompletionItems {
    items: Vec<CompletionItem>,
    resolved: Vec<bool>,
    /// The menu's [`CompletionMenu::requests`] last answered with a request.
    requested: u64,
    /// The `completionItem/resolve` for the selected entry.
    resolving: Option<(usize, LspRequestId)>,
    /// A resolve for an accepted entry whose `additionalTextEdits` may come
    /// late.
    late_edits: Option<(usize, LspRequestId)>,
}

impl LspCompletionItems {
    /// The server's item behind entry `key`, resolved if it has been.
    pub fn item(&self, key: usize) -> Option<&CompletionItem> {
        self.items.get(key)
    }

    /// Forget a failed `completionItem/resolve`.
    pub(crate) fn fail_resolve(&mut self, id: LspRequestId) {
        if self.resolving.is_some_and(|(_, r)| r == id) {
            self.resolving = None;
        }
        if self.late_edits.is_some_and(|(_, r)| r == id) {
            self.late_edits = None;
        }
    }

    fn wants_request(&self, menu: &CompletionMenu) -> bool {
        menu.is_open() && menu.requests() != self.requested
    }
}

pub(crate) fn kind_from_lsp(kind: Option<CompletionItemKind>) -> CompletionKind {
    match kind {
        Some(CompletionItemKind::FUNCTION | CompletionItemKind::METHOD) => CompletionKind::Function,
        Some(CompletionItemKind::VARIABLE) => CompletionKind::Variable,
        Some(CompletionItemKind::CLASS | CompletionItemKind::STRUCT) => {
            CompletionKind::StructOrClass
        }
        Some(CompletionItemKind::INTERFACE) => CompletionKind::Interface,
        Some(CompletionItemKind::MODULE) => CompletionKind::Module,
        Some(CompletionItemKind::PROPERTY | CompletionItemKind::FIELD) => CompletionKind::Property,
        Some(CompletionItemKind::CONSTANT) => CompletionKind::Constant,
        Some(CompletionItemKind::ENUM) => CompletionKind::Enum,
        Some(CompletionItemKind::ENUM_MEMBER) => CompletionKind::EnumMember,
        Some(CompletionItemKind::KEYWORD) => CompletionKind::Keyword,
        Some(CompletionItemKind::SNIPPET) => CompletionKind::Snippet,
        Some(CompletionItemKind::TYPE_PARAMETER) => CompletionKind::TypeParameter,
        _ => CompletionKind::Other,
    }
}

fn documentation_text(doc: &lsp_types::Documentation) -> Option<String> {
    let text = match doc {
        lsp_types::Documentation::String(s) => s.clone(),
        lsp_types::Documentation::MarkupContent(m) => m.value.clone(),
    };
    (!text.is_empty()).then_some(text)
}

fn single_chars(strings: &[String]) -> Vec<char> {
    strings
        .iter()
        .filter_map(|s| {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        })
        .collect()
}

/// Where an entry is converted: the text, its encoding, the word being
/// completed and the server's default commit characters.
struct EntryContext<'a> {
    rope: &'a ropey::Rope,
    encoding: PositionEncoding,
    word: std::ops::Range<usize>,
    commit_characters: &'a [char],
}

impl EntryContext<'_> {
    fn range(&self, range: lsp_types::Range) -> std::ops::Range<usize> {
        let start = lsp_position_to_rope_char(self.rope, range.start, self.encoding).get();
        let end = lsp_position_to_rope_char(self.rope, range.end, self.encoding).get();
        start..end.max(start)
    }

    fn entry(&self, key: usize, item: &CompletionItem) -> CompletionEntry {
        // `insert` rather than `replace`: the text after the caret stays.
        let (range, text) = match &item.text_edit {
            Some(CompletionTextEdit::Edit(edit)) => (self.range(edit.range), edit.new_text.clone()),
            Some(CompletionTextEdit::InsertAndReplace(edit)) => {
                (self.range(edit.insert), edit.new_text.clone())
            }
            None => (
                self.word.clone(),
                item.insert_text
                    .clone()
                    .unwrap_or_else(|| item.label.clone()),
            ),
        };
        let (text, stops) = if item.insert_text_format == Some(InsertTextFormat::SNIPPET) {
            let parsed = super::snippet::parse(&text);
            let stops = parsed
                .tabstops
                .into_iter()
                .map(|t| SnippetStop {
                    id: t.id,
                    range: t.start..t.end,
                })
                .collect();
            (parsed.text, stops)
        } else {
            (text, Vec::new())
        };
        CompletionEntry {
            label: item.label.clone(),
            detail: item.detail.clone(),
            documentation: item.documentation.as_ref().and_then(documentation_text),
            kind: kind_from_lsp(item.kind),
            filter_text: item.filter_text.clone(),
            sort_text: item.sort_text.clone(),
            preselect: item.preselect.unwrap_or(false),
            edit: CompletionEdit { range, text, stops },
            additional_edits: self.additional_edits(item),
            commit_characters: item
                .commit_characters
                .as_deref()
                .map_or_else(|| self.commit_characters.to_vec(), single_chars),
            source: CompletionSource::Service,
            fallback: false,
            key,
        }
    }

    fn additional_edits(&self, item: &CompletionItem) -> Vec<(std::ops::Range<usize>, String)> {
        item.additional_text_edits
            .as_deref()
            .and_then(|edits| text_edits_to_ranges(self.rope, self.encoding, edits))
            .unwrap_or_default()
    }
}

type FlushQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CompletionMenu,
        &'static LspCompletionItems,
        &'static mut LspDocument,
        &'static InstancedText<RopeBuffer>,
        &'static mut LspDidChangeBatcher,
    ),
    With<CodeEditor>,
>;

/// Before asking for completions, hand the edits still in the change
/// debounce to the document, so the server sees the word being completed.
pub fn flush_changes_before_completion(mut editors: FlushQuery) {
    for (menu, items, mut document, buffer, mut batcher) in &mut editors {
        if items.wants_request(menu) && !batcher.is_clean() {
            batcher.flush_into(&mut document, || buffer.rope().to_string());
        }
    }
}

type RequestQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static CompletionMenu,
        &'static mut LspCompletionItems,
        &'static mut CompletionLifecycle,
        Option<&'static LspDocument>,
        Option<&'static LspDocumentOf>,
        Option<&'static LspServerCapabilities>,
        &'static InstancedText<RopeBuffer>,
        &'static SelectionState,
    ),
    With<CodeEditor>,
>;

/// Send `textDocument/completion` for each menu that wants entries. Runs
/// after the document's changes are queued, so the request follows them.
pub fn send_completion_requests(
    mut editors: RequestQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    for (entity, menu, mut items, mut lifecycle, document, document_of, caps, buffer, selection) in
        &mut editors
    {
        if !items.wants_request(menu) {
            continue;
        }
        items.requested = menu.requests();
        let (Some(document), Some(caps)) = (document, caps) else {
            continue;
        };
        if !caps.supports_completion() {
            continue;
        }
        let caret = selection.selections.primary().head_offset();
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::Completion {
                uri: document.uri.clone(),
                position: bevy_lsp::rope_char_to_lsp_position(
                    buffer.rope(),
                    bevy_lsp::CharOffset(caret.0),
                    caps.position_encoding(),
                ),
                id: lifecycle.new_request(),
            },
        ));
    }
}

type ResponseQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CompletionMenu,
        &'static mut LspCompletionItems,
        &'static mut CompletionLifecycle,
        &'static InstancedText<RopeBuffer>,
        &'static SelectionState,
        Option<&'static LspServerCapabilities>,
        Option<&'static CompletionFilter>,
    ),
    With<CodeEditor>,
>;

/// Fill the menu with the server's answer to its latest request.
pub fn on_lsp_completion(trigger: On<LspCompletionResponse>, mut editors: ResponseQuery) {
    let ev = trigger.event();
    let Ok((mut menu, mut items, mut lifecycle, buffer, selection, caps, filter)) =
        editors.get_mut(ev.entity)
    else {
        return;
    };
    trace!(
        "[LSP] Completion(id={}): {} items, incomplete={}",
        ev.id,
        ev.items.len(),
        ev.is_incomplete
    );
    // Only the latest: an older answer is for a word since retyped or a
    // menu since closed.
    if lifecycle.latest_request != Some(ev.id) || !lifecycle.accept_response(ev.id) {
        return;
    }
    if !menu.sync(buffer) {
        return;
    }
    let caret = selection.selections.primary().head_offset().0;
    let commit_characters = caps
        .map(|c| single_chars(c.completion_commit_characters()))
        .unwrap_or_default();
    let context = EntryContext {
        rope: buffer.rope(),
        encoding: caps.map_or(PositionEncoding::Utf16, |c| c.position_encoding()),
        word: menu.anchor()..caret.max(menu.anchor()),
        commit_characters: &commit_characters,
    };
    let entries = ev
        .items
        .iter()
        .enumerate()
        .map(|(key, item)| context.entry(key, item))
        .collect();
    items.items = ev.items.clone();
    items.resolved = vec![false; ev.items.len()];
    items.resolving = None;
    menu.set_entries(CompletionSource::Service, entries, ev.is_incomplete, filter);
}

type ResolveQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static CompletionMenu,
        &'static mut LspCompletionItems,
        Option<&'static LspServerCapabilities>,
        Option<&'static LspDocumentOf>,
    ),
    (With<CodeEditor>, Changed<CompletionMenu>),
>;

/// Resolve the selected entry, once per item.
pub fn resolve_selected_completion(
    mut editors: ResolveQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    for (entity, menu, mut items, caps, document_of) in &mut editors {
        if !menu.is_shown() || !caps.is_some_and(LspServerCapabilities::supports_completion_resolve)
        {
            continue;
        }
        let Some(key) = menu
            .active_entry()
            .filter(|e| e.source == CompletionSource::Service)
            .map(|e| e.key)
        else {
            continue;
        };
        let Some(item) = items.items.get(key) else {
            continue;
        };
        if items.resolved[key] || items.resolving.is_some_and(|(k, _)| k == key) {
            continue;
        }
        let id = LspRequestId::next();
        let item = Box::new(item.clone());
        items.resolving = Some((key, id));
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::ResolveCompletionItem { item, id },
        ));
    }
}

type ResolvedQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CompletionMenu,
        &'static mut LspCompletionItems,
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspServerCapabilities>,
    ),
    With<CodeEditor>,
>;

/// Fill the resolved entry in, and apply the `additionalTextEdits` of an
/// entry accepted before they came.
pub fn on_lsp_resolved_completion(
    trigger: On<LspCompletionItemResolveResponse>,
    mut editors: ResolvedQuery,
    mut edits: WorkspaceEdits,
) {
    let ev = trigger.event();
    let Ok((mut menu, mut items, buffer, caps)) = editors.get_mut(ev.entity) else {
        return;
    };
    trace!(
        "[LSP] CompletionItemResolve(id={}, label={})",
        ev.id,
        ev.item.label
    );
    if let Some((key, _)) = items.late_edits.filter(|&(_, id)| id == ev.id) {
        items.late_edits = None;
        if let Some(late) = ev.item.additional_text_edits.as_deref() {
            if let Err(error) = edits.apply_text_edits(ev.entity, late) {
                warn!("[LSP] completion item {key}: additional edits not applied: {error}");
            }
        }
    }
    let Some((key, _)) = items.resolving.filter(|&(_, id)| id == ev.id) else {
        return;
    };
    items.resolving = None;
    items.resolved[key] = true;
    items.items[key] = (*ev.item).clone();
    if !menu.sync(buffer) {
        return;
    }
    let context = EntryContext {
        rope: buffer.rope(),
        encoding: caps.map_or(PositionEncoding::Utf16, |c| c.position_encoding()),
        word: 0..0,
        commit_characters: &[],
    };
    let item = &items.items[key];
    if let Some(entry) = menu
        .entries_mut()
        .iter_mut()
        .find(|e| e.source == CompletionSource::Service && e.key == key)
    {
        if let Some(doc) = item.documentation.as_ref().and_then(documentation_text) {
            entry.documentation = Some(doc);
        }
        if item.detail.is_some() {
            entry.detail.clone_from(&item.detail);
        }
        if item.additional_text_edits.is_some() {
            entry.additional_edits = context.additional_edits(item);
        }
    }
}

type AcceptedQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut LspCompletionItems,
        Option<&'static LspServerCapabilities>,
        Option<&'static LspDocumentOf>,
    ),
    With<CodeEditor>,
>;

/// A server entry was accepted before it was resolved: resolve it now, in
/// case the server sends its `additionalTextEdits` (an import) only then.
pub fn on_completion_accepted(
    trigger: On<CompletionAccepted>,
    mut editors: AcceptedQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = *trigger.event();
    if ev.source != CompletionSource::Service {
        return;
    }
    let Ok((mut items, caps, document_of)) = editors.get_mut(ev.entity) else {
        return;
    };
    if !caps.is_some_and(LspServerCapabilities::supports_completion_resolve) {
        return;
    }
    let Some(item) = items.items.get(ev.key) else {
        return;
    };
    if items.resolved[ev.key] || item.additional_text_edits.is_some() {
        return;
    }
    if let Some((key, id)) = items.resolving.filter(|&(k, _)| k == ev.key) {
        items.late_edits = Some((key, id));
        return;
    }
    let id = LspRequestId::next();
    let item = Box::new(item.clone());
    items.late_edits = Some((ev.key, id));
    lsp_requests.write(LspRequest::routed(
        ev.entity,
        document_of,
        LspOutbound::ResolveCompletionItem { item, id },
    ));
}
