//! The editor's apply and emit systems.
//!
//! [`apply_editor_commands`] runs just before upstream's
//! [`TextEditSystems::ApplyEdits`](bevy_instanced_text::TextEditSystems) and
//! takes over every [`TextEditor`]'s queue: each `TextEdit` (keyboard, IME,
//! host) and each [`CodeEdit`] is rewritten per selection
//! ([`rewrite`](crate::rewrite::rewrite)) and applied to **every** selection,
//! last in the document first, through upstream's own `apply_text_edit` and
//! `apply_visual_motion` on one selection at a time. The undo record comes
//! from the [`RopeBuffer`] journal entries each command left.
//!
//! [`emit_edits`] then drains each buffer's journal into one [`OnEdit`].

use std::ops::Range;

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy::text::{TextEdit, TextReadWriteMode};
use bevy_instanced_text::{
    apply_text_edit, apply_visual_motion, is_line_break_char, CharOffset, Clipboard, CursorBlink,
    CursorSettings, CursorState, DisplayLayout, EditConstraints, ImePreedit, InstancedText,
    Selection, SelectionCollection, SelectionMode, SelectionState, TextContent, TextEditApplied,
    TextEditFilter, TextEditQueue, TextEditable,
};

use crate::commands::{CodeEdit, CodeEditQueue, Command, MultiCopy, PendingPaste};
use crate::editing::operation_of;
use crate::history::EditKind;
use crate::rewrite::{indent_unit, rewrite, AutoEdits, Rewrite};
use crate::text::RopeBuffer;
use crate::text_state::{EditHistoryState, IndentConfig, OnEdit, TextEditor};

/// Rows a page motion moves when the view has no layout yet.
const FALLBACK_PAGE_ROWS: usize = 20;

/// System sets of [`InstancedTextEditPlugin`](crate::InstancedTextEditPlugin),
/// in `PostUpdate`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum EditorSystems {
    /// Applies queued commands. Before upstream's `ApplyEdits`; a host that
    /// filters or rewrites an editor's `TextEditQueue` runs before this.
    Apply,
    /// Triggers [`OnEdit`]. After upstream's `ApplyEdits`, before layout.
    Emit,
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct EditorData {
    entity: Entity,
    content: &'static mut InstancedText<RopeBuffer>,
    text_queue: &'static mut TextEditQueue,
    code_queue: &'static mut CodeEditQueue,
    paste: &'static mut PendingPaste,
    sel: &'static mut SelectionState,
    cursor: &'static mut CursorState,
    preedit: &'static mut ImePreedit,
    hist: &'static mut EditHistoryState,
    mode: Option<&'static TextReadWriteMode>,
    editable: Option<&'static TextEditable>,
    filter: Option<&'static TextEditFilter>,
    layout: Option<&'static DisplayLayout>,
    auto: Option<&'static AutoEdits>,
    indent: Option<&'static IndentConfig>,
    blink: Option<&'static mut CursorBlink>,
    settings: Option<&'static CursorSettings>,
}

/// Apply every [`TextEditor`]'s queued commands. Runs in [`EditorSystems::Apply`].
pub fn apply_editor_commands(
    mut editors: Query<EditorData, With<TextEditor>>,
    mut clipboard: ResMut<Clipboard>,
    mut commands: Commands,
) {
    let default_auto = AutoEdits::default();
    for mut e in &mut editors {
        if e.text_queue.is_empty() && e.code_queue.is_empty() && !e.paste.is_pending() {
            continue;
        }
        let mut queued: Vec<Command> = std::mem::take(&mut e.paste.waiting);
        queued.extend(e.text_queue.pending().iter().cloned().map(Command::Text));
        e.text_queue.clear();
        queued.extend(e.code_queue.take().into_iter().map(Command::Code));

        if let Some(mut read) = e.paste.read.take() {
            match read.poll_result() {
                Some(Ok(text)) => queued.insert(0, Command::Paste(text)),
                Some(Err(err)) => warn!("clipboard paste failed: {err}"),
                None => {
                    e.paste.read = Some(read);
                    e.paste.waiting = queued;
                    continue;
                }
            }
        }

        let mut constraints = EditConstraints::default();
        if let Some(editable) = e.editable {
            constraints.allow_newlines = editable.allow_newlines;
            constraints.max_characters = editable.max_characters;
        }
        let filter = e.filter;
        let filter_fn = filter.map(|f| move |c: char| f.accepts(c));
        constraints.filter = filter_fn
            .as_ref()
            .map(|f| f as &(dyn Fn(char) -> bool + Send + Sync));

        // The layout describes the text as of the last layout pass: trust it
        // only while nothing has changed the text since.
        let layout_fresh = !e.content.is_changed();
        let preedit_before = e.preedit.clone();
        let journal_start = e.content.journal().len();
        let mut multi_copy = e.paste.multi_copy.take();
        let mut ed = Editor {
            content: e.content.bypass_change_detection(),
            sel: e.sel.bypass_change_detection(),
            preedit: e.preedit.bypass_change_detection(),
            hist: &mut e.hist,
            clipboard: &mut clipboard,
            mode: e.mode.copied().unwrap_or_default(),
            constraints,
            layout: e.layout.filter(|_| layout_fresh),
            journal_start,
            auto: e.auto.unwrap_or(&default_auto),
            indent: e.indent.copied().unwrap_or_default(),
            multi_copy: &mut multi_copy,
            moved: false,
        };

        let mut queued = queued.into_iter();
        while let Some(cmd) = queued.next() {
            let waiting = ed.apply(cmd);
            ed.hist.sync_anchors(ed.content);
            if let Some(read) = waiting {
                e.paste.read = Some(read);
                e.paste.waiting = queued.collect();
                break;
            }
        }
        let moved = ed.moved;
        e.paste.multi_copy = multi_copy;
        let text_changed = e.content.journal().len() > journal_start;

        if text_changed {
            e.content.set_changed();
        }
        if *e.preedit != preedit_before {
            e.preedit.set_changed();
        }
        if moved {
            e.sel.set_changed();
        }
        if text_changed || moved {
            commands.trigger(TextEditApplied { entity: e.entity });
            let head = e.sel.selections.primary().head_offset();
            if e.cursor.position != head {
                e.cursor.position = head;
            }
            if let (Some(blink), Some(settings)) = (e.blink.as_deref_mut(), e.settings) {
                blink.reset_on_move(settings);
            }
        }
    }
}

type EmitData = (
    Entity,
    &'static mut InstancedText<RopeBuffer>,
    Option<&'static mut EditHistoryState>,
);

/// Drain every changed [`RopeBuffer`]'s journal into one [`OnEdit`] and
/// shift the editor's anchors. Runs in [`EditorSystems::Emit`].
pub fn emit_edits(
    mut buffers: Query<EmitData, Changed<InstancedText<RopeBuffer>>>,
    mut commands: Commands,
) {
    for (entity, mut content, hist) in &mut buffers {
        if content.journal().is_empty() {
            continue;
        }
        if let Some(mut hist) = hist {
            hist.sync_anchors(&content);
            hist.journal_drained();
        }
        let edits = content.bypass_change_detection().take_journal();
        commands.trigger(OnEdit { entity, edits });
    }
}

struct Editor<'a> {
    content: &'a mut InstancedText<RopeBuffer>,
    sel: &'a mut SelectionState,
    preedit: &'a mut ImePreedit,
    hist: &'a mut EditHistoryState,
    clipboard: &'a mut Clipboard,
    mode: TextReadWriteMode,
    constraints: EditConstraints<'a>,
    /// The layout, while it still describes the text.
    layout: Option<&'a DisplayLayout>,
    journal_start: usize,
    auto: &'a AutoEdits,
    indent: IndentConfig,
    multi_copy: &'a mut Option<MultiCopy>,
    moved: bool,
}

impl Editor<'_> {
    fn len(&self) -> usize {
        self.content.len_chars()
    }

    fn head(&self) -> usize {
        self.sel.selections.primary().head_offset().0
    }

    fn editable(&self) -> bool {
        self.mode == TextReadWriteMode::Editable
    }

    /// The layout, unless an edit in this pass has made it stale.
    fn fresh_layout(&self) -> Option<&DisplayLayout> {
        self.layout
            .filter(|_| self.content.journal().len() == self.journal_start)
    }

    /// Apply one command. Returns the clipboard read a `Paste` is waiting on.
    fn apply(&mut self, cmd: Command) -> Option<bevy::clipboard::ClipboardRead> {
        if self.mode == TextReadWriteMode::Static {
            return None;
        }
        match cmd {
            Command::Text(edit) => return self.apply_text(edit),
            Command::Paste(text) => self.paste(&text),
            Command::Code(code) => self.apply_code(code),
        }
        None
    }

    fn apply_text(&mut self, edit: TextEdit) -> Option<bevy::clipboard::ClipboardRead> {
        let kind = kind_of(&edit);
        match &edit {
            TextEdit::Copy => {
                self.copy();
            }
            TextEdit::Cut => {
                if self.editable() && self.copy() {
                    self.each_selection(kind, |ed, s| {
                        let (start, end) = range_of(s, ed.len());
                        if start == end {
                            return s.clone();
                        }
                        ed.content.replace(start..end, "");
                        Selection::cursor(start)
                    });
                }
            }
            TextEdit::Paste => {
                if !self.editable() {
                    return None;
                }
                let mut read = self.clipboard.fetch_text();
                match read.poll_result() {
                    Some(Ok(text)) => self.paste(&text),
                    Some(Err(err)) => warn!("clipboard paste failed: {err}"),
                    None => return Some(read),
                }
            }
            TextEdit::SelectAll
            | TextEdit::SelectAllIfCollapsed
            | TextEdit::ImeSetCompose { .. } => {
                self.whole_view(&edit);
            }
            TextEdit::ImeCommit { value } => {
                *self.preedit = ImePreedit::default();
                let insert = TextEdit::Insert(value.clone());
                self.each_selection(kind, |ed, s| ed.upstream(&insert, s));
            }
            // Several carets: Escape leaves only the primary one.
            TextEdit::CollapseSelection if self.sel.selections.len() > 1 => {
                let mut primary = self.sel.selections.primary().clone();
                primary.collapse_to_head();
                self.set_selections(vec![primary]);
            }
            TextEdit::CollapseSelection => {
                self.each_selection(kind, |_, s| {
                    let mut s = s.clone();
                    s.collapse_to_head();
                    s
                });
            }
            _ => {
                self.each_selection(kind, |ed, s| ed.rewritten(&edit, s));
            }
        }
        None
    }

    fn apply_code(&mut self, code: CodeEdit) {
        let editable = self.editable();
        match code {
            CodeEdit::Undo if editable => {
                self.moved |= self.hist.undo(self.sel, self.content);
            }
            CodeEdit::Redo if editable => {
                self.moved |= self.hist.redo(self.sel, self.content);
            }
            // Host commands: read-only gates the user, not the host.
            CodeEdit::SetText(text) => {
                let head = self.head();
                self.content.set_text(&text);
                self.hist.history.clear();
                self.hist.anchors.clear();
                self.sel.selections = SelectionCollection::with_cursor(head.min(self.len()));
                self.moved = true;
            }
            CodeEdit::Complete {
                at,
                range,
                text,
                additional,
            } => {
                let Some(since) = self.content.edits_since(at) else {
                    warn!(
                        "Complete dropped: the text changed past the revision its ranges refer to"
                    );
                    return;
                };
                let (mut start, mut end) = (range.start, range.end);
                for edit in since {
                    start = crate::map_char_offset(start, edit, false);
                    end = crate::map_char_offset(end, edit, false);
                }
                let head = self.head();
                if start > head {
                    return;
                }
                let end = end.clamp(start, self.content.len_chars());
                let typed = self
                    .content
                    .slice_chars(end..head.max(end))
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .count();
                let mut edits = map_ranges(since, additional);
                edits.push((usize::MAX, start..end + typed, text));
                self.replace_many(edits);
            }
            CodeEdit::Replace { range, text } => {
                let before = self.head();
                let journaled = self.content.journal().len();
                self.content.replace(range, &text);
                let mut sels: Vec<Selection> = self.sel.selections.iter().cloned().collect();
                for edit in &self.content.journal()[journaled..] {
                    let delta = edit.char_delta();
                    sels.iter_mut().for_each(|s| s.adjust(&delta));
                }
                self.set_selections(sels);
                self.record(journaled, EditKind::Other, before);
            }
            CodeEdit::ReplaceMany { at, edits } => {
                if edits.is_empty() {
                    return;
                }
                let Some(since) = self.content.edits_since(at) else {
                    warn!("ReplaceMany dropped: the text changed past the revision its ranges refer to");
                    return;
                };
                let edits = map_ranges(since, edits);
                self.replace_many(edits);
            }
            CodeEdit::Tab if editable => {
                let indent = self.indent;
                let mut done = usize::MAX;
                self.each_selection(EditKind::Other, |ed, s| {
                    if spans_lines(s, ed.content) {
                        ed.indent_lines(s, &mut done)
                    } else {
                        let (start, end) = range_of(s, ed.len());
                        let unit = tab_text(ed.content, start, &indent);
                        Selection::cursor(ed.content.replace(start..end, &unit))
                    }
                });
            }
            CodeEdit::Indent if editable => {
                let mut done = usize::MAX;
                self.each_selection(EditKind::Other, |ed, s| ed.indent_lines(s, &mut done));
            }
            CodeEdit::Outdent if editable => {
                let mut done = usize::MAX;
                self.each_selection(EditKind::Other, |ed, s| ed.outdent_lines(s, &mut done));
            }
            CodeEdit::DeleteLine if editable => {
                let mut done = usize::MAX;
                self.each_selection(EditKind::Other, |ed, s| {
                    let Some(lines) = untouched_lines(s, ed.content, &mut done) else {
                        return s.clone();
                    };
                    let start = ed.content.line_to_char(lines.start);
                    let end = ed.content.line_to_char(lines.end);
                    ed.content.replace(start..end, "");
                    Selection::cursor(start)
                });
            }
            CodeEdit::PageUp(extend) => self.page(false, extend),
            CodeEdit::PageDown(extend) => self.page(true, extend),
            _ => {}
        }
    }

    /// Run `f` for every selection, last in the document first, shifting
    /// every other selection by the edits each call makes; then record one
    /// undo step for everything the command changed.
    ///
    /// An edit can reach back past its own selection (word backspace, smart
    /// backspace, line commands). A selection it deletes into is merged: it
    /// moves to the edit and is not run again.
    fn each_selection(
        &mut self,
        kind: EditKind,
        mut f: impl FnMut(&mut Self, &Selection) -> Selection,
    ) {
        self.each_selection_at(kind, |ed, _, s| f(ed, s));
    }

    /// [`each_selection`](Self::each_selection), also passing each
    /// selection's index in document order.
    fn each_selection_at(
        &mut self,
        kind: EditKind,
        mut f: impl FnMut(&mut Self, usize, &Selection) -> Selection,
    ) {
        let before = self.head();
        let command_start = self.content.journal().len();
        let mut sels: Vec<Selection> = self.sel.selections.iter().cloned().collect();
        let mut merged = vec![false; sels.len()];
        for i in (0..sels.len()).rev() {
            if merged[i] {
                continue;
            }
            let journaled = self.content.journal().len();
            let moved = f(self, i, &sels[i]);
            for edit in &self.content.journal()[journaled..] {
                let delta = edit.char_delta();
                for (j, s) in sels.iter_mut().enumerate() {
                    if j == i {
                        continue;
                    }
                    let head = s.head_offset().0;
                    let (start, old_end) = (edit.start_char, edit.old_end_char);
                    if j < i && old_end > start && head > start && head <= old_end {
                        merged[j] = true;
                    }
                    s.adjust(&delta);
                }
            }
            sels[i] = moved;
        }
        self.set_selections(sels);
        self.record(command_start, kind, before);
    }

    fn set_selections(&mut self, sels: Vec<Selection>) {
        let mut sels = sels.into_iter();
        let Some(first) = sels.next() else { return };
        let mut collection = SelectionCollection::new();
        collection.replace_primary(first);
        for s in sels {
            collection.add_selection(s);
        }
        let ranges = |c: &SelectionCollection| -> Vec<(CharOffset, CharOffset)> {
            c.iter()
                .map(|s| (s.head_offset(), s.anchor_offset()))
                .collect()
        };
        if ranges(&collection) != ranges(&self.sel.selections) {
            self.sel.selections = collection;
            self.moved = true;
        }
    }

    /// Apply `(order, range, text)` edits, ranges in today's offsets, as one
    /// undo step; at one offset the lower `order` lands first.
    fn replace_many(&mut self, mut edits: Vec<(usize, Range<usize>, String)>) {
        if edits.is_empty() {
            return;
        }
        // Last range first, so each earlier range is still valid; at one
        // offset the later entry first, so inserts keep list order.
        edits.sort_by_key(|(i, range, _)| std::cmp::Reverse((range.start, *i)));
        let before = self.head();
        let journaled = self.content.journal().len();
        for (_, range, text) in edits {
            self.content.replace(range, &text);
        }
        let mut sels: Vec<Selection> = self.sel.selections.iter().cloned().collect();
        for edit in &self.content.journal()[journaled..] {
            let delta = edit.char_delta();
            sels.iter_mut().for_each(|s| s.adjust(&delta));
        }
        self.set_selections(sels);
        self.record(journaled, EditKind::Other, before);
    }

    /// One undo step for the journal entries since `from`.
    fn record(&mut self, from: usize, kind: EditKind, before: usize) {
        let after = self.head();
        let mut ops: Vec<_> = self.content.journal()[from..]
            .iter()
            .map(|e| operation_of(e, kind, before, after))
            .collect();
        match ops.len() {
            0 => {}
            1 => self.hist.history.record(ops.remove(0)),
            _ => self.hist.history.record_group(ops),
        }
    }

    /// `edit` for `s`, after the typing rewrite.
    fn rewritten(&mut self, edit: &TextEdit, s: &Selection) -> Selection {
        if !self.editable() {
            return self.upstream(edit, s);
        }
        match rewrite(edit, s, self.content.rope(), self.auto, &self.indent) {
            Rewrite::Edit(edit) => self.upstream(&edit, s),
            Rewrite::Select(r) => selection_between(r),
            Rewrite::Replace {
                range,
                text,
                selection,
            } => {
                let removed = range.end.min(self.len()) - range.start.min(self.len());
                let shrinks = text.chars().count() <= removed;
                if !shrinks && !accepts(&self.constraints, &text, self.len() - removed) {
                    return s.clone();
                }
                self.content.replace(range, &text);
                selection_between(selection)
            }
        }
    }

    /// `edit` for `s` through upstream: the display-row motion while the
    /// layout is fresh, otherwise `apply_text_edit` on `s` alone.
    fn upstream(&mut self, edit: &TextEdit, s: &Selection) -> Selection {
        if let Some(layout) = self.fresh_layout() {
            if let Some(moved) = apply_visual_motion(s, edit, &**self.content, layout) {
                return moved;
            }
        }
        let mut one = SelectionState::default();
        one.selections.replace_primary(s.clone());
        apply_text_edit(
            edit,
            self.content,
            Some(InstancedText::<RopeBuffer>::replace_chars),
            &mut one,
            self.preedit,
            self.clipboard,
            self.mode,
            &mut None,
            &self.constraints,
        );
        one.selections.primary().clone()
    }

    /// A command that acts on the view as a whole (select all, IME preedit).
    fn whole_view(&mut self, edit: &TextEdit) {
        let outcome = apply_text_edit(
            edit,
            self.content,
            Some(InstancedText::<RopeBuffer>::replace_chars),
            self.sel,
            self.preedit,
            self.clipboard,
            self.mode,
            &mut None,
            &self.constraints,
        );
        self.moved |= outcome.selection_changed;
    }

    /// Insert `text` at every selection. Pasting this editor's own
    /// multi-caret copy onto as many selections puts each piece back,
    /// in document order.
    fn paste(&mut self, text: &str) {
        let count = self.sel.selections.len();
        if let Some(parts) = pieces_for(self.multi_copy.as_ref(), text, count) {
            self.each_selection_at(EditKind::Paste, |ed, i, s| {
                ed.upstream(&TextEdit::Insert(parts[i].as_str().into()), s)
            });
        } else {
            let insert = TextEdit::Insert(text.into());
            self.each_selection(EditKind::Paste, |ed, s| ed.upstream(&insert, s));
        }
    }

    /// Put the selected text on the clipboard, one line per selection.
    /// Returns whether anything was selected.
    fn copy(&mut self) -> bool {
        let len = self.len();
        let parts: Vec<String> = self
            .sel
            .selections
            .iter()
            .map(|s| range_of(s, len))
            .map(|(start, end)| self.content.slice_chars(start..end))
            .collect();
        let selected: Vec<&str> = parts
            .iter()
            .filter(|p| !p.is_empty())
            .map(String::as_str)
            .collect();
        if selected.is_empty() {
            return false;
        }
        let text = selected.join("\n");
        *self.multi_copy = (parts.len() > 1).then(|| MultiCopy {
            text: text.clone(),
            parts,
        });
        match self.clipboard.set_text(text) {
            Ok(()) => true,
            Err(err) => {
                warn!("clipboard copy failed: {err}");
                false
            }
        }
    }

    fn indent_lines(&mut self, s: &Selection, done: &mut usize) -> Selection {
        let mut s = s.clone();
        let Some(lines) = untouched_lines(&s, self.content, done) else {
            return s;
        };
        let unit = indent_unit(&self.indent);
        for line in lines.rev() {
            if self.content.line_len_chars(line) == 0 {
                continue;
            }
            let at = self.content.line_to_char(line);
            let journaled = self.content.journal().len();
            self.content.insert(at, &unit);
            if let Some(edit) = self.content.journal().get(journaled) {
                s.adjust(&edit.char_delta());
            }
        }
        s
    }

    fn outdent_lines(&mut self, s: &Selection, done: &mut usize) -> Selection {
        let mut s = s.clone();
        let Some(lines) = untouched_lines(&s, self.content, done) else {
            return s;
        };
        let width = self.indent.tab_width.max(1);
        for line in lines.rev() {
            let at = self.content.line_to_char(line);
            let text = self.content.line(line);
            let remove = match text.chars().next() {
                Some('\t') => 1,
                _ => text.chars().take(width).take_while(|c| *c == ' ').count(),
            };
            if remove == 0 {
                continue;
            }
            let journaled = self.content.journal().len();
            self.content.remove(at..at + remove);
            if let Some(edit) = self.content.journal().get(journaled) {
                s.adjust(&edit.char_delta());
            }
        }
        s
    }

    fn page(&mut self, down: bool, extend: bool) {
        let rows = self
            .layout
            .map(|l| (l.visible_rows.end - l.visible_rows.start) as usize)
            .filter(|r| *r > 0)
            .unwrap_or(FALLBACK_PAGE_ROWS);
        let mut sels: Vec<Selection> = self.sel.selections.iter().cloned().collect();
        let content = &*self.content;
        for s in &mut sels {
            let head = s.head_offset().0.min(content.char_count());
            let line = content.char_to_line(head);
            let col = head - content.line_to_char(line);
            let last = content.line_count().saturating_sub(1);
            let target_line = if down {
                (line + rows).min(last)
            } else {
                line.saturating_sub(rows)
            };
            let target =
                content.line_to_char(target_line) + col.min(content.line_len_chars(target_line));
            s.move_head(target, extend);
            s.mode = SelectionMode::Simple;
        }
        self.set_selections(sels);
    }
}

fn kind_of(edit: &TextEdit) -> EditKind {
    match edit {
        TextEdit::Insert(text) if text.starts_with('\n') => EditKind::Newline,
        TextEdit::Insert(_) | TextEdit::ImeCommit { .. } => EditKind::Insert,
        TextEdit::Backspace | TextEdit::BackspaceWord => EditKind::DeleteBackward,
        TextEdit::Delete | TextEdit::DeleteWord => EditKind::DeleteForward,
        TextEdit::Paste => EditKind::Paste,
        _ => EditKind::Other,
    }
}

fn range_of(s: &Selection, len: usize) -> (usize, usize) {
    let (start, end) = s.range();
    (start.0.min(len), end.0.min(len))
}

/// A selection from `r.start` (anchor) to `r.end` (head).
fn selection_between(r: Range<usize>) -> Selection {
    Selection::new(CharOffset(r.end), CharOffset(r.start))
}

fn spans_lines(s: &Selection, content: &RopeBuffer) -> bool {
    let (start, end) = range_of(s, content.char_count());
    content.char_to_line(start) != content.char_to_line(end)
}

/// The lines `s` touches that no selection after it has handled, as a
/// half-open range; updates `done` to the first of them.
///
/// A selection ending at column 0 of a line doesn't touch that line.
fn untouched_lines(s: &Selection, content: &RopeBuffer, done: &mut usize) -> Option<Range<usize>> {
    let (start, end) = range_of(s, content.char_count());
    let first = content.char_to_line(start);
    let mut last = content.char_to_line(end);
    if end > start && last > first && content.line_to_char(last) == end {
        last -= 1;
    }
    let last = last.min(done.saturating_sub(1));
    if first > last || *done == 0 {
        return None;
    }
    *done = first;
    Some(first..last + 1)
}

/// What Tab inserts at `pos`.
fn tab_text(content: &RopeBuffer, pos: usize, indent: &IndentConfig) -> String {
    if !indent.use_spaces {
        return "\t".to_owned();
    }
    let width = indent.tab_width.max(1);
    let count = if indent.use_tab_stops {
        let col = pos - content.line_to_char(content.char_to_line(pos));
        width - col % width
    } else {
        width
    };
    " ".repeat(count)
}

/// Whether `constraints` let `text` in, with `len_after_removal` chars left.
fn accepts(constraints: &EditConstraints, text: &str, len_after_removal: usize) -> bool {
    (constraints.allow_newlines || !text.chars().any(is_line_break_char))
        && constraints.filter.is_none_or(|f| text.chars().all(f))
        && constraints
            .max_characters
            .is_none_or(|max| len_after_removal + text.chars().count() <= max)
}

/// Each selection's piece of `text`, when it is this editor's own
/// multi-caret copy and goes back onto as many selections.
fn pieces_for(copy: Option<&MultiCopy>, text: &str, selections: usize) -> Option<Vec<String>> {
    copy.filter(|copy| selections > 1 && copy.text == text && copy.parts.len() == selections)
        .map(|copy| copy.parts.clone())
}

/// Carry ranges read at an older revision across `since`, numbering them in
/// list order.
fn map_ranges(
    since: &[crate::ByteEdit],
    edits: Vec<(Range<usize>, String)>,
) -> Vec<(usize, Range<usize>, String)> {
    edits
        .into_iter()
        .enumerate()
        .map(|(i, (range, text))| {
            let (mut start, mut end) = (range.start, range.end);
            for edit in since {
                start = crate::map_char_offset(start, edit, false);
                end = crate::map_char_offset(end, edit, true);
            }
            (i, start..end.max(start), text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{pieces_for, MultiCopy};

    fn copy() -> MultiCopy {
        // Three selections: `a\nb`, a caret, `c`.
        MultiCopy {
            text: "a\nb\nc".into(),
            parts: vec!["a\nb".into(), String::new(), "c".into()],
        }
    }

    #[test]
    fn own_multi_caret_copy_goes_back_piece_by_piece() {
        assert_eq!(
            pieces_for(Some(&copy()), "a\nb\nc", 3),
            Some(vec!["a\nb".into(), String::new(), "c".into()])
        );
    }

    #[test]
    fn other_text_or_another_caret_count_is_pasted_whole() {
        // Same line count as selections, but not our copy.
        assert_eq!(pieces_for(Some(&copy()), "x\ny\nz", 3), None);
        assert_eq!(pieces_for(None, "a\nb\nc", 3), None);
        assert_eq!(pieces_for(Some(&copy()), "a\nb\nc", 2), None);
    }
}
