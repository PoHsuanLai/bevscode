//! Fold-chevron SVG icons rendered in the gutter's chevron column.
//! A single `chevron-down` handle is used for every chevron; folded
//! chevrons rotate −90° around the icon centre over [`CHEVRON_ANIM_SECS`]
//! using a cubic-out easing curve. The set of visible chevrons depends
//! on `Folding::show_controls`:
//! - `Always`: one chevron per foldable region.
//! - `Mouseover`: only the hovered foldable line.
//! - `Never`: nothing rendered (width is 0).

use std::f32::consts::FRAC_PI_2;

use bevy::curve::{Curve, EaseFunction, EasingCurve};
use bevy::prelude::*;
use bevy::ui::UiTransform;

use crate::types::{CodeEditor, FoldState, GutterContainer, HoveredGutterLine};
use crate::ui_kit::GutterTokens;

use super::common::{diff_place, group_pools_by_editor, RowGeometry};
use super::icons::IconAtlas;

type ChevronEditorsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FoldState,
        crate::settings::GutterLayoutView,
        &'static crate::settings::Folding,
        crate::settings::EditorColors,
        &'static HoveredGutterLine,
    ),
    With<CodeEditor>,
>;

/// Marker for a fold-chevron icon child node.
#[derive(Component, Reflect, Clone, Copy)]
#[reflect(Component)]
pub struct GutterFoldChevron {
    pub editor: Entity,
    pub line: usize,
}

/// Per-chevron rotation state. `target` flips between 0 (expanded,
/// pointing down) and −π/2 (folded, pointing right). The animator
/// eases from `start` to `target` over [`CHEVRON_ANIM_SECS`].
#[derive(Component, Default)]
pub(crate) struct ChevronRotation {
    /// Angle the current ease started at (captures mid-flight handoff).
    start: f32,
    /// Latest sampled angle — written every frame by the animator.
    current: f32,
    /// Goal angle. Setting this resets `elapsed` and re-anchors `start`.
    target: f32,
    elapsed: f32,
}

/// Animation length for the chevron fold toggle, in seconds.
const CHEVRON_ANIM_SECS: f32 = 0.12;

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
    atlas: Option<Res<IconAtlas>>,
    tokens: Option<Res<GutterTokens>>,
    editors: ChevronEditorsQuery,
    mut existing: Query<(
        Entity,
        &GutterFoldChevron,
        &mut Node,
        &mut ImageNode,
        &mut ChevronRotation,
        &mut Visibility,
    )>,
    containers: Query<(Entity, &GutterContainer)>,
) {
    let Some(atlas) = atlas else {
        return;
    };
    let tokens = tokens.map(|t| t.clone()).unwrap_or_default();

    let mut by_editor = group_pools_by_editor(
        existing.iter().map(|(id, ch, ..)| (id, ch)),
        |ch: &GutterFoldChevron| ch.editor,
    );

    for (editor_entity, fold, gl, folding, theme, hovered) in editors.iter() {
        let theme = theme.palette();
        if gl.gutter.chevron.is_empty() {
            continue;
        }
        let desired = desired_chevrons(fold, folding.show_controls, hovered.0);

        let color = theme.line_numbers;
        let pool = by_editor.entry(editor_entity).or_default();

        for (idx, (line, folded)) in desired.iter().enumerate() {
            let geom = RowGeometry::compute(*line, gl.font, gl.line_height, gl.padding, gl.layout);
            let line = *line;
            let target_angle = if *folded { -FRAC_PI_2 } else { 0.0 };

            let Some(geom) = geom else {
                if let Some(&entity) = pool.get(idx) {
                    if let Ok((_, _, _, _, _, mut vis)) = existing.get_mut(entity) {
                        if *vis != Visibility::Hidden {
                            *vis = Visibility::Hidden;
                        }
                    }
                }
                continue;
            };

            let icon_size = (gl.gutter.chevron.width.min(geom.line_height_px)
                * tokens.chevron_scale)
                .round()
                .max(8.0);
            let optical_lift = (geom.line_height_px * 0.05).round();
            let icon_left = gl.gutter.chevron.place_square(icon_size).round();
            // Bias the icon slightly above geometric centre so it
            // tracks the digits' optical centre (which sits above
            // the row's mid-line because of the descender).
            let icon_top =
                (geom.top_px + (geom.line_height_px - icon_size) * 0.5 - optical_lift).round();

            if let Some(&entity) = pool.get(idx) {
                if let Ok((_, _ch, mut node, mut image, mut rot, mut vis)) =
                    existing.get_mut(entity)
                {
                    diff_place(&mut node, icon_left, icon_top, icon_size, icon_size);
                    if image.color != color {
                        image.color = color;
                    }
                    if (rot.target - target_angle).abs() > f32::EPSILON {
                        rot.start = rot.current;
                        rot.target = target_angle;
                        rot.elapsed = 0.0;
                    }
                    if *vis != Visibility::Inherited {
                        *vis = Visibility::Inherited;
                    }
                    commands.entity(entity).insert(GutterFoldChevron {
                        editor: editor_entity,
                        line,
                    });
                }
            } else {
                let id = commands
                    .spawn((
                        GutterFoldChevron {
                            editor: editor_entity,
                            line,
                        },
                        ImageNode::new(atlas.chevron_down.clone()).with_color(color),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(icon_left),
                            top: Val::Px(icon_top),
                            width: Val::Px(icon_size),
                            height: Val::Px(icon_size),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        ChevronRotation {
                            start: target_angle,
                            current: target_angle,
                            target: target_angle,
                            elapsed: CHEVRON_ANIM_SECS,
                        },
                        UiTransform::from_rotation(Rot2::radians(target_angle)),
                        (
                            bevy::picking::Pickable::IGNORE,
                            Name::new("GutterFoldChevron"),
                        ),
                    ))
                    .id();
                if let Some(parent) = containers
                    .iter()
                    .find_map(|(eid, c)| (c.editor == editor_entity).then_some(eid))
                {
                    commands.entity(parent).add_child(id);
                }
                pool.push(id);
            }
        }

        // Any pool entries past `desired.len()` came from a previous
        // frame with more chevrons (e.g. user just collapsed a region
        // making one disappear); hide them.
        for &entity in pool.iter().skip(desired.len()) {
            if let Ok((_, _, _, _, _, mut vis)) = existing.get_mut(entity) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}

/// Per-frame: advance each chevron's `current` toward `target` along a
/// cubic-out curve over [`CHEVRON_ANIM_SECS`], writing the result as a
/// [`UiTransform`] rotation. Rotation pivots around the node centre
/// because the UI layout pass applies the affine before the
/// node-centre offset.
pub(crate) fn drive_chevron_rotation(
    time: Res<Time>,
    mut q: Query<(&mut ChevronRotation, &mut UiTransform)>,
) {
    let dt = time.delta_secs();
    for (mut rot, mut transform) in q.iter_mut() {
        if rot.elapsed >= CHEVRON_ANIM_SECS {
            continue;
        }
        rot.elapsed = (rot.elapsed + dt).min(CHEVRON_ANIM_SECS);
        let t = (rot.elapsed / CHEVRON_ANIM_SECS).clamp(0.0, 1.0);
        let eased =
            EasingCurve::new(rot.start, rot.target, EaseFunction::CubicOut).sample_clamped(t);
        rot.current = eased;
        transform.rotation = Rot2::radians(eased);
    }
}

#[cfg(test)]
mod tests {
    //! Headless tests for which chevrons are wanted. We don't invoke the
    //! full `sync_fold_chevron_icons` system (it needs `IconAtlas` + the
    //! resvg pipeline). Where a chevron is painted comes from the
    //! `DisplayLayout` row (`RowGeometry::compute`), which already
    //! accounts for folds and wrap.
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
            content_version: 0,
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
