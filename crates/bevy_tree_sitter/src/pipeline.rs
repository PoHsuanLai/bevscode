//! Component-driven async tree-sitter parsing.

use bevy_ecs::prelude::*;
use bevy_log::warn;
use bevy_tasks::futures::check_ready;
use bevy_tasks::{AsyncComputeTaskPool, Task};
use ropey::Rope;
use std::ops::Range;

use bevy_reflect::prelude::{Reflect, ReflectDefault};

use crate::language::TreeSitterGrammar;
use crate::tree_sitter::{build_parser, RopeReader};
use crate::ts;

/// The text to parse. Insert a new one each time the text changes (cloning a
/// `Rope` is cheap: it shares its chunks); each insert asks for a parse.
///
/// Immutable: replace it, don't mutate it. Not Reflect: `Rope` isn't.
#[derive(Component, Clone, Debug, Default)]
#[component(immutable)]
#[require(SyntaxTree)]
pub struct ParseInput(pub Rope);

/// Not Reflect: `ts::Tree` owns FFI-side state.
///
/// Tell the tree about every change to the text with [`SyntaxTree::edit`]
/// in the same step that inserts the new [`ParseInput`] (not between that
/// insert and the next [`SyntaxParseSystems`](crate::SyntaxParseSystems)
/// run); the next parse then reuses the tree and only re-parses what
/// changed. A new input with no edits reported gets a full parse. A host
/// that reports edits must report all of them.
///
/// Versions count [`ParseInput`] inserts: the tree is current when
/// [`content_version`](Self::content_version) is
/// `Some(`[`input_version`](Self::input_version)`)`.
/// Each parse that lands triggers [`SyntaxTreeUpdated`] on the entity; an
/// entity with a parse running has [`Parsing`].
#[derive(Component, Default)]
#[require(ParseState)]
pub struct SyntaxTree {
    tree: Option<ts::Tree>,
    content_version: Option<u64>,
    input_version: u64,
    tree_version: u64,
    /// Edits reported since the latest parse started, replayed onto its
    /// result when it lands.
    edits: Vec<ts::InputEdit>,
    /// Rows the edits since the latest parse started touched.
    pending_rows: Option<(u32, u32)>,
    /// The next parse can't reuse the tree: an edit was too big, too many
    /// piled up, or the last parse failed.
    needs_full_parse: bool,
    /// A parse is running; edits reported now are replayed onto its result.
    parsing: bool,
    /// The input version that failed to parse (or found no parser), so it
    /// isn't retried every frame.
    failed_version: Option<u64>,
}

/// An edit replacing or inserting more than this many bytes gets a full
/// re-parse instead of an incremental one.
const HUGE_EDIT_BYTES: usize = 64 * 1024;

/// More edits than this between parses (an editor whose grammar went away
/// mid-parse, say) are dropped for a full parse instead of kept.
const MAX_PENDING_EDITS: usize = 1024;

/// A parse landed on `entity`: its [`SyntaxTree`] has a new tree.
///
/// A parse that fails triggers nothing (it logs a warning); its entity just
/// loses [`Parsing`].
#[derive(EntityEvent, Clone, Debug, PartialEq, Eq, Reflect)]
#[reflect(Debug, PartialEq)]
pub struct SyntaxTreeUpdated {
    pub entity: Entity,
    /// The rows to read again, end exclusive: those the parse's edits
    /// touched, and those that mean something else because of them (all of
    /// the text a new `/*` comments out, say). `None` when the whole tree is
    /// new (a first or full parse).
    pub changed_rows: Option<Range<u32>>,
}

/// On an entity while a parse of its text is running. Removed when the parse
/// lands or fails, or when the entity loses its grammar, source or tree.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Debug, Default)]
pub struct Parsing;

impl SyntaxTree {
    /// The latest parsed tree, shifted by the edits reported since.
    pub fn tree(&self) -> Option<&ts::Tree> {
        self.tree.as_ref()
    }

    /// The input version the tree was parsed from.
    /// `None` until the first parse lands.
    pub fn content_version(&self) -> Option<u64> {
        self.content_version
    }

    /// The latest input's version: bumped by each [`ParseInput`] insert.
    pub fn input_version(&self) -> u64 {
        self.input_version
    }

    /// Bumped each time a new tree lands (or the tree is cleared).
    pub fn tree_version(&self) -> u64 {
        self.tree_version
    }

    /// Records a change to the source text. Call it for every edit, in
    /// order, in the step that inserts the new [`ParseInput`].
    ///
    /// Call it through `bypass_change_detection`: an edit isn't a new tree
    /// (those are announced by [`SyntaxTreeUpdated`]).
    pub fn edit(&mut self, edit: ts::InputEdit) {
        if self.tree.is_none() && !self.parsing {
            // The next parse is a full one; nothing to keep.
            return;
        }
        if let Some(tree) = self.tree.as_mut() {
            tree.edit(&edit);
        }
        let removed = edit.old_end_byte.saturating_sub(edit.start_byte);
        let inserted = edit.new_end_byte.saturating_sub(edit.start_byte);
        if removed > HUGE_EDIT_BYTES || inserted > HUGE_EDIT_BYTES {
            self.needs_full_parse = true;
        }
        let start_row = edit.start_position.row as u32;
        let end_row = edit.new_end_position.row as u32;
        self.pending_rows = Some(match self.pending_rows {
            Some((lo, hi)) => (lo.min(start_row), hi.max(end_row)),
            None => (start_row, end_row),
        });
        if self.edits.len() < MAX_PENDING_EDITS {
            self.edits.push(edit);
        } else {
            // Past the cap a landing parse's result can't be replayed in
            // full; it is replaced by the full parse right after.
            self.edits.clear();
            self.needs_full_parse = true;
        }
    }

    pub fn clear(&mut self) {
        self.tree = None;
        self.content_version = None;
        self.tree_version = self.tree_version.wrapping_add(1);
        self.edits.clear();
        self.pending_rows = None;
        self.needs_full_parse = false;
        self.failed_version = None;
    }

    /// Starts a parse: the tree to reuse (if the reported edits allow it)
    /// and the rows the parse will change (`None` for all of them).
    fn start_parse(&mut self) -> (Option<ts::Tree>, Option<(u32, u32)>) {
        let reuse = !self.edits.is_empty() && !self.needs_full_parse && self.tree.is_some();
        let rows = self.pending_rows.take();
        self.edits.clear();
        self.needs_full_parse = false;
        self.parsing = true;
        if reuse {
            (self.tree.clone(), rows)
        } else {
            (None, None)
        }
    }

    /// The running parse will never land (its entity lost a grammar,
    /// source or tree): forget it, and parse in full next time.
    fn abandon_parse(&mut self) {
        self.parsing = false;
        self.needs_full_parse = true;
        self.pending_rows = None;
        self.edits.clear();
    }

    /// A parse of `content_version` produced no tree: keep the old one,
    /// re-parse it all next time, and don't retry this version.
    fn fail_parse(&mut self, content_version: u64) {
        self.parsing = false;
        self.needs_full_parse = true;
        self.pending_rows = None;
        self.failed_version = Some(content_version);
    }

    /// Takes a finished parse's tree, replaying the edits reported while
    /// it ran so it matches the text again. `edited` is the rows of the
    /// edits it parsed; returns the rows whose highlights may differ, in the
    /// text as it is now (`None`: all of them).
    fn finish_parse(
        &mut self,
        mut tree: ts::Tree,
        content_version: u64,
        edited: Option<(u32, u32)>,
    ) -> Option<(u32, u32)> {
        let mut changed = edited;
        for edit in &self.edits {
            tree.edit(edit);
            if let Some((lo, hi)) = changed.as_mut() {
                // Rows below an edit move by the lines it adds or removes.
                let start = edit.start_position.row;
                if start <= *hi as usize {
                    *lo = lo.saturating_sub((edit.old_end_position.row - start) as u32);
                    *hi += (edit.new_end_position.row - start) as u32;
                }
            }
        }
        // Both trees have had every edit, so what differs is what the parse
        // found out.
        if let (Some((lo, hi)), Some(old)) = (changed.as_mut(), self.tree.as_ref()) {
            for range in old.changed_ranges(&tree) {
                *lo = (*lo).min(range.start_point.row as u32);
                *hi = (*hi).max(range.end_point.row as u32);
            }
        }
        self.parsing = false;
        self.failed_version = None;
        self.tree = Some(tree);
        self.content_version = Some(content_version);
        self.tree_version = self.tree_version.wrapping_add(1);
        changed
    }
}

#[derive(Component)]
pub(crate) enum ParseState {
    Idle(Option<ts::Parser>),
    InFlight {
        task: Task<(Option<ts::Tree>, ts::Parser)>,
        content_version: u64,
        dirty_rows: Option<(u32, u32)>,
    },
}

impl Default for ParseState {
    fn default() -> Self {
        Self::Idle(None)
    }
}

/// A new [`ParseInput`] asks for a parse. (A new [`SyntaxTree`] needs no
/// bump: it has parsed nothing yet.)
pub(crate) fn bump_input_version(
    inserted: On<Insert<ParseInput>>,
    mut targets: Query<&mut SyntaxTree, With<ParseInput>>,
) {
    if let Ok(mut syntax) = targets.get_mut(inserted.event().entity) {
        let syntax = syntax.bypass_change_detection();
        syntax.input_version = syntax.input_version.wrapping_add(1);
    }
}

/// A parse target lost a part `parse_dirty` needs: drop its running parse
/// (the task is cancelled when dropped) and its [`Parsing`] marker.
pub(crate) fn abandon_parse_on_remove<C: Component>(
    removed: On<Remove<C>>,
    mut targets: Query<(&mut ParseState, Option<&mut SyntaxTree>), With<Parsing>>,
    mut commands: Commands,
) {
    let entity = removed.event().entity;
    let Ok((mut state, syntax)) = targets.get_mut(entity) else {
        return;
    };
    *state = ParseState::Idle(None);
    if let Some(mut syntax) = syntax {
        syntax.bypass_change_detection().abandon_parse();
    }
    commands.entity(entity).try_remove::<Parsing>();
}

pub(crate) fn parse_dirty(
    mut commands: Commands,
    mut targets: Query<(
        Entity,
        &TreeSitterGrammar,
        &ParseInput,
        &mut SyntaxTree,
        &mut ParseState,
    )>,
) {
    for (entity, grammar_comp, input, mut syntax, mut state) in targets.iter_mut() {
        match &mut *state {
            ParseState::Idle(ref mut stored_parser) => {
                let source_version = syntax.input_version;
                if Some(source_version) == syntax.content_version
                    || Some(source_version) == syntax.failed_version
                {
                    continue;
                }

                let parser = match stored_parser.take() {
                    Some(p) => p,
                    None => match build_parser(&grammar_comp.grammar) {
                        Some(p) => p,
                        None => {
                            warn!(
                                "tree-sitter: can't build a parser for {entity}'s grammar \
                                 (ABI mismatch?); not parsing this version"
                            );
                            let syntax = syntax.bypass_change_detection();
                            syntax.start_parse();
                            syntax.fail_parse(source_version);
                            continue;
                        }
                    },
                };

                let rope = input.0.clone();
                let (cached_tree, dirty_rows) = syntax.bypass_change_detection().start_parse();
                let task = AsyncComputeTaskPool::get()
                    .spawn(async move { parse_tree_async(parser, rope, cached_tree) });

                *state = ParseState::InFlight {
                    task,
                    content_version: source_version,
                    dirty_rows,
                };
                commands.entity(entity).try_insert(Parsing);
            }
            ParseState::InFlight {
                task,
                content_version,
                dirty_rows,
            } => {
                let Some((tree, parser)) = check_ready(task) else {
                    continue;
                };

                let content_version = *content_version;
                let dirty_rows = *dirty_rows;
                *state = ParseState::Idle(Some(parser));
                commands.entity(entity).try_remove::<Parsing>();

                if let Some(tree) = tree {
                    let changed = syntax.finish_parse(tree, content_version, dirty_rows);
                    commands.trigger(SyntaxTreeUpdated {
                        entity,
                        changed_rows: changed.map(|(lo, hi)| lo..hi.saturating_add(1)),
                    });
                } else {
                    warn!("tree-sitter: parsing {entity}'s text failed; keeping its old tree");
                    syntax.bypass_change_detection().fail_parse(content_version);
                }
            }
        }
    }
}

fn parse_tree_async(
    mut parser: ts::Parser,
    rope: Rope,
    cached_tree: Option<ts::Tree>,
) -> (Option<ts::Tree>, ts::Parser) {
    let mut reader = RopeReader::new(&rope);
    let mut callback =
        |byte_offset: usize, _position: ts::Point| -> &[u8] { reader.read(byte_offset) };

    let tree = parser.parse_with_options(&mut callback, cached_tree.as_ref(), None);
    (tree, parser)
}

pub fn byte_to_point(rope: &Rope, byte_offset: usize) -> ts::Point {
    let byte_offset = byte_offset.min(rope.len_bytes());
    let char_offset = rope.byte_to_char(byte_offset);
    let line = rope.char_to_line(char_offset);
    let line_start_char = rope.line_to_char(line);
    let line_start_byte = rope.char_to_byte(line_start_char);
    let column_byte = byte_offset - line_start_byte;
    ts::Point::new(line, column_byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert_at_row(row: usize) -> ts::InputEdit {
        ts::InputEdit {
            start_byte: 0,
            old_end_byte: 0,
            new_end_byte: 1,
            start_position: ts::Point::new(row, 0),
            old_end_position: ts::Point::new(row, 0),
            new_end_position: ts::Point::new(row, 1),
        }
    }

    fn parsed(text: &str) -> ts::Tree {
        let mut parser = ts::Parser::new();
        parser
            .set_language(&arborium::lang_rust::language().into())
            .unwrap();
        parser.parse(text, None).unwrap()
    }

    /// An editor with no tree and no parse running (no grammar, say) keeps
    /// nothing per keystroke.
    #[test]
    fn edits_without_a_tree_or_a_parse_are_not_kept() {
        let mut syntax = SyntaxTree::default();
        for _ in 0..10 {
            syntax.edit(insert_at_row(0));
        }
        assert!(syntax.edits.is_empty());
        assert_eq!(syntax.pending_rows, None);
    }

    /// A tree that never re-parses keeps at most `MAX_PENDING_EDITS`, then
    /// asks for a full parse.
    #[test]
    fn pending_edits_are_capped() {
        let mut syntax = SyntaxTree {
            tree: Some(parsed("fn a() {}\n")),
            ..Default::default()
        };
        for _ in 0..MAX_PENDING_EDITS * 3 {
            syntax.edit(insert_at_row(0));
        }
        assert!(syntax.edits.len() <= MAX_PENDING_EDITS);
        assert!(syntax.needs_full_parse);
        assert_eq!(syntax.start_parse().0.map(|_| ()), None);
    }

    /// A failed parse leaves `content_version` alone, isn't retried for the
    /// same version, and makes the next parse a full one (its rows would
    /// otherwise be lost).
    #[test]
    fn a_failed_parse_asks_for_a_full_one() {
        let mut syntax = SyntaxTree {
            tree: Some(parsed("fn a() {}\n")),
            content_version: Some(1),
            ..Default::default()
        };
        syntax.edit(insert_at_row(3));
        let (reused, rows) = syntax.start_parse();
        assert!(reused.is_some());
        assert_eq!(rows, Some((3, 3)));

        syntax.fail_parse(2);
        assert_eq!(syntax.content_version, Some(1));
        assert_eq!(syntax.failed_version, Some(2));
        assert!(syntax.tree.is_some(), "the old tree is kept");

        syntax.edit(insert_at_row(7));
        let (reused, rows) = syntax.start_parse();
        assert!(reused.is_none());
        assert_eq!(rows, None);
    }
}
