//! Rope-backed [`TextContent`] that journals its own edits.
//!
//! Every mutation goes through [`RopeBuffer::replace`] (upstream's
//! [`EditableContent::replace_chars`] included) and appends a [`ByteEdit`] to
//! the buffer's journal, so no path can change the text without being
//! recorded. The editor's emit system drains the journal once per frame into
//! one [`OnEdit`](crate::OnEdit).

use std::borrow::Cow;
use std::ops::{Deref, Range};

use bevy::prelude::*;
use bevy_instanced_text::{EditableContent, TextContent};
use ropey::Rope;

/// 0-indexed `(row, byte_column)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct EditPoint {
    pub row: u32,
    pub column_byte: u32,
}

/// The point of `byte_offset` in `rope` (clamped to its length).
pub fn point_at_byte(rope: &Rope, byte_offset: usize) -> EditPoint {
    let byte_offset = byte_offset.min(rope.len_bytes());
    let line = rope.byte_to_line(byte_offset);
    let line_start_byte = rope.line_to_byte(line);
    EditPoint {
        row: line as u32,
        column_byte: (byte_offset - line_start_byte) as u32,
    }
}

/// One replacement, in the coordinates of the text just before it was made.
///
/// A list of these replays in order: each describes the text the previous
/// ones left behind. The byte fields and points are what tree-sitter's
/// `InputEdit` takes; the char fields are what selections and anchors use.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct ByteEdit {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start_position: EditPoint,
    pub old_end_position: EditPoint,
    pub new_end_position: EditPoint,
    pub start_char: usize,
    pub old_end_char: usize,
    pub new_end_char: usize,
    /// The text that was replaced.
    pub removed: String,
    /// The text put in its place.
    pub inserted: String,
}

impl ByteEdit {
    /// The same edit as a char-offset delta, for selections and anchors.
    pub fn char_delta(&self) -> bevy_instanced_text::EditDelta {
        if self.old_end_char > self.start_char && self.new_end_char > self.start_char {
            bevy_instanced_text::EditDelta::replace(
                self.start_char,
                self.old_end_char,
                self.new_end_char - self.start_char,
            )
        } else if self.old_end_char > self.start_char {
            bevy_instanced_text::EditDelta::delete(self.start_char, self.old_end_char)
        } else {
            bevy_instanced_text::EditDelta::insert(
                self.start_char,
                self.new_end_char - self.start_char,
            )
        }
    }

    /// Undo this edit on `rope`, which must hold the text right after it.
    pub fn revert(&self, rope: &mut Rope) {
        if self.new_end_char > self.start_char {
            rope.remove(self.start_char..self.new_end_char);
        }
        if !self.removed.is_empty() {
            rope.insert(self.start_char, &self.removed);
        }
    }
}

/// Rope content for an editable view. Read through [`Deref`] to [`Rope`];
/// change only through the methods here, which journal every edit.
#[derive(Component, Clone, Default)]
pub struct RopeBuffer {
    rope: Rope,
    journal: Vec<ByteEdit>,
    /// Edits taken out of the journal so far.
    drained: u64,
}

/// How many edits a [`RopeBuffer`] has had: char offsets read from the text
/// at one revision can be carried to a later one with
/// [`RopeBuffer::edits_since`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct TextRevision(pub u64);

/// Carry the char offset `offset` across `edit`. An offset inside the
/// replaced text moves to its start (`end == false`) or end (`end == true`).
pub fn map_char_offset(offset: usize, edit: &ByteEdit, end: bool) -> usize {
    if offset < edit.start_char || (offset == edit.start_char && !end) {
        offset
    } else if offset >= edit.old_end_char {
        offset - edit.old_end_char + edit.new_end_char
    } else if end {
        edit.new_end_char
    } else {
        edit.start_char
    }
}

impl RopeBuffer {
    pub fn new(text: &str) -> Self {
        Self::from_rope(Rope::from_str(text))
    }

    /// Wrap `rope` with an empty journal.
    pub fn from_rope(rope: Rope) -> Self {
        Self {
            rope,
            journal: Vec::new(),
            drained: 0,
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// Replace the chars in `range` (clamped) with `text`, journaling it.
    /// Returns the char offset right after the inserted text.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> usize {
        let total = self.rope.len_chars();
        let start = range.start.min(total);
        let end = range.end.min(total).max(start);
        if start == end && text.is_empty() {
            return start;
        }
        let start_byte = self.rope.char_to_byte(start);
        let old_end_byte = self.rope.char_to_byte(end);
        let start_position = point_at_byte(&self.rope, start_byte);
        let old_end_position = point_at_byte(&self.rope, old_end_byte);
        let removed = self.rope.slice(start..end).to_string();
        if start < end {
            self.rope.remove(start..end);
        }
        if !text.is_empty() {
            self.rope.insert(start, text);
        }
        let new_end_char = start + text.chars().count();
        let new_end_byte = start_byte + text.len();
        self.journal.push(ByteEdit {
            start_byte,
            old_end_byte,
            new_end_byte,
            start_position,
            old_end_position,
            new_end_position: point_at_byte(&self.rope, new_end_byte),
            start_char: start,
            old_end_char: end,
            new_end_char,
            removed,
            inserted: text.to_owned(),
        });
        new_end_char
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        self.replace(char_idx..char_idx, text);
    }

    pub fn insert_char(&mut self, char_idx: usize, c: char) {
        let mut buf = [0u8; 4];
        self.insert(char_idx, c.encode_utf8(&mut buf));
    }

    pub fn remove(&mut self, range: Range<usize>) {
        self.replace(range, "");
    }

    /// Replace the whole text (journaled as one edit).
    pub fn set_text(&mut self, text: &str) {
        let len = self.rope.len_chars();
        self.replace(0..len, text);
    }

    /// Edits made since the journal was last drained, oldest first.
    pub fn journal(&self) -> &[ByteEdit] {
        &self.journal
    }

    /// Take the journal, leaving it empty.
    pub fn take_journal(&mut self) -> Vec<ByteEdit> {
        self.drained += self.journal.len() as u64;
        std::mem::take(&mut self.journal)
    }

    /// The text's current revision.
    pub fn revision(&self) -> TextRevision {
        TextRevision(self.drained + self.journal.len() as u64)
    }

    /// The edits made since `revision`, oldest first, or `None` once some of
    /// them have left the journal (the editor drains it once per frame).
    pub fn edits_since(&self, revision: TextRevision) -> Option<&[ByteEdit]> {
        let skip = revision.0.checked_sub(self.drained)? as usize;
        Some(self.journal.get(skip..).unwrap_or(&[]))
    }
}

impl Deref for RopeBuffer {
    type Target = Rope;
    fn deref(&self) -> &Rope {
        &self.rope
    }
}

impl TextContent for RopeBuffer {
    fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    fn line(&self, i: usize) -> Cow<'_, str> {
        if i >= self.rope.len_lines() {
            return Cow::Borrowed("");
        }
        Cow::Owned(self.rope.line(i).to_string())
    }

    fn line_len_chars(&self, i: usize) -> usize {
        if i >= self.rope.len_lines() {
            return 0;
        }
        let l = self.rope.line(i);
        let mut n = l.len_chars();
        if n > 0 && l.char(n - 1) == '\n' {
            n -= 1;
        }
        n
    }

    // Override the default O(n) walkers with rope-backed O(log n) versions.
    fn char_count(&self) -> usize {
        self.rope.len_chars()
    }

    fn line_to_char(&self, line: usize) -> usize {
        let clamped = line.min(self.rope.len_lines());
        self.rope.line_to_char(clamped)
    }

    fn char_to_line(&self, ch: usize) -> usize {
        let clamped = ch.min(self.rope.len_chars());
        self.rope.char_to_line(clamped)
    }

    fn slice_chars(&self, range: Range<usize>) -> String {
        let total = self.rope.len_chars();
        let start = range.start.min(total);
        let end = range.end.min(total).max(start);
        self.rope.slice(start..end).to_string()
    }
}

impl EditableContent for RopeBuffer {
    fn replace_chars(&mut self, range: Range<usize>, text: &str) {
        self.replace(range, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mutation_is_journaled_in_order() {
        let mut b = RopeBuffer::new("héllo\nworld\n");
        b.insert(0, "a");
        b.replace_chars(2..3, "E");
        b.remove(7..13);
        let j = b.take_journal();
        assert_eq!(b.rope().to_string(), "ahEllo\n");
        assert_eq!(j.len(), 3);
        assert_eq!(
            (j[0].start_byte, j[0].old_end_byte, j[0].new_end_byte),
            (0, 0, 1)
        );
        // 'é' is two bytes.
        assert_eq!(
            (j[1].start_byte, j[1].old_end_byte, j[1].new_end_byte),
            (2, 4, 3)
        );
        assert_eq!(j[1].removed, "é");
        assert_eq!(
            j[2].start_position,
            EditPoint {
                row: 1,
                column_byte: 0
            }
        );
        assert_eq!(j[2].removed, "world\n");
        assert!(b.journal().is_empty());
    }

    #[test]
    fn reverting_the_journal_restores_the_text() {
        let mut b = RopeBuffer::new("one two\n");
        b.replace(4..7, "three");
        b.insert(0, "zero ");
        let mut rope = b.rope().clone();
        for e in b.take_journal().iter().rev() {
            e.revert(&mut rope);
        }
        assert_eq!(rope.to_string(), "one two\n");
    }

    #[test]
    fn empty_replacement_records_nothing() {
        let mut b = RopeBuffer::new("x");
        b.replace(1..1, "");
        assert!(b.journal().is_empty());
    }
}
