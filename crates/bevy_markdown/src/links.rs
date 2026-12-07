//! Links: [`LinkTarget`] on each link's text spans, and [`LinkClicked`]
//! when one is clicked. The crate opens nothing; the host decides.
//!
//! Bevy 0.20's UI picking already resolves a click on a `Text` node to the
//! `TextSpan` under it (`bevy_ui`'s `pick_ui_text_section`), so with the
//! `picking` feature a `PointerClick` observer only has to check the
//! clicked entity for a [`LinkTarget`]: a link span, or a linked
//! [`ImageBlock`](crate::blocks::ImageBlock) (still clickable after the host
//! swaps its alt text for an `ImageNode`).

use bevy::prelude::*;

/// A link's destination, on each of its text spans (and on a linked
/// [`ImageBlock`](crate::blocks::ImageBlock)).
#[derive(Component, Clone, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, PartialEq, Clone)]
pub struct LinkTarget(pub String);

/// A link was clicked. Fired on the link's span and bubbles up the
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
    /// The entity the event is at now: the span first, then each ancestor
    /// as it bubbles. Use [`span`](Self::span) for the clicked span.
    #[event_target]
    pub entity: Entity,
    /// The clicked span (or linked image block), wherever the event is.
    pub span: Entity,
    pub href: String,
}

/// Fires [`LinkClicked`] for a primary click on a link.
#[cfg(feature = "picking")]
pub(crate) fn click_links(
    click: On<bevy::picking::events::PointerClick>,
    links: Query<&LinkTarget>,
    mut commands: Commands,
) {
    if click.button != bevy::picking::pointer::PointerButton::Primary {
        return;
    }
    // The click bubbles from the span through its ancestors; only the
    // link itself has a target.
    if let Ok(target) = links.get(click.entity) {
        commands.trigger(LinkClicked {
            entity: click.entity,
            span: click.entity,
            href: target.0.clone(),
        });
    }
}
