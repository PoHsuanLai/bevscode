//! The editor's own keys (D9): undo/redo, Tab/Shift+Tab, PageUp/PageDown and
//! Escape, delivered the way `InputDispatchPlugin` delivers them.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy_instanced_text::{InstancedText, SelectionState, TextEditQueue};
use bevy_instanced_text_editor::{
    CodeEdit, CodeEditQueue, InstancedTextEditPlugin, RopeBuffer, TabMovesFocus, TextEditor,
};

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins((
        bevy::text::TextPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
        bevy::input_focus::InputFocusPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(InstancedTextEditPlugin);
    app
}

fn spawn(app: &mut App, text: &str, caret: usize) -> Entity {
    let e = app
        .world_mut()
        .spawn((
            TextEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
        ))
        .id();
    app.world_mut()
        .get_mut::<SelectionState>(e)
        .unwrap()
        .selections
        .set_cursor(caret);
    e
}

fn hold(app: &mut App, key: Key) {
    app.world_mut()
        .resource_mut::<ButtonInput<Key>>()
        .press(key);
}

fn release_all(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<Key>>()
        .release_all();
}

fn press(app: &mut App, entity: Entity, key_code: KeyCode, logical_key: Key) {
    let input = KeyboardInput {
        key_code,
        logical_key,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    app.world_mut()
        .trigger(FocusedInput::new(entity, input, Entity::PLACEHOLDER));
}

fn text(app: &App, e: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(e)
        .unwrap()
        .rope()
        .to_string()
}

fn code_queued(app: &App, e: Entity) -> Vec<CodeEdit> {
    app.world()
        .get::<CodeEditQueue>(e)
        .unwrap()
        .pending()
        .to_vec()
}

#[cfg(not(target_os = "macos"))]
const COMMAND: Key = Key::Control;
#[cfg(target_os = "macos")]
const COMMAND: Key = Key::Super;

#[test]
fn undo_and_redo_are_the_editors_own_keys() {
    let mut app = app();
    let e = spawn(&mut app, "ab\n", 1);
    app.world_mut()
        .get_mut::<TextEditQueue>(e)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::Insert("X".into()));
    app.update();
    assert_eq!(text(&app, e), "aXb\n");

    hold(&mut app, COMMAND);
    press(&mut app, e, KeyCode::KeyZ, Key::Character("z".into()));
    app.update();
    assert_eq!(text(&app, e), "ab\n", "Ctrl/Cmd+Z undoes");

    hold(&mut app, Key::Shift);
    press(&mut app, e, KeyCode::KeyZ, Key::Character("Z".into()));
    app.update();
    assert_eq!(text(&app, e), "aXb\n", "Ctrl/Cmd+Shift+Z redoes");
}

#[test]
fn tab_indents_and_shift_tab_outdents() {
    let mut app = app();
    let e = spawn(&mut app, "x\n", 0);
    press(&mut app, e, KeyCode::Tab, Key::Tab);
    assert_eq!(code_queued(&app, e), vec![CodeEdit::Tab]);
    app.update();

    hold(&mut app, Key::Shift);
    press(&mut app, e, KeyCode::Tab, Key::Tab);
    assert_eq!(code_queued(&app, e), vec![CodeEdit::Outdent]);
    app.update();
    release_all(&mut app);

    press(&mut app, e, KeyCode::PageDown, Key::PageDown);
    press(&mut app, e, KeyCode::PageUp, Key::PageUp);
    assert_eq!(
        code_queued(&app, e),
        vec![CodeEdit::PageDown(false), CodeEdit::PageUp(false)]
    );
}

#[test]
fn tab_is_left_to_focus_navigation_in_tab_focus_mode() {
    let mut app = app();
    let e = spawn(&mut app, "x\n", 0);
    app.world_mut().entity_mut(e).insert(TabMovesFocus);
    press(&mut app, e, KeyCode::Tab, Key::Tab);
    assert!(code_queued(&app, e).is_empty());
}

#[test]
fn escape_drops_extra_carets_and_keeps_focus() {
    let mut app = app();
    let e = spawn(&mut app, "ab\ncd\n", 1);
    app.world_mut()
        .get_mut::<SelectionState>(e)
        .unwrap()
        .selections
        .add_cursor(4);
    press(&mut app, e, KeyCode::Escape, Key::Escape);
    app.update();
    let carets = app
        .world()
        .get::<SelectionState>(e)
        .unwrap()
        .selections
        .iter()
        .count();
    assert_eq!(carets, 1);
}

#[test]
fn tab_is_left_to_focus_navigation_on_a_read_only_view() {
    let mut app = app();
    let e = spawn(&mut app, "x\n", 0);
    app.world_mut()
        .entity_mut(e)
        .insert(bevy::text::TextReadWriteMode::ReadOnly);
    press(&mut app, e, KeyCode::Tab, Key::Tab);
    assert!(code_queued(&app, e).is_empty());
}

#[test]
fn undo_follows_the_physical_key_on_a_non_latin_layout() {
    let mut app = app();
    let e = spawn(&mut app, "x\n", 0);
    hold(&mut app, COMMAND);
    // Ctrl+Z on a Russian layout.
    press(&mut app, e, KeyCode::KeyZ, Key::Character("я".into()));
    assert_eq!(code_queued(&app, e), vec![CodeEdit::Undo]);
}
