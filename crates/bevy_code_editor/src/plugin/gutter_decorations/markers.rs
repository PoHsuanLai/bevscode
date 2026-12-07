//! Glyph-margin SVG icons. Host-facing surface is [`GlyphMarkers`];
//! `sync_gutter_icons` mirrors that Vec into a pool of child `ImageNode`
//! Nodes anchored in the glyph-margin column.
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
use super::icons::IconAtlas;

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

/// Visual kind for a [`GlyphMarker`]. Each variant maps to a specific
/// Iconoir SVG: `Breakpoint` → filled circle, `DebugCurrent` →
/// solid play triangle, severities → `xmark-circle` / `warning-triangle`
/// / `info-circle` / `light-bulb`. `Custom` falls back to the
/// breakpoint circle.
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

/// Marker for a glyph-margin icon child node.
#[derive(Component, Reflect, Clone, Copy)]
#[reflect(Component)]
pub struct GutterIcon {
    pub line: usize,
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
    atlas: Option<Res<IconAtlas>>,
    tokens: Option<Res<GutterTokens>>,
    parts: Query<(Entity, &GlyphMargin, &EditorPartOf, Option<&Children>)>,
    editors: IconEditors,
    mut existing: Query<(&mut GutterIcon, &mut Node, &mut ImageNode, &mut Visibility)>,
) {
    let Some(atlas) = atlas else {
        return;
    };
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

        let mut desired: Vec<(usize, Handle<Image>, Color)> = Vec::new();
        for m in &markers.0 {
            desired.push((m.line, atlas.handle_for(m.kind), m.color));
        }
        for d in &decorations.0 {
            if matches!(d.kind, DecorationKind::Deleted) {
                desired.push((d.line, atlas.diff_removed.clone(), d.color));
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
        for (idx, (line, handle, color)) in desired.iter().enumerate() {
            let line = *line;
            let color = *color;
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
                if let Ok((mut icon, mut node, mut image, mut vis)) = existing.get_mut(entity) {
                    diff_place(&mut node, icon_left, icon_top, icon_size, icon_size);
                    if image.image != *handle {
                        image.image = handle.clone();
                    }
                    if image.color != color {
                        image.color = color;
                    }
                    if *vis != Visibility::Inherited {
                        *vis = Visibility::Inherited;
                    }
                    if icon.line != line {
                        icon.line = line;
                    }
                }
            } else {
                let id = commands
                    .spawn((
                        GutterIcon { line },
                        ImageNode::new(handle.clone()).with_color(color),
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
            if let Ok((_, _, _, mut vis)) = existing.get_mut(entity) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}
