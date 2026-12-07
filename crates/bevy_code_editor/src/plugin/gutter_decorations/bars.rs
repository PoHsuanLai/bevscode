//! Line-decoration bars: thin coloured rectangles in the gutter's
//! line-decoration strip (VCS added / modified indicators, severity
//! bars). Host-facing surface is [`GutterDecorations`]. Deleted-row
//! entries are filtered here and rendered as glyph-margin icons
//! instead (see `markers.rs`).
//!
//! Bars are child UI nodes of a [`ChangeBars`] part
//! (`BackgroundColor`-tinted), clipped to it.

use super::common::GutterTokens;
use crate::gutter::{ChangeBars, EditorPartOf};
use crate::types::CodeEditor;
use bevy::prelude::*;

use super::common::{diff_place, RowGeometry};

/// One bar in the line-decoration strip.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(Debug)]
pub struct LineDecoration {
    pub line: usize,
    pub kind: DecorationKind,
    pub color: Color,
}

/// Categorisation for a [`LineDecoration`]. Bars render for
/// [`Added`](DecorationKind::Added), [`Modified`](DecorationKind::Modified),
/// [`DiagnosticBar`](DecorationKind::DiagnosticBar), and
/// [`Custom`](DecorationKind::Custom). [`Deleted`](DecorationKind::Deleted)
/// instead places a small triangle icon in the glyph margin at the
/// deletion row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum DecorationKind {
    Added,
    Modified,
    Deleted,
    DiagnosticBar,
    Custom,
}

/// Per-editor list of line-decoration bars.
#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct GutterDecorations(pub Vec<LineDecoration>);

/// Marker for a line-decoration bar child node.
#[derive(Component, Reflect, Clone, Copy)]
#[reflect(Component)]
pub struct GutterDecorationBar {
    pub line: usize,
}

type BarEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static GutterDecorations,
        &'static crate::display_map::VisibleLines,
        &'static bevy::ui::ScrollPosition,
    ),
    With<CodeEditor>,
>;

pub(crate) fn sync_gutter_decoration_bars(
    mut commands: Commands,
    tokens: Option<Res<GutterTokens>>,
    parts: Query<(Entity, &ChangeBars, &EditorPartOf, Option<&Children>)>,
    editors: BarEditors,
    mut existing: Query<(
        &mut GutterDecorationBar,
        &mut Node,
        &mut BackgroundColor,
        &mut Visibility,
    )>,
) {
    let tokens = tokens.map(|t| t.clone()).unwrap_or_default();

    for (part, bars, part_of, children) in &parts {
        let Ok((decorations, visible, scroll)) = editors.get(part_of.0) else {
            continue;
        };
        let column = bars.width.max(0.0);
        let bar_width: f32 = tokens.bar_width.min(column);
        let bar_left = ((column - bar_width) * 0.5).round().max(0.0);
        let bar_radius = tokens.bar_radius.max(0.5);

        let active: Vec<&LineDecoration> = decorations
            .0
            .iter()
            .filter(|d| !matches!(d.kind, DecorationKind::Deleted))
            .collect();

        let mut pool: Vec<Entity> = children
            .into_iter()
            .flatten()
            .copied()
            .filter(|child| existing.contains(*child))
            .collect();

        // Pool slot N corresponds to `active[N]` across frames; hidden lines
        // keep their slot hidden in place (as in `markers.rs`).
        for (idx, dec) in active.iter().enumerate() {
            let line = dec.line;
            let bar_color = dec.color.with_alpha(dec.color.alpha() * tokens.bar_alpha);
            let Some(geom) = RowGeometry::compute(line, visible, scroll.y) else {
                if let Some(&entity) = pool.get(idx) {
                    if let Ok((_, _, _, mut vis)) = existing.get_mut(entity) {
                        if *vis != Visibility::Hidden {
                            *vis = Visibility::Hidden;
                        }
                    }
                }
                continue;
            };
            let height_px = geom.line_height_px.round();
            if let Some(&entity) = pool.get(idx) {
                if let Ok((mut bar, mut node, mut bg, mut vis)) = existing.get_mut(entity) {
                    diff_place(&mut node, bar_left, geom.top_px, bar_width, height_px);
                    if bg.0 != bar_color {
                        bg.0 = bar_color;
                    }
                    if *vis != Visibility::Inherited {
                        *vis = Visibility::Inherited;
                    }
                    if bar.line != line {
                        bar.line = line;
                    }
                }
            } else {
                let id = commands
                    .spawn((
                        GutterDecorationBar { line },
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(bar_left),
                            top: Val::Px(geom.top_px),
                            width: Val::Px(bar_width),
                            height: Val::Px(height_px),
                            border_radius: BorderRadius::all(Val::Px(bar_radius)),
                            ..default()
                        },
                        BackgroundColor(bar_color),
                        bevy::picking::Pickable::IGNORE,
                        Name::new("GutterDecorationBar"),
                        ChildOf(part),
                    ))
                    .id();
                pool.push(id);
            }
        }

        // Pool entries past `active.len()` came from a frame with more bars;
        // hide them.
        for &entity in pool.iter().skip(active.len()) {
            if let Ok((_, _, _, mut vis)) = existing.get_mut(entity) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}
