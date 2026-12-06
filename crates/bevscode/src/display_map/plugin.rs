//! `DisplayMapPlugin` — plumbs the editor's fold / syntax / wrap state into
//! the engine's per-frame layout system via plain-data Components.
//!
//! The engine's `produce_layouts` (`bevy_instanced_text::view::layout_produce`)
//! reads `HiddenLines` / `LineStyles` / `TextWrap` Components off each
//! `InstancedText` view and drives layout production itself. This plugin owns:
//!
//! - A startup system that inserts default `HiddenLines` / `LineStyles`
//!   Components on every `CodeEditor` entity.
//! - Three producer systems (`produce_hidden_lines`, `produce_line_styles`,
//!   `sync_layout_wrap`) that recompute each Component when the editor's
//!   domain state changes. They run in [`LayoutSyncSet`], scheduled
//!   `.before(TextLayoutSystems)`.

use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};
use bevy_instanced_text::{
    visible_buffer_range, BufferLine, FormattedSpan, HiddenLines, InstancedText, LineStyles,
    MonoCellWidth, TextLayoutSystems, TextWrap,
};
use bevy_instanced_text_editor::RopeBuffer;
use std::collections::HashSet;

/// Per-buffer-line map in the collection type [`LineStyles`] stores.
type LineMap<V> = bevy::platform::collections::HashMap<BufferLine, V>;

use super::styling::segs_to_runs;
use crate::plugin::syntax_highlighting::EditorSyntaxState;
use crate::settings::{EditorTheme, Indentation, SyntaxColors, Wrapping};
use crate::text_view::CellPx;
use crate::types::CodeEditor;
use crate::types::FoldState;

/// System set for sync systems that update the engine's data Components
/// from editor-domain inputs. Scheduled `.before(TextLayoutSystems)` so the
/// engine's layout system observes this frame's changes.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutSyncSet;

pub struct DisplayMapPlugin;

impl Plugin for DisplayMapPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            Update,
            LayoutSyncSet
                .after(crate::plugin::ApplyStateSet)
                .before(TextLayoutSystems),
        );
        app.configure_sets(
            PostUpdate,
            LayoutSyncSet
                .after(bevy::ui::UiSystems::Layout)
                .before(TextLayoutSystems),
        );
        app.configure_sets(
            Update,
            TextLayoutSystems.in_set(crate::plugin::RenderingSet),
        );

        // Edits are applied and reported in `PostUpdate`; restyle and re-hide
        // lines after that and before layout, so the frame that shows an
        // edit already styles it.
        app.configure_sets(
            PostUpdate,
            LayoutSyncSet.after(bevy_instanced_text_editor::EditorSystems::Emit),
        );
        app.add_observer(collect_line_edits);
        app.add_systems(
            PostUpdate,
            (produce_hidden_lines, produce_line_styles, sync_layout_wrap).in_set(LayoutSyncSet),
        );
    }
}

/// Refresh the `HiddenLines` Component when `FoldState` changes.
///
/// Only writes when the hidden-line set actually differs from the current one.
/// `FoldState` change-detection fires on every async fold-detection completion
/// (which preserves `is_folded` flags across reparses), so without this check
/// every reparse would invalidate `HiddenLines` and cascade into a full
/// `produce_line_styles` rebuild via `Changed<HiddenLines>`.
type ProduceHiddenLinesQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static FoldState, &'static HiddenLines),
    (With<CodeEditor>, Changed<FoldState>),
>;

pub(crate) fn produce_hidden_lines(mut commands: Commands, editors: ProduceHiddenLinesQuery) {
    for (entity, fold_state, hidden) in editors.iter() {
        let mut set = bevy::platform::collections::HashSet::new();
        for region in &fold_state.regions {
            if !region.is_folded {
                continue;
            }
            for line in (region.start_line + 1)..=region.end_line {
                set.insert(BufferLine(line as u32));
            }
        }
        if *hidden.0 != set {
            commands.entity(entity).insert(HiddenLines::new(set));
        }
    }
}

/// Recompute styled runs for each editor's visible buffer-line window and
/// write them into the entity's `LineStyles` Component.
///
/// On a pure content edit (only `InstancedText<RopeBuffer>` changed), only the lines
/// touched by the edit are re-highlighted and merged into the existing map —
/// unchanged lines keep their cached runs. On any other change (scroll,
/// viewport resize, theme swap, new parse tree, hidden-lines update) the
/// full visible window is rebuilt from scratch.
type ProduceLineStylesEditors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        crate::settings::EditorRenderView,
        Option<&'static TextWrap>,
        Option<&'static HiddenLines>,
        &'static mut EditorSyntaxState,
        Option<&'static bevy_tree_sitter::SyntaxTree>,
        &'static LineStyles,
        &'static EditorTheme,
        &'static SyntaxColors,
        &'static crate::settings::RenderSettings,
    ),
    With<CodeEditor>,
>;

type FullRebuildChangedQuery<'w, 's> = Query<
    'w,
    's,
    Entity,
    (
        With<CodeEditor>,
        Or<(
            Changed<ScrollPosition>,
            Changed<ComputedNode>,
            Changed<HiddenLines>,
            Changed<EditorTheme>,
            Changed<SyntaxColors>,
        )>,
    ),
>;

type SyntaxTreeChangedQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static bevy_tree_sitter::SyntaxTree),
    (With<CodeEditor>, Changed<bevy_tree_sitter::SyntaxTree>),
>;

/// The lines of an editor whose styles are stale, and the edits since
/// `produce_line_styles` last restyled it (filled from
/// [`OnEdit`](bevy_instanced_text_editor::OnEdit) and syntax-tree changes).
/// `None`: nothing is stale.
#[derive(Component, Default, Debug)]
pub(crate) struct StaleLineStyles(Option<StaleLines>);

#[derive(Debug, Clone, Default, PartialEq)]
struct StaleLines {
    /// The stale buffer rows, inclusive; `None` restyles the whole window
    /// (and `edits` is then empty: a full restyle doesn't shift keys).
    rows: Option<(u32, u32)>,
    edits: Vec<bevy_instanced_text_editor::ByteEdit>,
}

impl StaleLineStyles {
    /// Widen the stale rows by `rows` (`None`: everything) and, while the
    /// restyle can still be incremental, record `edit`.
    fn mark(
        &mut self,
        rows: Option<(u32, u32)>,
        edit: Option<bevy_instanced_text_editor::ByteEdit>,
    ) {
        let Some(stale) = self.0.as_mut() else {
            self.0 = Some(StaleLines {
                rows,
                edits: edit.into_iter().collect(),
            });
            return;
        };
        match (stale.rows.as_mut(), rows) {
            (Some((lo, hi)), Some((new_lo, new_hi))) => {
                *lo = (*lo).min(new_lo);
                *hi = (*hi).max(new_hi);
                stale.edits.extend(edit);
            }
            // Once the whole window is stale the edits no longer matter.
            _ => *stale = StaleLines::default(),
        }
    }
}

pub(crate) fn collect_line_edits(
    trigger: On<bevy_instanced_text_editor::OnEdit>,
    mut editors: Query<&mut StaleLineStyles, With<CodeEditor>>,
) {
    let event = trigger.event();
    if let Ok(mut stale) = editors.get_mut(event.entity) {
        for delta in event.edits.iter().cloned() {
            let rows = Some((delta.start_position.row, delta.new_end_position.row));
            stale.mark(rows, Some(delta));
        }
    }
}

pub(crate) fn produce_line_styles(
    mut commands: Commands,
    mut editors: ProduceLineStylesEditors,
    content_changed: Query<Entity, (With<CodeEditor>, Changed<InstancedText<RopeBuffer>>)>,
    full_rebuild_changed: FullRebuildChangedQuery,
    syntax_tree_changed: SyntaxTreeChangedQuery,
    mut stale_styles: Query<&mut StaleLineStyles, With<CodeEditor>>,
) {
    let _span = bevy::prelude::info_span!("produce_line_styles").entered();
    for (entity, syntax_tree) in syntax_tree_changed.iter() {
        if let Ok(mut stale) = stale_styles.get_mut(entity) {
            stale.mark(syntax_tree.dirty_rows, None);
        }
    }

    let full_rebuild: HashSet<Entity> = full_rebuild_changed.iter().collect();
    let content_only: HashSet<Entity> = content_changed.iter().collect();
    let syntax_changed: HashSet<Entity> = syntax_tree_changed.iter().map(|(e, _)| e).collect();

    let any_dirty =
        !full_rebuild.is_empty() || !content_only.is_empty() || !syntax_changed.is_empty();
    if !any_dirty {
        for mut stale in &mut stale_styles {
            if stale.0.is_some() {
                stale.0 = None;
            }
        }
        return;
    }

    for (
        entity,
        rv,
        wrap,
        hidden,
        mut syntax,
        syntax_tree,
        line_styles,
        theme,
        syntax_theme,
        render,
    ) in editors.iter_mut()
    {
        let needs_full = full_rebuild.contains(&entity);
        let needs_content = content_only.contains(&entity);
        let needs_syntax = syntax_changed.contains(&entity);
        if !needs_full && !needs_content && !needs_syntax {
            continue;
        }

        let m = rv.metrics();
        let wrap = wrap.copied().unwrap_or_default();
        let visible = visible_buffer_range(
            &**rv.buffer,
            bevy_instanced_text::ViewportScroll {
                scroll_y: rv.scroll.y,
                viewport_height: m.viewport_height,
                text_area_top: m.text_area_top,
                line_height: m.line_height,
                char_width: m.char_width,
            },
            wrap,
            hidden,
        );
        if visible.start >= visible.end {
            commands
                .entity(entity)
                .insert(LineStyles::new(LineMap::default()));
            syntax.covered = 0..0;
            if let Ok(mut stale) = stale_styles.get_mut(entity) {
                stale.0 = None;
            }
            continue;
        }

        let total_lines = rv.buffer.len_lines();

        // Extend the highlight window past the engine's render window so
        // `by_line` stays warm across small scroll deltas — same idea as
        // Zed's syntax-cache margin: render tight, cache wide.
        const HIGHLIGHT_LOOKAHEAD_LINES: usize = 64;
        let range = visible.start.saturating_sub(HIGHLIGHT_LOOKAHEAD_LINES)
            ..visible
                .end
                .saturating_add(HIGHLIGHT_LOOKAHEAD_LINES)
                .min(total_lines);

        let stale = stale_styles
            .get_mut(entity)
            .ok()
            .and_then(|mut stale| stale.0.take());
        let (dirty_range, pending_deltas) = match stale {
            Some(stale) if !needs_full => (stale.rows, stale.edits),
            _ => (None, Vec::new()),
        };

        let highlight_lines: Box<dyn Iterator<Item = usize>> = match dirty_range {
            Some((dirty_start, dirty_end)) => {
                let lo = (dirty_start as usize).max(range.start).min(range.end);
                let hi = (dirty_end as usize + 1).min(range.end);
                Box::new(lo..hi)
            }
            None => Box::new(range.start..range.end),
        };

        let is_incremental = dirty_range.is_some();
        let mut shifted_keys = false;
        let mut by_line: LineMap<Vec<FormattedSpan>> = if !is_incremental {
            LineMap::default()
        } else {
            let mut map = (*line_styles.by_line).clone();
            for delta in &pending_deltas {
                if delta.old_end_position.row != delta.new_end_position.row {
                    shifted_keys = true;
                }
                shift_by_line(&mut map, delta);
            }
            map
        };

        let new_covered = if !is_incremental {
            range.start as u32..range.end as u32
        } else {
            let old = &syntax.covered;
            old.start.min(range.start as u32)..old.end.max(range.end as u32)
        };

        let mut batch: Vec<(usize, String)> = Vec::new();
        for buffer_line in highlight_lines {
            if buffer_line >= total_lines {
                break;
            }
            if let Some(h) = hidden {
                if !h.is_visible(buffer_line as u32) {
                    by_line.remove(&BufferLine(buffer_line as u32));
                    continue;
                }
            }
            let line_text: String = rv.buffer.line(buffer_line).to_string();
            let capped = if render.stop_rendering_line_after > 0 {
                let cap = render.stop_rendering_line_after as usize;
                if line_text.chars().count() > cap {
                    let mut s = String::with_capacity(cap);
                    for (i, ch) in line_text.chars().enumerate() {
                        if i >= cap {
                            break;
                        }
                        s.push(ch);
                    }
                    if line_text.ends_with('\n') {
                        s.push('\n');
                    }
                    s
                } else {
                    line_text
                }
            } else {
                line_text
            };
            batch.push((buffer_line, capped));
        }

        let mut map_changed = false;

        if let Some(h) = hidden {
            for &(li, _) in &batch {
                if !h.is_visible(li as u32) && by_line.remove(&BufferLine(li as u32)).is_some() {
                    map_changed = true;
                }
            }
        }

        if !batch.is_empty() {
            let line_inputs: Vec<(usize, &str)> = batch
                .iter()
                .map(|(li, line_text)| (rv.buffer.line_to_byte(*li), line_text.as_str()))
                .collect();

            let _hl_span = bevy::prelude::info_span!("highlight_line").entered();
            let per_line_segs = if let Some(st) = syntax_tree {
                syntax.highlight_lines(
                    &line_inputs,
                    st,
                    rv.buffer.rope(),
                    syntax_theme,
                    theme.foreground,
                )
            } else {
                vec![vec![]; batch.len()]
            };
            for (i, (buffer_line, _)) in batch.iter().enumerate() {
                let segs = per_line_segs.get(i).cloned().unwrap_or_default();
                if segs.iter().all(|s| s.text.trim().is_empty()) {
                    if by_line.remove(&BufferLine(*buffer_line as u32)).is_some() {
                        map_changed = true;
                    }
                } else {
                    by_line.insert(BufferLine(*buffer_line as u32), segs_to_runs(&segs));
                    map_changed = true;
                }
            }
        }

        let covered_changed = syntax.covered != new_covered;
        if map_changed || covered_changed || shifted_keys || !is_incremental {
            commands.entity(entity).insert(LineStyles::new(by_line));
            syntax.covered = new_covered;
        }
    }
}

/// Relocate `by_line` keys across a [`ByteEdit`](bevy_instanced_text_editor::ByteEdit). Keys whose lines were
/// deleted are dropped; keys whose lines moved are re-keyed. Routes every
/// row through [`bevy_instanced_text_editor::shift_line`] so the line-shift
/// semantics stay in one place.
pub(crate) fn shift_by_line<V>(map: &mut LineMap<V>, delta: &bevy_instanced_text_editor::ByteEdit) {
    use bevy_instanced_text_editor::{shift_line, LineShift};
    let mut to_remove: Vec<BufferLine> = Vec::new();
    let mut to_insert: Vec<(BufferLine, V)> = Vec::new();
    let keys: Vec<BufferLine> = map.keys().copied().collect();
    for key in keys {
        match shift_line(key.0, delta) {
            LineShift::Unchanged => {}
            LineShift::Deleted => {
                to_remove.push(key);
            }
            LineShift::Moved(new_key) => {
                if let Some(val) = map.remove(&key) {
                    to_insert.push((BufferLine(new_key), val));
                }
            }
        }
    }
    for k in to_remove {
        map.remove(&k);
    }
    for (k, v) in to_insert {
        map.insert(k, v);
    }
}

type SyncLayoutWrapQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static MonoCellWidth,
        &'static mut TextWrap,
        &'static mut TextLayout,
        &'static Wrapping,
        &'static Indentation,
    ),
    With<CodeEditor>,
>;

/// Refresh `TextWrap` and the `TextLayout` line breaking from `Wrapping` +
/// `Indentation`.
pub(crate) fn sync_layout_wrap(mut editors: SyncLayoutWrapQuery) {
    for (computed, mono, mut wrap, mut layout, wrapping, indentation) in editors.iter_mut() {
        let char_width = mono.px();
        let wrap_enabled = !matches!(wrapping.word_wrap, crate::settings::WordWrapMode::Off);
        let width: Option<f32> = if wrap_enabled {
            let inv = computed.inverse_scale_factor();
            let viewport_text_w = (computed.size().x * inv
                - computed.content_inset().min_inset.x * inv)
                .max(char_width);
            let budget = match wrapping.word_wrap {
                crate::settings::WordWrapMode::WordWrapColumn
                | crate::settings::WordWrapMode::Bounded => {
                    (wrapping.word_wrap_column as f32) * char_width
                }
                _ => viewport_text_w,
            };
            Some(budget.max(char_width))
        } else {
            None
        };
        let indent_px = if wrap_enabled
            && !matches!(
                wrapping.wrapping_indent,
                crate::settings::WrappingIndent::None
            ) {
            indentation.tab_size as f32 * char_width
        } else {
            0.0
        };
        let next = TextWrap { width, indent_px };
        if *wrap != next {
            *wrap = next;
        }
        // Soft wrap off maps onto Bevy's no-wrap line breaking.
        let linebreak = if wrap_enabled {
            LineBreak::WordBoundary
        } else {
            LineBreak::NoWrap
        };
        if layout.linebreak != linebreak {
            layout.linebreak = linebreak;
        }
    }
}

#[cfg(test)]
mod shift_tests {
    use super::shift_by_line;
    use bevy_instanced_text::BufferLine;
    use bevy_instanced_text_editor::{ByteEdit, EditPoint};

    type LineMap<V> = super::LineMap<V>;

    fn map_from(pairs: &[(u32, &'static str)]) -> LineMap<&'static str> {
        pairs.iter().map(|&(k, v)| (BufferLine(k), v)).collect()
    }

    fn delta(start_row: u32, old_end_row: u32, new_end_row: u32) -> ByteEdit {
        ByteEdit {
            start_byte: 0,
            old_end_byte: 0,
            new_end_byte: 0,
            start_char: 0,
            old_end_char: 0,
            new_end_char: 0,
            removed: String::new(),
            inserted: String::new(),
            start_position: EditPoint {
                row: start_row,
                column_byte: 0,
            },
            old_end_position: EditPoint {
                row: old_end_row,
                column_byte: 0,
            },
            new_end_position: EditPoint {
                row: new_end_row,
                column_byte: 0,
            },
        }
    }

    /// Backspace at the start of row 2 joins rows 1 and 2. Row 2 vanishes;
    /// row 3 slides down to become row 2. Row 0 must remain untouched.
    #[test]
    fn delete_newline_at_start_of_row_2_does_not_clobber_row_0() {
        let mut map = map_from(&[(0, "line0"), (1, "line1"), (2, "line2")]);
        shift_by_line(&mut map, &delta(1, 2, 1));
        assert_eq!(
            map.get(&BufferLine(0)).copied(),
            Some("line0"),
            "row 0 must be preserved"
        );
        assert!(
            !map.contains_key(&BufferLine(2)),
            "row 2 must be dropped after merge"
        );
    }

    /// Same shape, but deeper in the buffer.
    #[test]
    fn delete_newline_far_from_start_only_shifts_trailing_rows() {
        let mut map = map_from(&[(0, "a"), (1, "b"), (2, "c"), (3, "d"), (4, "e")]);
        shift_by_line(&mut map, &delta(2, 3, 2));
        assert_eq!(map.get(&BufferLine(0)).copied(), Some("a"));
        assert_eq!(map.get(&BufferLine(1)).copied(), Some("b"));
        assert!(!map.contains_key(&BufferLine(4)));
        assert_eq!(map.get(&BufferLine(3)).copied(), Some("e"));
    }

    /// Deleting 2 consecutive newlines (e.g. selecting `\n\n` and pressing
    /// backspace) drops two rows.
    #[test]
    fn multi_line_delete_drops_correct_rows() {
        let mut map = map_from(&[(0, "a"), (1, "b"), (2, "c"), (3, "d"), (4, "e")]);
        shift_by_line(&mut map, &delta(1, 3, 1));
        assert_eq!(map.get(&BufferLine(0)).copied(), Some("a"));
        assert!(!map.contains_key(&BufferLine(3)));
        assert!(!map.contains_key(&BufferLine(4)));
        assert_eq!(map.get(&BufferLine(2)).copied(), Some("e"));
    }

    /// Enter at end of row 0 splits it into rows 0 and 1; existing rows shift up.
    #[test]
    fn insert_newline_shifts_trailing_rows_up() {
        let mut map = map_from(&[(0, "first"), (1, "second"), (2, "third")]);
        shift_by_line(&mut map, &delta(0, 0, 1));
        assert_eq!(map.get(&BufferLine(0)).copied(), Some("first"));
        assert_eq!(map.get(&BufferLine(2)).copied(), Some("second"));
        assert_eq!(map.get(&BufferLine(3)).copied(), Some("third"));
    }

    /// Same-row edit (typing a character) is a no-op for line keys.
    #[test]
    fn same_row_edit_is_noop() {
        let original = map_from(&[(0, "a"), (1, "b"), (2, "c")]);
        let mut map = original.clone();
        shift_by_line(&mut map, &delta(1, 1, 1));
        assert_eq!(map, original);
    }
}

#[cfg(test)]
mod stale_line_styles_tests {
    use super::*;
    use bevy_instanced_text_editor::{ByteEdit, EditPoint};

    fn edit(row: u32) -> ByteEdit {
        let at = EditPoint {
            row,
            column_byte: 0,
        };
        ByteEdit {
            start_byte: 0,
            old_end_byte: 0,
            new_end_byte: 1,
            start_position: at,
            old_end_position: at,
            new_end_position: at,
            start_char: 0,
            old_end_char: 0,
            new_end_char: 1,
            removed: String::new(),
            inserted: "x".into(),
        }
    }

    #[test]
    fn marks_widen_the_rows_and_keep_the_edits() {
        let mut stale = StaleLineStyles::default();
        stale.mark(Some((5, 6)), Some(edit(5)));
        stale.mark(Some((2, 3)), Some(edit(2)));
        stale.mark(Some((4, 9)), None);
        assert_eq!(
            stale.0,
            Some(StaleLines {
                rows: Some((2, 9)),
                edits: vec![edit(5), edit(2)],
            })
        );
    }

    #[test]
    fn a_whole_window_mark_drops_the_edits_and_stays_whole() {
        let mut stale = StaleLineStyles::default();
        stale.mark(Some((1, 1)), Some(edit(1)));
        stale.mark(None, None);
        assert_eq!(stale.0, Some(StaleLines::default()));
        stale.mark(Some((3, 3)), Some(edit(3)));
        assert_eq!(stale.0, Some(StaleLines::default()));
    }

    #[test]
    fn the_first_mark_can_be_whole_window() {
        let mut stale = StaleLineStyles::default();
        stale.mark(None, None);
        assert_eq!(stale.0, Some(StaleLines::default()));
    }
}
