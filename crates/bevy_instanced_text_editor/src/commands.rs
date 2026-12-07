//! Editor commands that Bevy's [`TextEdit`](bevy::text::TextEdit) has no
//! word for, queued per editor next to upstream's `TextEditQueue`.

use std::ops::Range;

use bevy::clipboard::ClipboardRead;
use bevy::prelude::*;

/// An editor command. Applied to every selection unless noted.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum CodeEdit {
    Undo,
    Redo,
    /// Indent the lines a multi-line selection touches; otherwise insert one
    /// indent unit (to the next tab stop with
    /// [`IndentConfig::use_tab_stops`](crate::IndentConfig)).
    Tab,
    /// Indent every line a selection touches.
    Indent,
    /// Remove one indent level from every line a selection touches.
    Outdent,
    /// Delete the lines each selection touches.
    DeleteLine,
    /// Move one page of rows up; `true` extends the selection.
    PageUp(bool),
    /// Move one page of rows down; `true` extends the selection.
    PageDown(bool),
    /// Replace `range` (char offsets) with `text` as one undoable step;
    /// selections after it shift. Applied once, not per selection.
    Replace {
        range: Range<usize>,
        text: String,
    },
    /// Replace several ranges at once, as one undoable step: the shape of a
    /// language server's edit list. Every range is in char offsets of the
    /// text at revision `at` ([`RopeBuffer::revision`](crate::RopeBuffer::revision)),
    /// before any of them applies; edits made since (keys queued earlier
    /// this frame) are mapped through, and if they can no longer be (the
    /// command waited past a frame) nothing is applied. Ranges must not
    /// overlap, except inserts at one offset, which land in list order.
    /// Selections shift as for [`Replace`](Self::Replace). Applied once.
    ReplaceMany {
        at: crate::TextRevision,
        edits: Vec<(Range<usize>, String)>,
    },
    /// Accept a completion, as one undoable step: replace `range` with
    /// `text` and apply `additional` (edits elsewhere, such as an import),
    /// all in char offsets of the text at revision `at`, mapped through the
    /// edits made since as for [`ReplaceMany`](Self::ReplaceMany). The end
    /// of `range` also takes in the identifier chars (alphanumeric and `_`)
    /// typed after it before the primary caret, so a letter typed in the
    /// same frame is replaced while a `(` or space that ended the word stays
    /// after the completion. Nothing happens if the primary caret is before
    /// the start of `range`. Applied once.
    Complete {
        at: crate::TextRevision,
        range: Range<usize>,
        text: String,
        additional: Vec<(Range<usize>, String)>,
    },
    /// Replace the whole text without history, collapsing the selection to
    /// one caret (clamped to the new length). Applied once.
    SetText(String),
}

/// The text to load into a [`TextEditor`](crate::TextEditor): each insert
/// replaces the editor's text, as a [`CodeEdit::SetText`] applied that
/// frame. Edits don't change it. The form for scenes, where the text
/// buffer can't be written: `bsn! { CodeEditor TextSource("fn main() {}") }`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
#[component(immutable)]
pub struct TextSource(pub String);

impl<S: Into<String>> From<S> for TextSource {
    fn from(text: S) -> Self {
        Self(text.into())
    }
}

/// A new source, or a source on a new editor.
type NewSourceOrEditor = Or<(Changed<TextSource>, Added<CodeEditQueue>)>;

/// Queue each new [`TextSource`] as a [`CodeEdit::SetText`], and the one an
/// entity already had when it becomes an editor, so the source applies
/// whichever of it and the editor comes first, in any frames.
pub(crate) fn load_text_sources(
    mut sources: Query<(&TextSource, &mut CodeEditQueue), NewSourceOrEditor>,
) {
    for (source, mut queue) in &mut sources {
        queue.push(CodeEdit::SetText(source.0.clone()));
    }
}

/// Pending [`CodeEdit`]s for an editor, applied after the editor's queued
/// `TextEdit`s in the same pass.
#[derive(Component, Default, Debug)]
pub struct CodeEditQueue(Vec<CodeEdit>);

impl CodeEditQueue {
    pub fn push(&mut self, edit: CodeEdit) {
        self.0.push(edit);
    }

    pub fn pending(&self) -> &[CodeEdit] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Keep only the commands `keep` accepts (for a host taking some back
    /// before they are applied).
    pub fn retain(&mut self, keep: impl FnMut(&CodeEdit) -> bool) {
        self.0.retain(keep);
    }

    pub(crate) fn take(&mut self) -> Vec<CodeEdit> {
        std::mem::take(&mut self.0)
    }
}

/// One queued command of either kind, in application order.
#[derive(Clone, Debug)]
pub(crate) enum Command {
    Text(bevy::text::TextEdit),
    /// Clipboard text an earlier `Paste` was waiting on.
    Paste(String),
    Code(CodeEdit),
}

/// An async clipboard read that a `Paste` is waiting on. Commands queued
/// behind it wait too, so their order is kept.
///
/// Also remembers this editor's last multi-caret copy, so pasting it back
/// onto as many carets puts each caret's piece back.
#[derive(Component, Default)]
pub struct PendingPaste {
    pub(crate) read: Option<ClipboardRead>,
    pub(crate) waiting: Vec<Command>,
    pub(crate) multi_copy: Option<MultiCopy>,
}

/// What a copy with several selections put on the clipboard, and each
/// selection's piece of it (empty for a caret).
#[derive(Clone, Debug, Default)]
pub(crate) struct MultiCopy {
    pub(crate) text: String,
    pub(crate) parts: Vec<String>,
}

impl PendingPaste {
    pub fn is_pending(&self) -> bool {
        self.read.is_some()
    }
}
