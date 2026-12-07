//! Links: [`LinkTarget`] on each link's text spans, and [`LinkClicked`]
//! when one is clicked. The crate opens nothing; the host decides.
//!
//! Bevy's UI picking hits a whole `Text` node, not a span, so with the
//! `picking` feature an observer on `PointerClick` maps the click to the
//! text run under it (`TextLayoutInfo::run_geometry`), the run to its span
//! (`ComputedTextBlock::entities`, the same lookup Bevy's renderer uses for
//! underlines), and fires [`LinkClicked`] on the span if it is a link.

use bevy::prelude::*;
#[cfg(any(feature = "picking", test))]
use bevy::text::TextLayoutInfo;

/// A link's destination, on each of its text spans (and on a linked
/// [`ImageBlock`](crate::blocks::ImageBlock)).
#[derive(Component, Clone, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, PartialEq, Clone)]
pub struct LinkTarget(pub String);

/// A link was clicked. Targets the link's span and bubbles up the
/// hierarchy, so observe it on the view (or anything above it):
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # use bevy_markdown::LinkClicked;
/// fn open(clicked: On<LinkClicked>) {
///     info!("open {}", clicked.href);
/// }
/// # let mut commands: Commands = unimplemented!();
/// # let view = Entity::PLACEHOLDER;
/// commands.entity(view).observe(open);
/// ```
#[derive(EntityEvent, Clone, Debug, PartialEq, Eq)]
#[entity_event(propagate, auto_propagate)]
pub struct LinkClicked {
    /// The clicked span (then each ancestor, as the event bubbles).
    #[event_target]
    pub entity: Entity,
    pub href: String,
}

/// The index, in its `ComputedTextBlock`, of the span under `hit`: the
/// picking hit position, normalised to the node (`(-0.5, -0.5)` top left,
/// `(0.5, 0.5)` bottom right).
#[cfg(any(feature = "picking", test))]
pub(crate) fn section_at(layout: &TextLayoutInfo, node: &ComputedNode, hit: Vec2) -> Option<usize> {
    // Node-local physical pixels from its centre, then from the content
    // box's top left, where text runs are placed.
    let point = hit * node.size() - node.content_box().min;
    layout
        .run_geometry
        .iter()
        .find(|run| run.bounds.contains(point))
        .map(|run| run.section_index as usize)
}

/// Fires [`LinkClicked`] when a click on a `Text` node lands on a link span.
#[cfg(feature = "picking")]
pub(crate) fn click_links(
    click: On<bevy::picking::events::PointerClick>,
    texts: Query<(
        &ComputedNode,
        &TextLayoutInfo,
        &bevy::text::ComputedTextBlock,
    )>,
    links: Query<&LinkTarget>,
    mut commands: Commands,
) {
    if click.button != bevy::picking::pointer::PointerButton::Primary {
        return;
    }
    // The click bubbles up the hierarchy; only `Text` nodes have runs.
    let Ok((node, layout, block)) = texts.get(click.entity) else {
        return;
    };
    let Some(hit) = click.hit.position else {
        return;
    };
    let Some(span) = section_at(layout, node, hit.truncate())
        .and_then(|i| block.entities().get(i))
        .map(|t| t.entity)
    else {
        return;
    };
    // A linked image is a link on its own `Text` node, its only section.
    if let Ok(target) = links.get(span) {
        commands.trigger(LinkClicked {
            entity: span,
            href: target.0.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::text::RunGeometry;

    fn run(section_index: u32, min: Vec2, max: Vec2) -> RunGeometry {
        RunGeometry {
            section_index,
            bounds: Rect::from_corners(min, max),
            ..default()
        }
    }

    #[test]
    fn a_hit_maps_to_the_run_under_it_inside_the_padding() {
        // A 200x40 node with 10px padding: text starts at (10, 10).
        let node = ComputedNode {
            size: Vec2::new(200.0, 40.0),
            padding: bevy::sprite::BorderRect::all(10.0),
            ..default()
        };
        let layout = TextLayoutInfo {
            run_geometry: vec![
                run(1, Vec2::new(0.0, 0.0), Vec2::new(50.0, 20.0)),
                run(2, Vec2::new(50.0, 0.0), Vec2::new(120.0, 20.0)),
            ],
            ..default()
        };
        // Node centre is (100, 20) in top-left coordinates; content starts
        // at (10, 10). A point at (70, 15) in layout space is at
        // (80, 25) in node space, i.e. (-20, 5) from the centre.
        let hit = Vec2::new(-20.0 / 200.0, 5.0 / 40.0);
        assert_eq!(section_at(&layout, &node, hit), Some(2));
        let in_first = Vec2::new((10.0 + 5.0 - 100.0) / 200.0, 0.0);
        assert_eq!(section_at(&layout, &node, in_first), Some(1));
        // In the padding, left of all text.
        let in_padding = Vec2::new((5.0 - 100.0) / 200.0, 0.0);
        assert_eq!(section_at(&layout, &node, in_padding), None);
    }
}
