//! The language server as a completion provider: it answers the editor's
//! [`CompletionMenu`] with `textDocument/completion`, and fills in the
//! selected entry with `completionItem/resolve`.

use bevy::prelude::*;
use bevy_instanced_text_editor::{ByteEdit, RopeBuffer, SelectionState, TextRevision};
use bevy_lsp::{
    lsp_position_to_rope_char, LspCompletionItemResolveResponse, LspCompletionResponse,
    LspDocument, LspDocumentOf, LspOutbound, LspRequest, LspRequestId, LspServerCapabilities,
    PositionEncoding,
};
use lsp_types::{CompletionItem, CompletionItemKind, CompletionTextEdit, InsertTextFormat};

use bevy_code_editor::completion::{
    CompletionAccepted, CompletionEdit, CompletionEntry, CompletionFilter, CompletionKind,
    CompletionMenu, CompletionSource, SnippetStop,
};
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

use super::state::{CompletionLifecycle, LspDidChangeBatcher};
use super::workspace_edit::WorkspaceEdits;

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
    /// The text the latest request was made against, and the edits made
    /// since: the answer's positions are in that text.
    request_text: Option<ropey::Rope>,
    since_request: Vec<ByteEdit>,
    logged: TextRevision,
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
        Some(
            CompletionItemKind::FUNCTION
            | CompletionItemKind::METHOD
            | CompletionItemKind::CONSTRUCTOR,
        ) => CompletionKind::Function,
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
    /// The text the server's positions are in.
    rope: &'a ropey::Rope,
    /// The edits from `rope` to today's text.
    since: &'a [ByteEdit],
    encoding: PositionEncoding,
    word: std::ops::Range<usize>,
    commit_characters: &'a [char],
}

impl EntryContext<'_> {
    /// A server range, in today's text.
    fn range(&self, range: lsp_types::Range) -> std::ops::Range<usize> {
        let map = |position, end| {
            let offset = lsp_position_to_rope_char(self.rope, position, self.encoding).get();
            self.since.iter().fold(offset, |o, edit| {
                bevy_instanced_text_editor::map_char_offset(o, edit, end)
            })
        };
        // As `CompletionMenu::sync`: text inserted where a non-empty range
        // starts goes before it.
        let empty = range.start == range.end;
        let start = map(range.start, !empty);
        start..map(range.end, false).max(start)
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
            label_detail: item.label_details.as_ref().and_then(|d| d.detail.clone()),
            description: item
                .label_details
                .as_ref()
                .and_then(|d| d.description.clone()),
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
        let Some(edits) = item.additional_text_edits.as_deref() else {
            return Vec::new();
        };
        if edits
            .iter()
            .any(|e| e.range.start.line as usize >= self.rope.len_lines())
        {
            return Vec::new();
        }
        edits
            .iter()
            .map(|e| (self.range(e.range), e.new_text.clone()))
            .collect()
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
        items.request_text = Some(buffer.rope().clone());
        items.since_request.clear();
        items.logged = buffer.revision();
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
    let request_text = items.request_text.take();
    let since = std::mem::take(&mut items.since_request);
    let context = EntryContext {
        rope: request_text.as_ref().unwrap_or(buffer.rope()),
        since: if request_text.is_some() { &since } else { &[] },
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
        since: &[],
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

/// Keep the edits made while a completion request is out, to carry its
/// answer's positions into today's text.
pub fn log_edits_for_completion(
    mut editors: Query<(&mut LspCompletionItems, &InstancedText<RopeBuffer>), With<CodeEditor>>,
) {
    for (mut items, buffer) in &mut editors {
        if items.request_text.is_none() {
            continue;
        }
        let items = &mut *items;
        match buffer.edits_since(items.logged) {
            Some(edits) => items.since_request.extend_from_slice(edits),
            // Lost track: positions are read against today's text instead.
            None => items.request_text = None,
        }
        items.logged = buffer.revision();
    }
}
