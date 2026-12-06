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
    /// Replace from `start` (a char offset) up to the primary caret, where
    /// the caret is once this frame's `TextEdit`s are applied: a completion
    /// accepted in the frame a char was typed still covers that char.
    /// Nothing happens if the caret is before `start`. Applied once.
    ReplaceToCaret {
        start: usize,
        text: String,
    },
    /// Replace the whole text without history, collapsing the selection to
    /// one caret (clamped to the new length). Applied once.
    SetText(String),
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
#[derive(Component, Default)]
pub struct PendingPaste {
    pub(crate) read: Option<ClipboardRead>,
    pub(crate) waiting: Vec<Command>,
}

impl PendingPaste {
    pub fn is_pending(&self) -> bool {
        self.read.is_some()
    }
}
