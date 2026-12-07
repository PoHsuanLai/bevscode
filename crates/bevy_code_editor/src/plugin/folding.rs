//! Code folding: providers fill an editor's [`FoldRanges`]; the editor
//! merges them into [`FoldState`], keeping folded regions folded.
//!
//! Built-in providers, per `Folding::strategy`:
//! - tree-sitter, for an editor with a `SyntaxTree`: the tree is walked on
//!   `AsyncComputeTaskPool` after each parse;
//! - indentation, for the rest: a line folds the following lines indented
//!   further than it.
//!
//! With `FoldingStrategy::Provided` neither runs and the host (or a
//! language-server adapter) fills `FoldRanges`.

use crate::text_view::InstancedText;
use crate::types::*;
use bevy::prelude::*;
use bevy_instanced_text_editor::{shift_line, LineShift, RopeBuffer};

use bevy::tasks::{block_on, futures_lite, AsyncComputeTaskPool, Task};

/// In-flight fold-detection task. Lives on a child entity so the parent's
/// `Changed<FoldState>` doesn't fire on each task spawn/despawn.
#[derive(Component)]
pub(crate) struct FoldDetectTask {
    task: Task<Vec<FoldRange>>,
    /// `SyntaxTree::tree_version` at kick-off; recorded in
    /// [`TreeFoldsVersion`] on completion to single-flight.
    tree_version: usize,
    /// The text the walk ran on. Region line indices are this rope's; if
    /// the buffer no longer matches it the task is stale and is discarded
    /// (`shift_fold_regions_on_edit` has already moved the prior regions).
    /// Compared by content, not a version a replaced `SyntaxTree` resets.
    rope: ropey::Rope,
    /// The editor entity whose `FoldState` this task targets.
    target: Entity,
}

/// The `SyntaxTree` version an editor's [`FoldRanges`] were last found
/// from.
#[derive(Component, Default)]
pub(crate) struct TreeFoldsVersion(Option<usize>);

/// Whether the tree-sitter provider fills this editor's ranges.
fn tree_sitter_provides(folding: &crate::settings::Folding) -> bool {
    folding.enabled && folding.strategy == crate::settings::FoldingStrategy::Auto
}

/// Spawn an async fold-detection task whenever an editor's `SyntaxTree`
/// produces a fresher version than the one its [`FoldRanges`] came from. The walk happens on `AsyncComputeTaskPool`; the apply
/// step ([`apply_fold_detect_tasks`]) writes the result back on the
/// main thread, preserving prior `is_folded` flags.
///
/// Single-flight per editor: while a task is in flight for `entity`, no
/// other is spawned. Every editor is checked each frame against the tree
/// version its ranges came from, so a tree that arrived during a walk, or
/// a walk discarded because the text moved on, is detected again once the
/// task lands.
type FoldDetectQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static TreeFoldsVersion>,
        &'static InstancedText<RopeBuffer>,
        &'static bevy_tree_sitter::SyntaxTree,
        &'static crate::settings::Folding,
    ),
    With<CodeEditor>,
>;

pub(crate) fn spawn_fold_detect_tasks(
    mut commands: Commands,
    editor_query: FoldDetectQuery,
    in_flight: Query<&FoldDetectTask>,
) {
    let busy: std::collections::HashSet<Entity> = in_flight.iter().map(|t| t.target).collect();

    for (entity, version, buffer, syntax_tree, folding) in editor_query.iter() {
        if !tree_sitter_provides(folding) {
            // Another provider owns the ranges now: detect afresh if this
            // editor comes back to tree-sitter.
            if version.is_some_and(|v| v.0.is_some()) {
                commands.entity(entity).insert(TreeFoldsVersion(None));
            }
            continue;
        }
        if busy.contains(&entity) {
            continue;
        }
        let Some(tree) = syntax_tree.tree() else {
            continue;
        };
        let tree_version = syntax_tree.tree_version() as usize;
        if version.is_some_and(|v| v.0 == Some(tree_version)) {
            continue;
        }

        // Cheap clones: `Tree` is ref-counted FFI-side, `Rope` shares
        // chunks via Arc. Both are `Send + 'static`, suitable for the
        // worker.
        let tree_clone = tree.clone();
        let rope = buffer.rope().clone();
        let rope_clone = rope.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move {
            let mut ranges: Vec<FoldRange> = Vec::new();
            let root = tree_clone.root_node();
            collect_foldable_regions(&root, &rope_clone, &mut ranges, false);
            ranges.sort_by_key(|r| r.start_line);
            ranges
        });

        commands.spawn((
            FoldDetectTask {
                task,
                tree_version,
                rope,
                target: entity,
            },
            ChildOf(entity),
        ));
    }
}

/// Poll in-flight `FoldDetectTask`s; write a finished one's ranges into
/// the editor's [`FoldRanges`] (unless the text changed meanwhile) and
/// despawn the task entity.
pub(crate) fn apply_fold_detect_tasks(
    mut commands: Commands,
    mut tasks: Query<(Entity, &mut FoldDetectTask)>,
    mut editors: Query<
        (
            &mut FoldRanges,
            &crate::settings::Folding,
            &InstancedText<RopeBuffer>,
        ),
        With<CodeEditor>,
    >,
) {
    for (task_entity, mut task) in tasks.iter_mut() {
        let Some(ranges) = block_on(futures_lite::future::poll_once(&mut task.task)) else {
            continue;
        };
        commands.entity(task_entity).despawn();
        let Ok((mut fold_ranges, folding, buffer)) = editors.get_mut(task.target) else {
            continue;
        };
        // Line indices are the snapshot's: if the text was edited since,
        // `shift_fold_regions_on_edit` has already moved the regions and the
        // next tick detects again against the current text.
        if *buffer.rope() != task.rope || !tree_sitter_provides(folding) {
            continue;
        }
        commands
            .entity(task.target)
            .insert(TreeFoldsVersion(Some(task.tree_version)));
        fold_ranges.set_if_neq(FoldRanges(ranges));
    }
}

/// The indentation provider: for an editor without a `SyntaxTree` under
/// `FoldingStrategy::Auto`, or any editor under `Indentation`, refill
/// [`FoldRanges`] whenever its text or settings change.
#[allow(clippy::type_complexity)]
pub(crate) fn find_indentation_folds(
    mut trees_removed: RemovedComponents<bevy_tree_sitter::SyntaxTree>,
    mut editors: Query<
        (
            Entity,
            Ref<InstancedText<RopeBuffer>>,
            Ref<crate::settings::Folding>,
            Ref<crate::settings::Indentation>,
            Has<bevy_tree_sitter::SyntaxTree>,
            &mut FoldRanges,
        ),
        With<CodeEditor>,
    >,
) {
    use crate::settings::FoldingStrategy;
    // An editor that lost its grammar falls back to indentation now.
    let lost_tree: bevy::platform::collections::HashSet<Entity> = trees_removed.read().collect();
    for (entity, buffer, folding, indentation, has_tree, mut ranges) in &mut editors {
        if !buffer.is_changed()
            && !folding.is_changed()
            && !indentation.is_changed()
            && !lost_tree.contains(&entity)
        {
            continue;
        }
        let provides = folding.enabled
            && match folding.strategy {
                FoldingStrategy::Indentation => true,
                FoldingStrategy::Auto => !has_tree,
                FoldingStrategy::Provided => false,
            };
        if provides {
            let found =
                indentation_fold_ranges(buffer.rope(), indentation.tab_size.max(1) as usize);
            ranges.set_if_neq(FoldRanges(found));
        }
    }
}

/// The ranges an indentation outline gives: each non-blank line folds the
/// lines after it that are indented further, up to the last such non-blank
/// line (blank lines inside count, trailing ones don't). Sorted by start.
pub fn indentation_fold_ranges(rope: &ropey::Rope, tab_size: usize) -> Vec<FoldRange> {
    let mut ranges = Vec::new();
    // Open lines, innermost last: (line, indent).
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut last_text_line = 0;
    let close =
        |open: &mut Vec<(usize, usize)>, below: usize, end: usize, ranges: &mut Vec<FoldRange>| {
            while open.last().is_some_and(|&(_, indent)| indent >= below) {
                let (start, _) = open.pop().unwrap();
                if end > start {
                    ranges.push(FoldRange {
                        start_line: start,
                        end_line: end,
                        kind: FoldKind::Block,
                    });
                }
            }
        };
    for (line, text) in rope.lines().enumerate() {
        let Some(indent) = indent_width(text, tab_size) else {
            continue;
        };
        close(&mut open, indent, last_text_line, &mut ranges);
        open.push((line, indent));
        last_text_line = line;
    }
    close(&mut open, 0, last_text_line, &mut ranges);
    ranges.sort_by_key(|r| r.start_line);
    ranges
}

/// Columns of leading whitespace (tabs to the next multiple of
/// `tab_size`), or `None` for a blank line.
fn indent_width(line: ropey::RopeSlice, tab_size: usize) -> Option<usize> {
    let mut width = 0;
    for c in line.chars() {
        match c {
            ' ' => width += 1,
            '\t' => width += tab_size - width % tab_size,
            '\n' | '\r' => return None,
            _ => return Some(width),
        }
    }
    None
}

/// Merge a changed [`FoldRanges`] into [`FoldState`]: a region that still
/// exists (same lines) keeps whether it's folded; imports start folded the
/// first time when `Folding::imports_by_default`; at most
/// `Folding::max_regions` are kept.
#[allow(clippy::type_complexity)]
pub(crate) fn apply_fold_ranges(
    mut editors: Query<
        (
            &FoldRanges,
            &mut FoldState,
            &crate::settings::Folding,
            &crate::settings::Indentation,
            &InstancedText<RopeBuffer>,
        ),
        (
            With<CodeEditor>,
            Or<(
                Changed<FoldRanges>,
                Changed<crate::settings::Folding>,
                Changed<crate::settings::Indentation>,
            )>,
        ),
    >,
) {
    for (ranges, mut fold_state, folding, indentation, buffer) in &mut editors {
        let first = !fold_state.filled;
        let prior: std::collections::HashMap<(usize, usize), bool> = fold_state
            .regions
            .iter()
            .map(|r| ((r.start_line, r.end_line), r.is_folded))
            .collect();
        let rope = buffer.rope();
        let tab_size = indentation.tab_size.max(1) as usize;
        let limit = folding.max_regions as usize;
        let last_line = rope.len_lines().saturating_sub(1);
        let mut regions: Vec<FoldRegion> = ranges
            .iter()
            .map(|r| (r, r.end_line.min(last_line)))
            .filter(|&(r, end_line)| end_line > r.start_line)
            .map(|(r, end_line)| FoldRegion {
                start_line: r.start_line,
                end_line,
                is_folded: prior
                    .get(&(r.start_line, end_line))
                    .copied()
                    .unwrap_or(first && folding.imports_by_default && r.kind == FoldKind::Imports),
                kind: r.kind,
                indent_level: indent_width(rope.line(r.start_line), tab_size).unwrap_or(0)
                    / tab_size,
            })
            .collect();
        regions.sort_by_key(|r| r.start_line);
        if limit > 0 && regions.len() > limit {
            regions.truncate(limit);
        }
        if fold_state.regions != regions {
            fold_state.regions = regions;
        }
        // The first list with something in it counts as the first fill: an
        // editor's ranges start empty until a provider has run.
        if first && !ranges.is_empty() {
            fold_state.bypass_change_detection().filled = true;
        }
    }
}

pub(crate) fn collect_foldable_regions(
    node: &bevy_tree_sitter::ts::Node,
    rope: &ropey::Rope,
    regions: &mut Vec<FoldRange>,
    parent_is_foldable_construct: bool,
) {
    let kind = node.kind();

    let is_foldable_construct = matches!(
        kind,
        // Function-like constructs
        "function_item" | "function_definition" | "function_declaration" |
        "method_definition" | "method_declaration" | "function_expression" |
        "arrow_function" | "lambda" | "closure_expression" |
        // Class-like constructs
        "class_definition" | "class_declaration" | "struct_item" |
        "enum_item" | "interface_declaration" | "trait_item" | "impl_item"
    );

    // Skip block/body direct children of foldable constructs to avoid duplicates.
    let skip_this_node = parent_is_foldable_construct
        && matches!(
            kind,
            "block"
                | "compound_statement"
                | "statement_block"
                | "body"
                | "field_declaration_list"
                | "declaration_list"
                | "enum_variant_list"
        );

    if !skip_this_node {
        if let Some(region) = node_to_fold_region(node, rope) {
            if region.end_line > region.start_line {
                regions.push(region);
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_foldable_regions(&child, rope, regions, is_foldable_construct);
    }
}

/// Start-of-fold row for a foldable item, skipping leading attribute,
/// annotation, decorator, and doc-comment children. Many tree-sitter
/// grammars attach those as the *first* children of an item, which makes
/// `node.start_position().row` point at the decoration rather than the
/// keyword line a user expects the fold chevron on. Skipping past those
/// children lets the chevron land on the same row LSP-driven editors
/// (which sanitize fold ranges in the server) place it.
fn fold_start_row_skipping_attributes(node: &bevy_tree_sitter::ts::Node) -> usize {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let kind = child.kind();
        let is_decoration = kind.starts_with("attribute")
            || kind.starts_with("annotation")
            || kind.starts_with("decorator")
            || kind == "attributes"
            || kind.ends_with("comment");
        if is_decoration {
            continue;
        }
        return child.start_position().row;
    }
    node.start_position().row
}

pub(crate) fn node_to_fold_region(
    node: &bevy_tree_sitter::ts::Node,
    rope: &ropey::Rope,
) -> Option<FoldRange> {
    let kind = node.kind();

    let fold_kind = match kind {
        "function_item"
        | "function_definition"
        | "function_declaration"
        | "method_definition"
        | "method_declaration"
        | "function_expression"
        | "arrow_function"
        | "lambda"
        | "closure_expression" => Some(FoldKind::Function),

        "class_definition"
        | "class_declaration"
        | "struct_item"
        | "enum_item"
        | "interface_declaration"
        | "trait_item"
        | "impl_item" => Some(FoldKind::Class),

        "block" | "compound_statement" | "statement_block" | "if_expression" | "if_statement"
        | "match_expression" | "switch_statement" | "for_statement" | "for_expression"
        | "while_statement" | "while_expression" | "loop_expression" | "try_statement"
        | "catch_clause" | "finally_clause" => Some(FoldKind::Block),

        "use_declaration" | "import_statement" | "import_declaration" => Some(FoldKind::Imports),

        "comment" | "block_comment" | "line_comment" | "doc_comment" => Some(FoldKind::Comment),

        "string_literal" | "raw_string_literal" | "template_string" => Some(FoldKind::Literal),

        "region" | "preproc_region" => Some(FoldKind::Region),

        "array" | "array_expression" | "object" | "object_expression" | "struct_expression"
        | "tuple_expression" => Some(FoldKind::Other),

        _ => None,
    };

    fold_kind.and_then(|kind| {
        let start_line = fold_start_row_skipping_attributes(node);
        let end_line = node.end_position().row;

        let line_count = rope.len_lines();
        if start_line >= line_count || end_line >= line_count {
            return None;
        }

        Some(FoldRange {
            start_line,
            end_line,
            kind,
        })
    })
}

/// Apply each edit's row delta to the edited editor's `FoldState.regions` so the
/// regions track buffer-line indices through edits. Without this, an edit
/// that inserts or removes newlines leaves region indices pointing at lines
/// that have shifted, and any folded region hides the wrong rows until the
/// async fold-detect pass lands a fresh region list.
pub(crate) fn shift_fold_regions_on_edit(
    trigger: On<bevy_instanced_text_editor::OnEdit>,
    mut editors: Query<&mut FoldState, With<CodeEditor>>,
) {
    let deltas = &trigger.event().edits;
    if let Ok(mut fold_state) = editors.get_mut(trigger.event().entity) {
        if fold_state.regions.is_empty() {
            return;
        }
        let mut touched = false;
        let mut drop_indices: Vec<usize> = Vec::new();
        for delta in deltas {
            let start_row = delta.start_position.row as usize;
            for (i, region) in fold_state
                .bypass_change_detection()
                .regions
                .iter_mut()
                .enumerate()
            {
                let start_shift = shift_line(region.start_line as u32, delta);
                let end_shift = shift_line(region.end_line as u32, delta);
                match (start_shift, end_shift) {
                    (LineShift::Unchanged, LineShift::Unchanged) => {}
                    (LineShift::Deleted, _) | (_, LineShift::Deleted)
                        if region.end_line == region.start_line =>
                    {
                        drop_indices.push(i);
                        touched = true;
                    }
                    (LineShift::Deleted, _) => {
                        // Start row gone; collapse the region to the edit's
                        // start row (which is the last surviving line before
                        // the deletion) and let the end follow.
                        region.start_line = start_row;
                        region.end_line = match end_shift {
                            LineShift::Moved(r) => (r as usize).max(start_row),
                            LineShift::Deleted => start_row,
                            LineShift::Unchanged => region.end_line,
                        };
                        touched = true;
                    }
                    (_, LineShift::Deleted) => {
                        // End row gone; clamp to the edit's start row.
                        if let LineShift::Moved(r) = start_shift {
                            region.start_line = r as usize;
                        }
                        region.end_line = start_row.max(region.start_line);
                        touched = true;
                    }
                    (start, end) => {
                        if let LineShift::Moved(r) = start {
                            region.start_line = r as usize;
                            touched = true;
                        }
                        if let LineShift::Moved(r) = end {
                            region.end_line = (r as usize).max(region.start_line);
                            touched = true;
                        }
                    }
                }
            }
            if !drop_indices.is_empty() {
                drop_indices.sort_unstable_by(|a, b| b.cmp(a));
                for i in drop_indices.drain(..) {
                    fold_state.bypass_change_detection().regions.remove(i);
                }
            }
        }
        if touched {
            fold_state.set_changed();
        }
    }
}

pub struct FoldingPlugin;

impl Plugin for FoldingPlugin {
    fn build(&self, _app: &mut App) {
        _app.register_type::<crate::types::goto_line::GotoLineState>()
            .register_type::<crate::types::goto_line::GotoLineField>()
            .register_type::<crate::types::fold::FoldState>();
        _app.register_type::<crate::types::fold::FoldKind>()
            .register_type::<crate::types::fold::FoldRegion>();

        _app.register_type::<crate::types::fold::FoldRange>()
            .register_type::<crate::types::fold::FoldRanges>()
            .register_type::<crate::settings::FoldingStrategy>();
        _app.add_observer(shift_fold_regions_on_edit);
        _app.add_systems(
            Update,
            (
                spawn_fold_detect_tasks,
                apply_fold_detect_tasks,
                find_indentation_folds,
                apply_fold_ranges,
            )
                .chain()
                .in_set(super::ApplyStateSet),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Folding, FoldingStrategy};

    fn lines(text: &str) -> Vec<(usize, usize)> {
        indentation_fold_ranges(&ropey::Rope::from_str(text), 4)
            .into_iter()
            .map(|r| (r.start_line, r.end_line))
            .collect()
    }

    #[test]
    fn a_line_folds_the_lines_indented_under_it() {
        assert_eq!(
            lines("def f():\n    a\n    if x:\n        b\n    c\nd\n"),
            [(0, 4), (2, 3)]
        );
    }

    #[test]
    fn blank_lines_inside_count_but_trailing_ones_dont() {
        assert_eq!(lines("a:\n    b\n\n    c\n\n\nd\n"), [(0, 3)]);
        assert_eq!(lines("a:\n    b\n\n"), [(0, 1)]);
    }

    #[test]
    fn tabs_indent_to_the_next_tab_stop() {
        assert_eq!(lines("a\n\tb\n  \tc\nd\n"), [(0, 2)]);
    }

    #[test]
    fn flat_text_has_nothing_to_fold() {
        assert!(lines("a\nb\n\nc").is_empty());
    }

    fn app_with(text: &str) -> (App, Entity) {
        let mut app = App::new();
        app.add_systems(Update, (find_indentation_folds, apply_fold_ranges).chain());
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            ))
            .id();
        app.update();
        (app, editor)
    }

    fn regions(app: &App, editor: Entity) -> Vec<(usize, usize, bool)> {
        let state = app.world().get::<FoldState>(editor).unwrap();
        state
            .regions
            .iter()
            .map(|r| (r.start_line, r.end_line, r.is_folded))
            .collect()
    }

    #[test]
    fn an_editor_without_a_grammar_folds_by_indentation() {
        let (app, editor) = app_with("a:\n    b\nc\n");
        assert_eq!(regions(&app, editor), [(0, 1, false)]);
    }

    #[test]
    fn a_region_that_still_exists_stays_folded() {
        let (mut app, editor) = app_with("a:\n    b\nc:\n    d\n");
        app.world_mut()
            .get_mut::<FoldState>(editor)
            .unwrap()
            .fold_at_line(2);
        // A new list with the same region (and one less).
        app.world_mut()
            .entity_mut(editor)
            .insert(FoldRanges(vec![FoldRange {
                start_line: 2,
                end_line: 3,
                kind: FoldKind::Block,
            }]));
        app.update();
        assert_eq!(regions(&app, editor), [(2, 3, true)]);
    }

    #[test]
    fn imports_fold_by_default_only_the_first_time() {
        let mut app = App::new();
        app.add_systems(Update, apply_fold_ranges);
        let imports = |start| FoldRange {
            start_line: start,
            end_line: start + 1,
            kind: FoldKind::Imports,
        };
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(
                    "use a;\nuse b;\n\nuse c;\nuse d;\n",
                )),
                Folding {
                    imports_by_default: true,
                    strategy: FoldingStrategy::Provided,
                    ..default()
                },
                FoldRanges(vec![imports(0)]),
            ))
            .id();
        app.update();
        assert_eq!(regions(&app, editor), [(0, 1, true)]);
        app.world_mut()
            .entity_mut(editor)
            .insert(FoldRanges(vec![imports(0), imports(3)]));
        app.update();
        assert_eq!(regions(&app, editor), [(0, 1, true), (3, 4, false)]);
    }

    #[test]
    fn imports_fold_by_default_when_ranges_arrive_after_an_empty_start() {
        let mut app = App::new();
        app.add_systems(Update, apply_fold_ranges);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("use a;\nuse b;\n")),
                Folding {
                    imports_by_default: true,
                    strategy: FoldingStrategy::Provided,
                    ..default()
                },
            ))
            .id();
        app.update();
        app.world_mut()
            .entity_mut(editor)
            .insert(FoldRanges(vec![FoldRange {
                start_line: 0,
                end_line: 1,
                kind: FoldKind::Imports,
            }]));
        app.update();
        assert_eq!(regions(&app, editor), [(0, 1, true)]);
    }

    #[test]
    fn a_range_clamped_to_one_line_is_dropped() {
        let mut app = App::new();
        app.add_systems(Update, apply_fold_ranges);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("a\nb\nc\nd")),
                FoldRanges(vec![FoldRange {
                    start_line: 3,
                    end_line: 10,
                    kind: FoldKind::Block,
                }]),
            ))
            .id();
        app.update();
        assert!(regions(&app, editor).is_empty());
    }

    #[test]
    fn lowering_max_regions_re_merges() {
        let (mut app, editor) = app_with("a:\n    b\nc:\n    d\n");
        assert_eq!(regions(&app, editor).len(), 2);
        app.world_mut()
            .get_mut::<Folding>(editor)
            .unwrap()
            .max_regions = 1;
        app.update();
        assert_eq!(regions(&app, editor), [(0, 1, false)]);
    }

    #[test]
    fn an_editor_that_loses_its_grammar_folds_by_indentation() {
        let mut app = App::new();
        app.add_systems(Update, (find_indentation_folds, apply_fold_ranges).chain());
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("a:\n    b\n")),
                bevy_tree_sitter::SyntaxTree::default(),
            ))
            .id();
        app.update();
        assert!(regions(&app, editor).is_empty());
        app.world_mut()
            .entity_mut(editor)
            .remove::<bevy_tree_sitter::SyntaxTree>();
        app.update();
        assert_eq!(regions(&app, editor), [(0, 1, false)]);
    }

    #[test]
    fn leaving_tree_sitter_forgets_the_tree_version() {
        let mut app = App::new();
        app.add_systems(Update, spawn_fold_detect_tasks);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("a\n")),
                bevy_tree_sitter::SyntaxTree::default(),
                TreeFoldsVersion(Some(5)),
                Folding {
                    strategy: FoldingStrategy::Indentation,
                    ..default()
                },
            ))
            .id();
        app.update();
        assert_eq!(app.world().get::<TreeFoldsVersion>(editor).unwrap().0, None);
    }

    /// A walk's ranges are written only while the buffer still holds the
    /// text it walked, whatever happened to versions meanwhile.
    #[test]
    fn a_walk_of_old_text_is_discarded() {
        let mut app = App::new();
        app.add_systems(Update, apply_fold_detect_tasks);
        let pool = AsyncComputeTaskPool::get_or_init(Default::default);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("a:\n    b\n")),
                Folding::default(),
            ))
            .id();
        let range = FoldRange {
            start_line: 0,
            end_line: 1,
            kind: FoldKind::Block,
        };
        let walked = |text: &str| FoldDetectTask {
            task: pool.spawn(async move { vec![range] }),
            tree_version: 1,
            rope: ropey::Rope::from_str(text),
            target: editor,
        };
        let finish = |app: &mut App| {
            for _ in 0..100 {
                app.update();
                if app
                    .world_mut()
                    .query::<&FoldDetectTask>()
                    .iter(app.world())
                    .count()
                    == 0
                {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("the walk never finished");
        };

        app.world_mut().spawn(walked("old text\n"));
        finish(&mut app);
        assert!(app.world().get::<FoldRanges>(editor).unwrap().0.is_empty());

        app.world_mut().spawn(walked("a:\n    b\n"));
        finish(&mut app);
        assert_eq!(app.world().get::<FoldRanges>(editor).unwrap().0, [range]);
    }

    #[test]
    fn provided_ranges_are_left_to_their_provider() {
        let (mut app, editor) = app_with("a:\n    b\n");
        app.world_mut().get_mut::<Folding>(editor).unwrap().strategy = FoldingStrategy::Provided;
        let host = FoldRanges(vec![FoldRange {
            start_line: 0,
            end_line: 1,
            kind: FoldKind::Region,
        }]);
        app.world_mut().entity_mut(editor).insert(host.clone());
        app.world_mut()
            .get_mut::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .set_changed();
        app.update();
        assert_eq!(*app.world().get::<FoldRanges>(editor).unwrap(), host);
    }

    #[test]
    fn auto_leaves_an_editor_with_a_grammar_to_tree_sitter() {
        let mut app = App::new();
        app.add_systems(Update, find_indentation_folds);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("a:\n    b\n")),
                bevy_tree_sitter::SyntaxTree::default(),
            ))
            .id();
        app.update();
        assert!(app.world().get::<FoldRanges>(editor).unwrap().is_empty());
    }
}
