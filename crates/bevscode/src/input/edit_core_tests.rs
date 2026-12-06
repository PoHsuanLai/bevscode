//! Typing through the real keyboard path, with the editor plugins a host adds.
//!
//! Regression tests for the editor-core bugs in design doc 001: B16 (only the
//! primary cursor is edited), B17 (auto-surround bypasses history and
//! `OnEdit`) and B18 (two edits in one frame reach consumers as one).

#![cfg(test)]

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_instanced_text_editor::{OnEdit, RopeBuffer};

use crate::text_view::InstancedText;
use crate::types::marker::CodeEditor;
use crate::types::SelectionState;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    crate::test_support::add_text_plugins(&mut app);
    app.add_plugins((
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    app.add_plugins(crate::plugin::CodeEditorPlugin);
    crate::test_support::add_editor_prerequisites(&mut app);
    app.init_resource::<EditLog>();
    app.add_observer(log_edits);
    // Focused input is only dispatched when a primary window exists.
    app.world_mut()
        .spawn((bevy::window::Window::default(), bevy::window::PrimaryWindow));
    crate::test_support::finish(&mut app);
    app
}

/// Every edit `OnEdit` reported, as `(start_byte, removed_bytes, inserted_bytes)`.
#[derive(Resource, Default)]
struct EditLog(Vec<(usize, usize, usize)>);

fn log_edits(trigger: On<OnEdit>, mut log: ResMut<EditLog>) {
    for e in &trigger.event().edits {
        log.0.push((
            e.start_byte,
            e.old_end_byte - e.start_byte,
            e.new_end_byte - e.start_byte,
        ));
    }
}

fn spawn_focused_editor(app: &mut App, text: &str) -> Entity {
    let entity = app
        .world_mut()
        .spawn((
            CodeEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
        ))
        .id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(entity, FocusCause::Navigated);
    app.update();
    entity
}

fn select(app: &mut App, entity: Entity, f: impl FnOnce(&mut SelectionState)) {
    let mut e = app.world_mut().entity_mut(entity);
    f(&mut e.get_mut::<SelectionState>().unwrap());
}

/// Queue typed characters as key presses; they are all delivered in the next
/// frame.
fn type_chars(app: &mut App, text: &str) {
    for c in text.chars() {
        let s: String = c.into();
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: Key::Character(s.as_str().into()),
            state: ButtonState::Pressed,
            text: Some(s.as_str().into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
}

fn text_of(app: &App, entity: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(entity)
        .unwrap()
        .rope()
        .to_string()
}

#[test]
fn typing_with_two_cursors_inserts_at_both() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app, "ab\ncd\n");
    select(&mut app, entity, |sel| {
        sel.selections.set_cursor(1);
        sel.selections.add_cursor(4);
    });

    type_chars(&mut app, "x");
    app.update();

    assert_eq!(text_of(&app, entity), "axb\ncxd\n");
    let heads: Vec<usize> = app
        .world()
        .get::<SelectionState>(entity)
        .unwrap()
        .selections
        .iter()
        .map(|s| s.head_offset().0)
        .collect();
    assert_eq!(heads, vec![2, 6], "both carets move past the inserted char");
}

#[test]
fn auto_surround_is_reported_as_an_edit() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app, "foo\n");
    select(&mut app, entity, |sel| sel.selections.set_selection(3, 0));
    app.world_mut().resource_mut::<EditLog>().0.clear();

    type_chars(&mut app, "(");
    app.update();

    assert_eq!(text_of(&app, entity), "(foo)\n");
    let log = &app.world().resource::<EditLog>().0;
    // However the editor splits the change, consumers must see both brackets.
    let grown: isize = log.iter().map(|e| e.2 as isize - e.1 as isize).sum();
    assert_eq!(grown, 2, "both brackets reach OnEdit consumers: {log:?}");
}

#[test]
fn two_edits_in_one_frame_both_reach_consumers() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app, "\n");
    select(&mut app, entity, |sel| sel.selections.set_cursor(0));
    app.world_mut().resource_mut::<EditLog>().0.clear();

    type_chars(&mut app, "ab");
    app.update();

    assert_eq!(text_of(&app, entity), "ab\n");
    let log = &app.world().resource::<EditLog>().0;
    assert_eq!(*log, vec![(0, 0, 1), (1, 0, 1)]);
}
