//! Per-editor LSP UI state Components.

use bevy::prelude::*;
use bevy_instanced_text_editor::CharAnchor as Anchor;
use bevy_lsp::{CharOffset, HoverContent, LspRequestId};
use lsp_types::*;

/// One tabstop in an active snippet session, anchored so it survives
/// edits that happen while the session is live.
#[derive(Clone, Debug)]
pub struct SessionTabstop {
    pub id: u32,
    pub start: Anchor,
    pub end: Anchor,
}

/// Active snippet tabstop session on a `CodeEditor`.
#[derive(Component, Default, Debug)]
pub struct TabstopSession {
    /// Stops in walk order: rising `id` values, then `0` (final stop) last.
    pub stops: Vec<SessionTabstop>,
    /// Index into `stops` of the currently-selected tabstop.
    pub current: usize,
}

impl TabstopSession {
    pub fn is_active(&self) -> bool {
        !self.stops.is_empty() && self.current < self.stops.len()
    }

    pub fn end(&mut self) {
        self.stops.clear();
        self.current = 0;
    }
}

/// Visible hover payload cached on [`LspHoverPopup`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverContentView {
    /// The server's answer; empty when it had none.
    pub content: String,
    pub kind: MarkupKind,
    pub range: Option<Range>,
    /// The editor's diagnostics under the pointer, shown above the
    /// server's answer as Monaco does.
    pub diagnostics: Vec<bevy_code_editor::diagnostics::Diagnostic>,
}

impl From<HoverContent> for HoverContentView {
    fn from(h: HoverContent) -> Self {
        Self {
            content: h.content,
            kind: h.kind,
            range: h.range,
            diagnostics: Vec::new(),
        }
    }
}

/// Per-editor hover popup state.
#[derive(Component, Default, Debug)]
pub struct LspHoverPopup {
    /// Currently displayed hover content, or `None` when hidden.
    pub display: Option<HoverContentView>,
    /// Character index in the document where the pointer currently rests.
    pub trigger_char_index: CharOffset,
    /// Last viewport-local pointer position seen by the hover-move observer.
    pub last_pointer_pos: Option<Vec2>,
}

impl LspHoverPopup {
    pub fn is_visible(&self) -> bool {
        self.display.is_some()
    }

    pub fn show(&mut self, display: HoverContentView) {
        self.display = Some(display);
    }

    pub fn hide(&mut self) {
        self.display = None;
    }

    /// Clear popup-local state. Call `HoverLifecycle::dismiss` alongside this.
    pub fn dismiss(&mut self) {
        self.display = None;
    }
}

/// Per-editor signature help popup state. Non-empty `signatures` means visible.
#[derive(Component, Default, Debug)]
pub struct LspSignatureHelpPopup {
    pub signatures: Vec<SignatureInformation>,
    pub active_signature: usize,
    pub active_parameter: usize,
    /// Where signature help was first requested, while it is open. It
    /// closes when the caret leaves that line or goes before it.
    pub anchor: Option<usize>,
    /// The text revision the latest request was made at; a later revision
    /// is asked again once no request is in flight.
    pub requested_at: Option<bevy_instanced_text_editor::TextRevision>,
}

impl LspSignatureHelpPopup {
    pub fn is_visible(&self) -> bool {
        !self.signatures.is_empty()
    }

    pub fn current_signature(&self) -> Option<&SignatureInformation> {
        self.signatures.get(self.active_signature)
    }

    /// Clear popup-local state. Call `SignatureLifecycle::dismiss` alongside this.
    pub fn dismiss(&mut self) {
        self.signatures.clear();
        self.active_signature = 0;
        self.active_parameter = 0;
        self.anchor = None;
        self.requested_at = None;
    }
}

/// The most code actions the popup lists; a longer answer is cut to this,
/// so the keys never select an action that isn't shown.
pub const CODE_ACTIONS_MAX: usize = 10;

/// Per-editor code actions popup state. Non-empty `actions` means visible.
#[derive(Component, Default, Debug)]
pub struct LspCodeActionsPopup {
    pub actions: Vec<bevy_lsp::CodeActionOrCommand>,
    pub selected_index: usize,
    pub range: Option<Range>,
    /// The caret when the actions were requested; the popup closes when
    /// the caret leaves it.
    pub anchor: Option<usize>,
}

/// What a code action is for, as VS Code groups its light bulb menu: quick
/// fixes, then refactorings, then source actions, then the rest (and bare
/// commands).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum CodeActionGroup {
    QuickFix,
    Refactor,
    Source,
    Other,
}

impl CodeActionGroup {
    /// The group of `action`, from its kind (`quickfix`, `refactor.*`,
    /// `source.*`).
    pub fn of(action: &bevy_lsp::CodeActionOrCommand) -> Self {
        let bevy_lsp::CodeActionOrCommand::Action(action) = action else {
            return Self::Other;
        };
        let kind = action.kind.as_ref().map_or("", |k| k.as_str());
        let is = |base: &str| {
            kind == base
                || kind
                    .strip_prefix(base)
                    .is_some_and(|rest| rest.starts_with('.'))
        };
        if is("quickfix") {
            Self::QuickFix
        } else if is("refactor") {
            Self::Refactor
        } else if is("source") {
            Self::Source
        } else {
            Self::Other
        }
    }

    /// The group's heading in the menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::QuickFix => "Quick Fix",
            Self::Refactor => "Refactor",
            Self::Source => "Source Action",
            Self::Other => "More Actions",
        }
    }
}

/// Order `actions` by [`CodeActionGroup`], the server's preferred action
/// first in its group, otherwise as the server sent them.
pub fn group_code_actions(actions: &mut [bevy_lsp::CodeActionOrCommand]) {
    let preferred = |action: &bevy_lsp::CodeActionOrCommand| match action {
        bevy_lsp::CodeActionOrCommand::Action(action) => action.is_preferred == Some(true),
        bevy_lsp::CodeActionOrCommand::Command(_) => false,
    };
    actions.sort_by_key(|action| (CodeActionGroup::of(action), !preferred(action)));
}

impl LspCodeActionsPopup {
    pub fn is_visible(&self) -> bool {
        !self.actions.is_empty()
    }

    /// Clear popup-local state. Call `CodeActionsLifecycle::dismiss` alongside this.
    pub fn dismiss(&mut self) {
        self.actions.clear();
        self.selected_index = 0;
        self.range = None;
        self.anchor = None;
    }
}

/// Explicit cache / in-flight state for visible inlay hints.
#[derive(Default, Debug, Clone)]
pub enum InlayHintsCache {
    #[default]
    Empty,
    InFlight {
        range: Range,
        request_id: LspRequestId,
        /// Retained hints from the prior cache while scrolling; cleared on buffer edit.
        hints: Vec<InlayHint>,
    },
    Cached {
        range: Range,
        hints: Vec<InlayHint>,
    },
}

/// How long a refused inlay hints request waits before it's asked again,
/// when nothing changed meanwhile.
pub const INLAY_HINT_RETRY: std::time::Duration = std::time::Duration::from_secs(2);

/// Per-editor inlay hints state.
#[derive(Component, Debug)]
pub struct LspInlayHints {
    pub state: InlayHintsCache,
    pub needs_refresh: bool,
    /// After a refused request: when to ask again if nothing changes first
    /// (a server still loading refuses, then answers).
    pub retry: Option<Timer>,
}

impl Default for LspInlayHints {
    fn default() -> Self {
        Self {
            state: InlayHintsCache::Empty,
            needs_refresh: true,
            retry: None,
        }
    }
}

impl LspInlayHints {
    pub fn hints(&self) -> &[InlayHint] {
        match &self.state {
            InlayHintsCache::Empty => &[],
            InlayHintsCache::InFlight { hints, .. } | InlayHintsCache::Cached { hints, .. } => {
                hints
            }
        }
    }

    /// Check if `range` is already covered by a cached or in-flight request.
    pub fn covers_range(&self, range: &Range) -> bool {
        let covered = match &self.state {
            InlayHintsCache::Empty => return false,
            InlayHintsCache::InFlight { range: r, .. }
            | InlayHintsCache::Cached { range: r, .. } => r,
        };
        covered.start.line <= range.start.line && covered.end.line >= range.end.line
    }

    /// Begin tracking an in-flight inlay hints request.
    pub fn mark_in_flight(&mut self, range: Range, request_id: LspRequestId) {
        let retained = match &mut self.state {
            InlayHintsCache::Cached { hints, .. } | InlayHintsCache::InFlight { hints, .. } => {
                std::mem::take(hints)
            }
            InlayHintsCache::Empty => Vec::new(),
        };
        self.state = InlayHintsCache::InFlight {
            range,
            request_id,
            hints: retained,
        };
        self.needs_refresh = false;
        self.retry = None;
    }

    /// Accept a response if it matches the currently in-flight request ID.
    pub fn finish_request(&mut self, id: LspRequestId, hints: Vec<InlayHint>) -> bool {
        match &self.state {
            InlayHintsCache::InFlight {
                range, request_id, ..
            } if *request_id == id => {
                self.state = InlayHintsCache::Cached {
                    range: *range,
                    hints,
                };
                self.needs_refresh = false;
                true
            }
            _ => false,
        }
    }

    /// Drop the in-flight state if `id` matches. The hints are asked for
    /// again when the text, the scroll or the layout next changes, or after
    /// [`INLAY_HINT_RETRY`], not on the next frame: a request the server
    /// refuses would be sent every frame.
    pub fn fail_request(&mut self, id: LspRequestId) {
        if matches!(
            &self.state,
            InlayHintsCache::InFlight { request_id, .. } if *request_id == id
        ) {
            self.state = InlayHintsCache::Empty;
            self.needs_refresh = false;
            self.retry = Some(Timer::new(INLAY_HINT_RETRY, TimerMode::Once));
        }
    }

    /// Drop cached hints and mark dirty for the next request tick.
    pub fn invalidate(&mut self) {
        self.state = InlayHintsCache::Empty;
        self.needs_refresh = true;
    }
}

/// A pending position-based LSP request in the server's negotiated encoding.
#[derive(Clone, Debug)]
pub struct PendingLspRequest {
    pub uri: Url,
    pub position: Position,
}

/// An armed debounce timer paired with the request it will fire on expiry.
#[derive(Clone, Debug)]
pub struct DebouncedRequest {
    pub timer: Timer,
    pub request: PendingLspRequest,
}

/// LSP debounce state for [`RequestHover`](crate::commands::RequestHover).
#[derive(Component, Default, Debug)]
pub struct LspDebounceTimers {
    pub hover: Option<DebouncedRequest>,
}

impl LspDebounceTimers {
    pub fn arm_hover(&mut self, delay_ms: u64, request: PendingLspRequest) {
        self.hover = Some(DebouncedRequest {
            timer: Timer::from_seconds(delay_ms as f32 / 1000.0, TimerMode::Once),
            request,
        });
    }
}

/// Mode of buffered edits waiting for `textDocument/didChange` debounce expiry.
#[derive(Default, Debug)]
pub enum DidChangeBatch {
    #[default]
    Clean,
    Incremental {
        pending: Vec<TextDocumentContentChangeEvent>,
        timer: Timer,
    },
    FullDocument {
        timer: Timer,
    },
}

/// Per-editor `textDocument/didChange` batcher.
#[derive(Component, Default, Debug)]
pub struct LspDidChangeBatcher {
    pub batch: DidChangeBatch,
}

impl LspDidChangeBatcher {
    pub fn is_clean(&self) -> bool {
        matches!(self.batch, DidChangeBatch::Clean)
    }

    /// Hand the batched changes to `document` now, without waiting for the
    /// debounce.
    pub fn flush_into(
        &mut self,
        document: &mut bevy_lsp::LspDocument,
        text: impl FnOnce() -> String,
    ) {
        match std::mem::take(&mut self.batch) {
            DidChangeBatch::Clean => {}
            DidChangeBatch::Incremental { pending, .. } => {
                for change in pending {
                    document.push_change(change);
                }
            }
            DidChangeBatch::FullDocument { .. } => document.push_full_sync(text()),
        }
    }

    /// Send any changes still waiting out the debounce as the document's
    /// `didChange` now, so a request written next follows them. Writing it
    /// now matters: a request written after bevy_lsp's flush in `Update`
    /// (in `PostUpdate`, or an observer) would otherwise reach the server
    /// before the edits, which go out with the next frame's flush. Does
    /// nothing when clean.
    pub fn flush_before_request(
        &mut self,
        entity: Entity,
        document: &mut bevy_lsp::LspDocument,
        document_of: Option<&bevy_lsp::LspDocumentOf>,
        rope: &ropey::Rope,
        requests: &mut MessageWriter<bevy_lsp::LspRequest>,
    ) {
        if !self.is_clean() {
            self.flush_into(document, || rope.to_string());
            document.send_changes(entity, document_of, requests);
        }
    }

    pub fn queue_incremental(&mut self, delay_ms: u64, change: TextDocumentContentChangeEvent) {
        let duration = std::time::Duration::from_millis(delay_ms);
        match &mut self.batch {
            DidChangeBatch::Clean => {
                self.batch = DidChangeBatch::Incremental {
                    pending: vec![change],
                    timer: Timer::new(duration, TimerMode::Once),
                };
            }
            DidChangeBatch::Incremental { pending, timer } => {
                pending.push(change);
                if timer.duration() != duration {
                    timer.set_duration(duration);
                }
                timer.reset();
            }
            DidChangeBatch::FullDocument { timer } => {
                if timer.duration() != duration {
                    timer.set_duration(duration);
                }
                timer.reset();
            }
        }
    }

    pub fn promote_full_document(&mut self, delay_ms: u64) {
        let duration = std::time::Duration::from_millis(delay_ms);
        match &mut self.batch {
            DidChangeBatch::FullDocument { timer } => {
                if timer.duration() != duration {
                    timer.set_duration(duration);
                }
                timer.reset();
            }
            DidChangeBatch::Clean | DidChangeBatch::Incremental { .. } => {
                self.batch = DidChangeBatch::FullDocument {
                    timer: Timer::new(duration, TimerMode::Once),
                };
            }
        }
    }

    pub fn clear(&mut self) {
        self.batch = DidChangeBatch::Clean;
    }
}

/// Explicit state machine for per-editor document highlights.
#[derive(Component, Default, Debug)]
pub enum LspDocumentHighlights {
    #[default]
    Idle,
    Debouncing {
        cursor_pos: CharOffset,
        timer: Timer,
    },
    InFlight {
        cursor_pos: CharOffset,
        request_id: LspRequestId,
    },
    Visible {
        cursor_pos: CharOffset,
        highlights: Vec<DocumentHighlight>,
    },
}

impl LspDocumentHighlights {
    pub fn highlights(&self) -> &[DocumentHighlight] {
        match self {
            Self::Visible { highlights, .. } => highlights,
            _ => &[],
        }
    }

    pub fn cursor_position(&self) -> Option<CharOffset> {
        match self {
            Self::Idle => None,
            Self::Debouncing { cursor_pos, .. }
            | Self::InFlight { cursor_pos, .. }
            | Self::Visible { cursor_pos, .. } => Some(*cursor_pos),
        }
    }

    pub fn is_visible(&self) -> bool {
        matches!(self, Self::Visible { highlights, .. } if !highlights.is_empty())
    }

    pub fn reset(&mut self) {
        *self = Self::Idle;
    }
}

/// The text field of an editor's rename popup. The app draws it: an
/// `EditableText` (Bevy's `TextInput`) spawned while the popup is
/// [`LspRenamePopup::Editing`], holding the current name, with this naming
/// its editor. The field takes focus with the name selected; Enter renames
/// to what it holds, and Enter, Escape or losing focus close the popup,
/// giving focus back to the editor (`lsp_ui::rename`).
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct RenameField {
    pub editor: Entity,
}

impl bevy_code_editor::input::EditorField for RenameField {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// Selectable text in an editor's hover popup. The app draws it: a
/// read-only `EditableText` (Bevy's `TextInput`), with this naming its
/// editor. While it has focus the hover stays open; Escape, or focus going
/// anywhere outside the popup, closes it (`lsp_ui::hover_text`).
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct HoverText {
    pub editor: Entity,
}

impl bevy_code_editor::input::EditorField for HoverText {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// Explicit state machine for per-editor inline rename popup.
#[derive(Component, Default, Debug)]
pub enum LspRenamePopup {
    #[default]
    Idle,
    Preparing {
        position: Position,
    },
    Editing {
        position: Position,
        range: Range,
        original_text: String,
        /// The name to rename to: the current name when the field opens,
        /// then what the field holds when Enter submits it. The field
        /// itself (the app's `TextInput`, marked [`RenameField`]) owns the
        /// text while it's edited.
        new_name: String,
    },
    Failed {
        message: String,
    },
}

impl LspRenamePopup {
    pub fn is_visible(&self) -> bool {
        matches!(self, Self::Editing { .. })
    }

    pub fn position(&self) -> Option<Position> {
        match self {
            Self::Preparing { position } | Self::Editing { position, .. } => Some(*position),
            Self::Idle | Self::Failed { .. } => None,
        }
    }

    pub fn new_name_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Editing { new_name, .. } => Some(new_name),
            _ => None,
        }
    }

    pub fn dismiss(&mut self) {
        *self = Self::Idle;
    }

    pub fn start_prepare(&mut self, position: Position) {
        *self = Self::Preparing { position };
    }

    /// Open the field on `range`, with `name` (the symbol's current name)
    /// in it, selected.
    pub fn enter_editing(&mut self, range: Range, name: String) {
        let Some(position) = self.position() else {
            return;
        };
        *self = Self::Editing {
            position,
            range,
            original_text: name.clone(),
            new_name: name,
        };
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        *self = Self::Failed {
            message: message.into(),
        };
    }

    pub fn can_submit(&self) -> bool {
        match self {
            Self::Editing {
                original_text,
                new_name,
                ..
            } => !new_name.is_empty() && new_name != original_text,
            _ => false,
        }
    }
}

pub use super::lifecycle::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, PopupLifecycle, PopupLifecycleData,
    RenameLifecycle, SignatureLifecycle,
};

#[cfg(test)]
mod code_action_tests {
    use super::*;
    use bevy_lsp::CodeActionOrCommand;

    fn action(title: &str, kind: Option<&str>, preferred: bool) -> CodeActionOrCommand {
        CodeActionOrCommand::Action(Box::new(CodeAction {
            title: title.into(),
            kind: kind.map(|k| CodeActionKind::from(k.to_string())),
            is_preferred: preferred.then_some(true),
            ..Default::default()
        }))
    }

    fn title(action: &CodeActionOrCommand) -> &str {
        match action {
            CodeActionOrCommand::Action(a) => &a.title,
            CodeActionOrCommand::Command(c) => &c.title,
        }
    }

    /// Quick fixes, then refactorings, then source actions, then the rest;
    /// the preferred first in its group, otherwise in the server's order.
    #[test]
    fn code_actions_are_grouped_by_kind() {
        let mut actions = vec![
            CodeActionOrCommand::Command(lsp_types::Command {
                title: "run".into(),
                command: "x".into(),
                arguments: None,
            }),
            action("organize", Some("source.organizeImports"), false),
            action("extract", Some("refactor.extract"), false),
            action("fix a", Some("quickfix"), false),
            action("inline", Some("refactor.inline"), false),
            action("fix b", Some("quickfix"), true),
            action("sourcery", Some("sourcery"), false),
        ];
        group_code_actions(&mut actions);
        let titles: Vec<&str> = actions.iter().map(title).collect();
        assert_eq!(
            titles,
            ["fix b", "fix a", "extract", "inline", "organize", "run", "sourcery"]
        );
        assert_eq!(CodeActionGroup::of(&actions[6]), CodeActionGroup::Other);
    }
}
