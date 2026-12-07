//! Editor-only state components: edit history, indentation, the
//! [`TextEditor`] marker and the [`OnEdit`] event.

use bevy::prelude::*;
use ropey::Rope;

use crate::history::EditHistory;
use crate::text::{ByteEdit, RopeBuffer};
use bevy_instanced_text::AnchorSet;

/// Undo history plus anchors that follow every edit.
#[derive(Component)]
pub struct EditHistoryState {
    pub history: EditHistory,
    pub anchors: AnchorSet,
    /// Journal entries already applied to `anchors`.
    anchored: usize,
}

impl Default for EditHistoryState {
    fn default() -> Self {
        Self {
            history: EditHistory::default(),
            anchors: AnchorSet::new(),
            anchored: 0,
        }
    }
}

impl EditHistoryState {
    /// Shift the anchors by every journaled edit they haven't seen yet, so an
    /// anchor created now is placed in the current text and not shifted
    /// again later.
    pub fn sync_anchors(&mut self, buffer: &RopeBuffer) {
        let journal = buffer.journal();
        for edit in journal.get(self.anchored..).unwrap_or_default() {
            self.anchors.record_edit(edit.char_delta());
        }
        self.anchored = journal.len();
    }

    /// The journal was drained: start counting from its new beginning.
    pub(crate) fn journal_drained(&mut self) {
        self.anchored = 0;
    }
}

/// True when `pos - 1` and `pos` form a bracket/quote auto-pair.
pub fn is_auto_pair_neighbor(rope: &Rope, pos: usize) -> bool {
    if pos == 0 || pos >= rope.len_chars() {
        return false;
    }
    let opener = rope.char(pos - 1);
    let closer = rope.char(pos);
    matches!(
        (opener, closer),
        ('(', ')') | ('[', ']') | ('{', '}') | ('<', '>') | ('"', '"') | ('\'', '\'') | ('`', '`')
    )
}

/// Triggered on an editor once per frame in which its text changed, with
/// every change in order (see [`ByteEdit`] for how to replay them).
///
/// Covers all edits, whatever made them: typing, undo, paste, the host's own
/// [`CodeEdit::Replace`](crate::CodeEdit::Replace), or a direct
/// [`RopeBuffer`](crate::RopeBuffer) mutation.
#[derive(EntityEvent, Clone, Debug, Reflect)]
#[reflect(Clone, Debug)]
pub struct OnEdit {
    pub entity: Entity,
    pub edits: Vec<ByteEdit>,
}

impl OnEdit {
    /// The text as it was before the first of [`edits`](Self::edits), given
    /// the text after the last one.
    pub fn text_before(&self, after: &Rope) -> Rope {
        let mut rope = after.clone();
        for e in self.edits.iter().rev() {
            e.revert(&mut rope);
        }
        rope
    }
}

#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct IndentConfig {
    pub tab_width: usize,
    /// `false` inserts a literal `\t`.
    pub use_spaces: bool,
    /// Spaces inserted on Tab snap to the next multiple of `tab_width`.
    pub use_tab_stops: bool,
    /// Backspace inside leading whitespace deletes back to the previous tab stop.
    pub sticky_tab_stops: bool,
    /// Backspace at the end of a run of trailing whitespace deletes the whole run.
    pub trim_whitespace_on_delete: bool,
}

impl Default for IndentConfig {
    fn default() -> Self {
        Self {
            tab_width: 4,
            use_spaces: true,
            use_tab_stops: true,
            sticky_tab_stops: false,
            trim_whitespace_on_delete: false,
        }
    }
}

/// A rope-backed editable text area.
///
/// Spawning `TextEditor` with an `InstancedText<RopeBuffer>` is enough: the
/// keyboard, IME, pointer selection and caret scrolling come from
/// `bevy_instanced_text`'s [`TextEditable`](bevy_instanced_text::TextEditable),
/// and this crate applies the queued commands to every selection, keeps undo
/// history and triggers [`OnEdit`]. Escape is left to the app
/// ([`KeepFocusOnEscape`](bevy_instanced_text::KeepFocusOnEscape)).
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(
    bevy_instanced_text::InstancedText<crate::text::RopeBuffer>,
    bevy_instanced_text::TextEditable,
    bevy_instanced_text::KeepFocusOnEscape,
    crate::commands::CodeEditQueue,
    crate::commands::PendingPaste,
    EditHistoryState,
    IndentConfig,
    crate::rewrite::AutoEdits,
)]
pub struct TextEditor;
