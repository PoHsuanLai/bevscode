//! Keyboard and mouse input handling.
//!
//! The editor's own keys are queued by the keyboard observers of
//! `bevy_instanced_text` (typing, motion, copy/paste, Escape) and
//! `bevy_instanced_text_editor` (undo/redo, Tab/Shift+Tab, paging) straight
//! onto the focused editor; [`queue_filter`] lets popups take theirs back
//! before the editor applies them in `PostUpdate`. Every other command is an
//! [`commands`] event the app triggers on an editor from its own keymap.

mod command_tests;
pub mod commands;
mod edit_core_tests;
pub mod handlers;
pub mod mouse;
pub mod queue_filter;
pub mod rope_search;

pub use mouse::{on_alt_click, on_click_past_eol_unfold, on_pointer_leave_reset_hover};

use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::{FocusCause, FocusedInput, InputFocus};
use bevy::prelude::{
    Commands, Component, Entity, EntityEvent, On, Query, Remove, Res, With, World,
};

/// Focus `entity` once every observer of the current input has run, as a
/// field does when it closes on a key: Bevy's `TextInput` blurs its field
/// on Escape, which would undo a focus change made before it.
pub fn focus_after_input(commands: &mut Commands, entity: Entity) {
    commands.queue(move |world: &mut World| {
        if world.get_entity(entity).is_ok() {
            world
                .resource_mut::<InputFocus>()
                .set(entity, FocusCause::Navigated);
        }
    });
}
pub(crate) use queue_filter::CopyRequested;

/// Keep the keys of a field marked `F` (a text field in an editor's popup)
/// from reaching the editor: stop them at the field's parent node.
///
/// Bevy's `TextInput` lets Enter, Escape and Tab bubble, and a bubbling
/// event is retargeted to each ancestor, so the editor (a `TextEditable`
/// view) would take Enter as its own and break a line. A field's own
/// observer can't stop it: `TextInput`'s may run after it and let the key
/// bubble again. Spawn the field inside a node of its own, under the
/// editor.
pub fn keep_field_keys<F: Component>(
    mut input: On<FocusedInput<KeyboardInput>>,
    fields: Query<(), With<F>>,
) {
    let field = input.original_event_target();
    if field != input.event_target() && fields.contains(field) {
        input.propagate(false);
    }
}

/// A text field that belongs to an editor (go to line, rename), for the
/// observers every such field shares.
pub trait EditorField: Component {
    /// The editor the field is for.
    fn editor(&self) -> Entity;
}

/// A field closed from outside (its state cleared by a command, a failed
/// request, a crashed server) is despawned with focus in it, and Bevy then
/// clears focus: give it to the editor instead. A field closed on its own
/// keys has already given focus back, and one left by a click has lost it.
pub fn refocus_editor_when_field_goes<F: EditorField>(
    removed: On<Remove<F>>,
    fields: Query<&F>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    if focus.get() != Some(removed.entity) {
        return;
    }
    if let Ok(field) = fields.get(removed.entity) {
        focus_after_input(&mut commands, field.editor());
    }
}
