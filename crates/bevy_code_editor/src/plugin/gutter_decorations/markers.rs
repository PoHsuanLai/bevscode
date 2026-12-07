//! Glyph-margin icons. Host-facing surface is [`GlyphMarkers`];
//! `sync_gutter_icons` mirrors that Vec into a pool of [`GutterIcon`]
//! nodes placed in the glyph-margin column. The nodes have no visuals
//! (design D21): bevscode's styled layer gives each its icon image, and a
//! host can draw its own from the icon's kind and colour.
//!
//! Deleted-line indicators come in via `GutterDecorations` instead
//! (matching Monaco — a deleted row has no buffer line of its own
//! to bar). They render here as `diff_removed` icons.

use bevy::prelude::*;

use super::common::GutterTokens;
use crate::gutter::{EditorPartOf, GlyphMargin};
use crate::types::CodeEditor;

use super::bars::{DecorationKind, GutterDecorations};
use super::common::{diff_place, RowGeometry};

/// One marker in the glyph-margin column.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(Debug)]
pub struct GlyphMarker {
    /// Buffer line (0-indexed).
    pub line: usize,
    pub kind: GlyphKind,
    /// Tint applied to the icon. Severity-bridged markers inherit
    /// `DiagnosticColors`'s palette.
    pub color: Color,
}

/// What a [`GlyphMarker`] marks. bevscode draws `Breakpoint` as a filled
/// circle, `DebugCurrent` as a play triangle, the severities as an x in a
/// circle, a warning triangle, an info circle and a light bulb, and
/// `Custom` as the breakpoint circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, PartialEq, Hash)]
pub enum GlyphKind {
    Breakpoint,
    DebugCurrent,
    DiagnosticError,
    DiagnosticWarning,
    DiagnosticInfo,
    DiagnosticHint,
    Custom,
}

/// Per-editor list of glyph-margin markers. Hosts mutate this
/// directly; the diagnostic kinds are rewritten from the editor's
/// [`crate::diagnostics::Diagnostics`] whenever they change.
#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct GlyphMarkers(pub Vec<GlyphMarker>);

/// What a [`GutterIcon`] shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, PartialEq, Hash)]
pub enum GutterIconKind {
    /// A [`GlyphMarker`].
    Glyph(GlyphKind),
    /// Lines deleted here (a `DecorationKind::Deleted` decoration).
    Deleted,
}

/// A glyph-margin icon node, square, placed on its line's row: what it
/// shows and the colour to tint it.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[reflect(Component, Debug, PartialEq)]
pub struct GutterIcon {
    pub line: usize,
    pub kind: GutterIconKind,
    pub color: Color,
}

type IconEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlyphMarkers,
        &'static GutterDecorations,
        &'static crate::display_map::VisibleLines,
        &'static bevy::ui::ScrollPosition,
        &'static TextFont,
        &'static bevy::text::LineHeight,
    ),
    With<CodeEditor>,
>;

pub(crate) fn sync_gutter_icons(
    mut commands: Commands,
    tokens: Option<Res<GutterTokens>>,
    parts: Query<(Entity, &GlyphMargin, &EditorPartOf, Option<&Children>)>,
    editors: IconEditors,
    mut existing: Query<(&mut GutterIcon, &mut Node, &mut Visibility)>,
) {
    let tokens = tokens.map(|t| t.clone()).unwrap_or_default();

    for (part, margin, part_of, children) in &parts {
        let Ok((markers, decorations, visible, scroll, font, line_height)) = editors.get(part_of.0)
        else {
            continue;
        };
        let column = crate::gutter::glyph_margin_width(
            margin,
            crate::gutter::editor_line_height(font, line_height),
        );

        let mut desired: Vec<(usize, GutterIconKind, Color)> = Vec::new();
        for m in &markers.0 {
            desired.push((m.line, GutterIconKind::Glyph(m.kind), m.color));
        }
        for d in &decorations.0 {
            if matches!(d.kind, DecorationKind::Deleted) {
                desired.push((d.line, GutterIconKind::Deleted, d.color));
            }
        }

        let mut pool: Vec<Entity> = children
            .into_iter()
            .flatten()
            .copied()
            .filter(|child| existing.contains(*child))
            .collect();

        // Pool slot N corresponds to `desired[N]` across frames. Hidden
        // lines (inside a fold) get their slot hidden in place rather than
        // skipped, so the other slots keep their `(line, kind)`.
        for (idx, &(line, kind, color)) in desired.iter().enumerate() {
            let Some(geom) = RowGeometry::compute(line, visible, scroll.y) else {
                if let Some(&entity) = pool.get(idx) {
                    if let Ok((_, _, mut vis)) = existing.get_mut(entity) {
                        if *vis != Visibility::Hidden {
                            *vis = Visibility::Hidden;
                        }
                    }
                }
                continue;
            };
            let icon_size = (column.min(geom.line_height_px) * tokens.glyph_icon_scale)
                .round()
                .max(8.0);
            let optical_lift = (geom.line_height_px * 0.05).round();
            let icon_left = ((column - icon_size) * 0.5).round();
            // Bias the icon slightly above geometric centre so it tracks
            // the digits' optical centre.
            let icon_top =
                (geom.top_px + (geom.line_height_px - icon_size) * 0.5 - optical_lift).round();

            if let Some(&entity) = pool.get(idx) {
                if let Ok((mut icon, mut node, mut vis)) = existing.get_mut(entity) {
                    diff_place(&mut node, icon_left, icon_top, icon_size, icon_size);
                    if *vis != Visibility::Inherited {
                        *vis = Visibility::Inherited;
                    }
                    icon.set_if_neq(GutterIcon { line, kind, color });
                }
            } else {
                let id = commands
                    .spawn((
                        GutterIcon { line, kind, color },
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(icon_left),
                            top: Val::Px(icon_top),
                            width: Val::Px(icon_size),
                            height: Val::Px(icon_size),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        bevy::picking::Pickable::IGNORE,
                        Name::new("GutterIcon"),
                        ChildOf(part),
                    ))
                    .id();
                pool.push(id);
            }
        }

        // Pool entries past `desired.len()` came from a frame with more
        // markers; hide them.
        for &entity in pool.iter().skip(desired.len()) {
            if let Ok((_, _, mut vis)) = existing.get_mut(entity) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}
