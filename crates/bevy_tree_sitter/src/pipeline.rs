//! Component-driven async tree-sitter parsing.

use bevy_ecs::prelude::*;
use bevy_log::warn;
use bevy_tasks::futures::check_ready;
use bevy_tasks::{AsyncComputeTaskPool, Task};
use ropey::Rope;
use std::sync::Arc;

use crate::language::TreeSitterGrammar;
use crate::tree_sitter::{build_parser, RopeReader};
use crate::ts;

/// Buffer interface for the parse pipeline.
pub trait ParseSource: Send + Sync + 'static {
    /// A bump triggers a re-parse.
    fn content_version(&self) -> u64;

    fn snapshot(&self) -> Rope;

    fn apply_edit(&self, _edit: ts::InputEdit) {}
}

/// Not Reflect: wraps `dyn`.
#[derive(Component, Clone)]
pub struct ParseSourceComp(pub Arc<dyn ParseSource>);

impl ParseSourceComp {
    pub fn new<T: ParseSource>(value: T) -> Self {
        Self(Arc::new(value))
    }
}

/// Not Reflect: `ts::Tree` owns FFI-side state.
///
/// Tell the tree about every change to the source text with
/// [`SyntaxTree::edit`] before bumping the source's version; the next parse
/// then reuses the tree and only re-parses what changed. A version bump with
/// no edits reported gets a full parse.
#[derive(Component, Default)]
#[require(ParseState)]
pub struct SyntaxTree {
    pub tree: Option<ts::Tree>,
    pub content_version: u64,
    pub tree_version: u64,
    /// Rows the latest parse changed. `None` means a full rehighlight is
    /// needed.
    pub dirty_rows: Option<(u32, u32)>,
    /// Edits reported since the latest parse started, replayed onto its
    /// result when it lands.
    edits: Vec<ts::InputEdit>,
    /// Rows the edits since the latest parse started touched.
    pending_rows: Option<(u32, u32)>,
    /// An edit since the latest parse started was too big to re-parse
    /// incrementally.
    needs_full_parse: bool,
}

/// An edit replacing or inserting more than this many bytes gets a full
/// re-parse instead of an incremental one.
const HUGE_EDIT_BYTES: usize = 64 * 1024;

impl SyntaxTree {
    /// Records a change to the source text. Call it for every edit, in
    /// order, before the source reports its new version.
    ///
    /// Call it through `bypass_change_detection` to keep `Changed<SyntaxTree>`
    /// meaning "a new tree landed".
    pub fn edit(&mut self, edit: ts::InputEdit) {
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
        self.edits.push(edit);
    }

    pub fn clear(&mut self) {
        self.tree = None;
        self.content_version = 0;
        self.tree_version = self.tree_version.wrapping_add(1);
        self.edits.clear();
        self.pending_rows = None;
        self.needs_full_parse = false;
    }

    /// Starts a parse: the tree to reuse (if the reported edits allow it)
    /// and the rows the parse will change (`None` for all of them).
    fn start_parse(&mut self) -> (Option<ts::Tree>, Option<(u32, u32)>) {
        let reuse = !self.edits.is_empty() && !self.needs_full_parse && self.tree.is_some();
        let rows = self.pending_rows.take();
        self.edits.clear();
        self.needs_full_parse = false;
        if reuse {
            (self.tree.clone(), rows)
        } else {
            (None, None)
        }
    }

    /// Takes a finished parse's tree, replaying the edits reported while
    /// it ran so it matches the text again.
    fn finish_parse(&mut self, mut tree: ts::Tree, content_version: u64, rows: Option<(u32, u32)>) {
        for edit in &self.edits {
            tree.edit(edit);
        }
        self.tree = Some(tree);
        self.content_version = content_version;
        self.tree_version = self.tree_version.wrapping_add(1);
        self.dirty_rows = rows;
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

pub(crate) fn parse_dirty(
    mut targets: Query<(
        Entity,
        &TreeSitterGrammar,
        &ParseSourceComp,
        &mut SyntaxTree,
        &mut ParseState,
    )>,
) {
    for (entity, grammar_comp, source, mut syntax, mut state) in targets.iter_mut() {
        match &mut *state {
            ParseState::Idle(ref mut stored_parser) => {
                let source_version = source.0.content_version();
                if source_version == syntax.content_version {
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
                            syntax.bypass_change_detection().content_version = source_version;
                            continue;
                        }
                    },
                };

                let rope = source.0.snapshot();
                let (cached_tree, dirty_rows) = syntax.bypass_change_detection().start_parse();
                let task = AsyncComputeTaskPool::get()
                    .spawn(async move { parse_tree_async(parser, rope, cached_tree) });

                *state = ParseState::InFlight {
                    task,
                    content_version: source_version,
                    dirty_rows,
                };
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

                if let Some(tree) = tree {
                    syntax.finish_parse(tree, content_version, dirty_rows);
                } else {
                    warn!("tree-sitter: parsing {entity}'s text failed; keeping its old tree");
                    syntax.bypass_change_detection().content_version = content_version;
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
