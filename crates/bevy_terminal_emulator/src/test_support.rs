//! Test helpers.

use bevy::ecs::event::EntityEvent;
use bevy::prelude::*;

/// Every `E` triggered since the last [`Seen::take`].
#[derive(Resource)]
pub(crate) struct Seen<E>(pub Vec<E>);

impl<E: EntityEvent + Clone> Seen<E> {
    /// Record every `E` triggered in `app`.
    pub fn watch(app: &mut App) {
        app.insert_resource(Seen::<E>(Vec::new()));
        app.add_observer(|ev: On<E>, mut seen: ResMut<Seen<E>>| {
            seen.0.push(ev.event().clone());
        });
    }

    /// The events seen so far, emptying the record.
    pub fn take(app: &mut App) -> Vec<E> {
        std::mem::take(&mut app.world_mut().resource_mut::<Seen<E>>().0)
    }
}
