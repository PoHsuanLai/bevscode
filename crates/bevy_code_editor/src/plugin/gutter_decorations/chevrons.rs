//! Fold toggles in a [`FoldGutter`]: one per visible fold start, each a
//! Bevy [`Checkbox`](bevy::ui_widgets::Checkbox) that is
//! [`Checked`](bevy::ui::Checked) while its region is expanded. A primary
//! click proposes `ValueChange<bool>`; the editor applies it to its
//! `FoldState` and the toggle follows the state. Toggles don't keep focus
//! (the editor takes it back) and stop the presses they get from reaching
//! the fold gutter.
//!
//! A toggle has no visuals (design D21): it is a sized, placed node with
//! the colour a view should draw it in. bevscode's styled layer draws a
//! chevron that turns with `Checked`; a host can draw its own. The set of
//! visible toggles depends on `Folding::show_controls`:
//! - `Always`: one per foldable region.
//! - `Mouseover`: only the hovered foldable line.
//! - `Never`: none (width is 0).

use bevy::prelude::*;

use super::common::GutterTokens;
use crate::gutter::{EditorPartOf, FoldGutter};
use crate::types::{CodeEditor, FoldState, HoveredGutterLine};

use super::common::{diff_place, RowGeometry};

type ChevronEditorsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static FoldState,
        &'static crate::settings::Folding,
        crate::settings::EditorColors,
        &'static HoveredGutterLine,
        &'static crate::display_map::VisibleLines,
        &'static bevy::ui::ScrollPosition,
        &'static TextFont,
        &'static bevy::text::LineHeight,
    ),
    With<CodeEditor>,
>;

type ChevronNodes<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut GutterFoldChevron,
        &'static mut Node,
        &'static mut Visibility,
        Has<bevy::ui::Checked>,
    ),
>;

/// A fold toggle: a `Checkbox` child of a [`FoldGutter`] for the fold
/// starting on `line`, `Checked` while it is expanded. `color` is the
/// editor's line-number colour, for whatever draws the toggle.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[reflect(Component, Debug, PartialEq)]
#[require(bevy::ui_widgets::Checkbox)]
pub struct GutterFoldChevron {
    pub line: usize,
    pub color: Color,
}

/// Resolve the per-frame list of `(buffer_line, is_folded)` chevrons
/// to render for an editor, given the user's `show_controls` choice
/// and the currently-hovered gutter line.
fn desired_chevrons(
    fold: &FoldState,
    show: crate::settings::ShowFoldingControls,
    hovered_line: Option<usize>,
) -> Vec<(usize, bool)> {
    use crate::settings::ShowFoldingControls::*;
    match show {
        Always => fold
            .regions
            .iter()
            .map(|r| (r.start_line, r.is_folded))
            .collect(),
        Mouseover => hovered_line
            .filter(|&line| fold.is_foldable_line(line))
            .map(|line| vec![(line, fold.is_folded_line(line))])
            .unwrap_or_default(),
        Never => Vec::new(),
    }
}

pub(crate) fn sync_fold_chevron_icons(
    mut commands: Commands,
    tokens: Option<Res<GutterTokens>>,
    parts: Query<(Entity, &EditorPartOf, Option<&Children>), With<FoldGutter>>,
    editors: ChevronEditorsQuery,
    mut existing: ChevronNodes,
) {
    let tokens = tokens.map(|t| t.clone()).unwrap_or_default();

    for (part, part_of, children) in &parts {
        let Ok((fold, folding, theme, hovered, visible, scroll, font, line_height)) =
            editors.get(part_of.0)
        else {
            continue;
        };
        let column = crate::gutter::fold_gutter_width(
            folding,
            crate::gutter::editor_line_height(font, line_height),
        );
        let desired = if column > 0.0 {
            desired_chevrons(fold, folding.show_controls, hovered.0)
        } else {
            Vec::new()
        };
        let color = theme.palette().line_numbers;
        let mut pool: Vec<Entity> = children
            .into_iter()
            .flatten()
            .copied()
            .filter(|child| existing.contains(*child))
            .collect();

        for (idx, (line, folded)) in desired.iter().enumerate() {
            let line = *line;
            let Some(geom) = RowGeometry::compute(line, visible, scroll.y) else {
                if let Some(&entity) = pool.get(idx) {
                    if let Ok((_, _, mut vis, _)) = existing.get_mut(entity) {
                        if *vis != Visibility::Hidden {
                            *vis = Visibility::Hidden;
                        }
                    }
                }
                continue;
            };

            let icon_size = (column.min(geom.line_height_px) * tokens.chevron_scale)
                .round()
                .max(8.0);
            let optical_lift = (geom.line_height_px * 0.05).round();
            let icon_left = ((column - icon_size) * 0.5).round();
            // Bias the icon slightly above geometric centre so it
            // tracks the digits' optical centre (which sits above
            // the row's mid-line because of the descender).
            let icon_top =
                (geom.top_px + (geom.line_height_px - icon_size) * 0.5 - optical_lift).round();

            if let Some(&entity) = pool.get(idx) {
                if let Ok((mut chevron, mut node, mut vis, checked)) = existing.get_mut(entity) {
                    if checked == *folded {
                        if *folded {
                            commands.entity(entity).remove::<bevy::ui::Checked>();
                        } else {
                            commands.entity(entity).insert(bevy::ui::Checked);
                        }
                    }
                    diff_place(&mut node, icon_left, icon_top, icon_size, icon_size);
                    if *vis != Visibility::Inherited {
                        *vis = Visibility::Inherited;
                    }
                    chevron.set_if_neq(GutterFoldChevron { line, color });
                }
            } else {
                let id = commands
                    .spawn((
                        GutterFoldChevron { line, color },
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(icon_left),
                            top: Val::Px(icon_top),
                            width: Val::Px(icon_size),
                            height: Val::Px(icon_size),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        (Name::new("GutterFoldChevron"), ChildOf(part)),
                    ))
                    .id();
                if !*folded {
                    commands.entity(id).insert(bevy::ui::Checked);
                }
                pool.push(id);
            }
        }

        // Pool entries past `desired.len()` came from a frame with more
        // chevrons (e.g. a region just collapsed); hide them.
        for &entity in pool.iter().skip(desired.len()) {
            if let Ok((_, _, mut vis, _)) = existing.get_mut(entity) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Headless tests for which chevrons are wanted (the full system is
    //! exercised in `plugin/geometry_tests.rs`). Where a chevron is
    //! painted comes from the `DisplayLayout` row (`RowGeometry::compute`),
    //! which already accounts for folds and wrap.
    use super::*;
    use crate::types::fold::{FoldKind, FoldRegion};

    fn region(start: usize, end: usize, kind: FoldKind) -> FoldRegion {
        FoldRegion {
            start_line: start,
            end_line: end,
            is_folded: false,
            kind,
            indent_level: 0,
        }
    }

    /// The fold regions tree-sitter reported for `editor_syntax.rs`
    /// at the moment the user observed the line-16 → digit-14 drift.
    /// Order matches the logged output (parse-tree traversal order,
    /// **not** sorted by start_line).
    fn editor_syntax_regions() -> FoldState {
        FoldState {
            regions: vec![
                region(7, 11, FoldKind::Class),     // struct Person
                region(5, 6, FoldKind::Comment),    // comments before `use`
                region(13, 32, FoldKind::Class),    // impl Person
                region(15, 21, FoldKind::Function), // pub fn new
                region(14, 15, FoldKind::Comment),  // /// Create a new person
                region(16, 20, FoldKind::Other),    // Self { ... }
                region(24, 26, FoldKind::Function), // add_tag
                region(23, 24, FoldKind::Comment),
                region(29, 31, FoldKind::Function), // is_adult
                region(28, 29, FoldKind::Comment),
                region(34, 62, FoldKind::Function), // fn main
                region(47, 49, FoldKind::Block),
                region(47, 49, FoldKind::Block),
                region(52, 56, FoldKind::Block),
            ],
            ..default()
        }
    }

    #[test]
    fn desired_chevrons_preserves_parse_tree_order() {
        let fold = editor_syntax_regions();
        let desired = desired_chevrons(&fold, crate::settings::ShowFoldingControls::Always, None);

        let lines: Vec<usize> = desired.iter().map(|(l, _)| *l).collect();
        // Reflect the logged order exactly:
        assert_eq!(
            lines,
            vec![7, 5, 13, 15, 14, 16, 24, 23, 29, 28, 34, 47, 47, 52]
        );
    }

    /// And finally: when we drop comment folds entirely (option (b)
    /// from earlier), the line-15 chevron is the `fn new` one — and
    /// clicking at digit 16's y should resolve to buffer line 15.
    /// This documents the "no comment folds" behavior so the next
    /// reader can see what changing it would do.
    #[test]
    fn dropping_comment_folds_leaves_fn_new_at_start_line_15() {
        let mut fold = editor_syntax_regions();
        fold.regions.retain(|r| r.kind != FoldKind::Comment);

        let chevrons_on_line_15: Vec<_> =
            fold.regions.iter().filter(|r| r.start_line == 15).collect();
        assert_eq!(
            chevrons_on_line_15.len(),
            1,
            "after dropping comment folds, exactly one chevron at start_line=15",
        );
        assert_eq!(chevrons_on_line_15[0].kind, FoldKind::Function);
    }
}
