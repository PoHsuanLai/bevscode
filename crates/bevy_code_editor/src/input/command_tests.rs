//! Commands target an editor, and the editor's own keys work without any
//! keymap (D9, B11).

#![cfg(test)]

use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::input::commands::{AddCursorBelow, ToggleFold, ToggleGotoLine};
use crate::test_support::{input_app, press_key, spawn_focused_editor};
use crate::text_view::InstancedText;
use crate::types::{FoldState, GotoLineState, SelectionState};

fn carets(app: &App, e: Entity) -> usize {
    app.world()
        .get::<SelectionState>(e)
        .unwrap()
        .selections
        .iter()
        .count()
}

fn text_of(app: &App, e: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(e)
        .unwrap()
        .rope()
        .to_string()
}

/// B11: commands used to act on whichever entity had focus.
#[test]
fn a_command_acts_on_the_editor_it_targets_not_the_focused_one() {
    let mut app = input_app();
    let other = spawn_focused_editor(&mut app, "a\nb\n");
    let focused = spawn_focused_editor(&mut app, "a\nb\n");

    app.world_mut().trigger(AddCursorBelow { entity: other });
    app.update();
    assert_eq!(carets(&app, other), 2, "the target gets the caret");
    assert_eq!(carets(&app, focused), 1, "the focused editor is untouched");
}

#[test]
fn fold_commands_reach_an_unfocused_editor() {
    let mut app = input_app();
    let editor = spawn_focused_editor(&mut app, "fn a() {\n    x\n}\n");
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .clear();
    app.world_mut()
        .get_mut::<FoldState>(editor)
        .unwrap()
        .regions
        .push(crate::types::FoldRegion::new(
            0,
            2,
            crate::types::FoldKind::Function,
        ));
    app.world_mut().trigger(ToggleFold { entity: editor });
    assert!(app.world().get::<FoldState>(editor).unwrap().regions[0].is_folded);
}

#[test]
fn fold_state_changed_is_triggered_on_the_editor() {
    #[derive(Resource, Default)]
    struct Seen(Vec<(Entity, usize, bool)>);

    let mut app = input_app();
    app.init_resource::<Seen>().add_observer(
        |ev: On<crate::types::events::FoldStateChanged>, mut seen: ResMut<Seen>| {
            seen.0.push((ev.entity, ev.start_line, ev.is_folded));
        },
    );
    let editor = spawn_focused_editor(&mut app, "fn a() {\n    x\n}\n");
    app.world_mut()
        .get_mut::<FoldState>(editor)
        .unwrap()
        .regions
        .push(crate::types::FoldRegion::new(
            0,
            2,
            crate::types::FoldKind::Function,
        ));
    app.update();
    app.world_mut().resource_mut::<Seen>().0.clear();

    app.world_mut().trigger(ToggleFold { entity: editor });
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, vec![(editor, 0, true)]);
}

#[test]
fn escape_closes_go_to_line_before_it_drops_extra_carets() {
    let mut app = input_app();
    let editor = spawn_focused_editor(&mut app, "ab\ncd\n");
    app.world_mut()
        .get_mut::<SelectionState>(editor)
        .unwrap()
        .selections
        .add_cursor(4);
    app.world_mut().trigger(ToggleGotoLine { entity: editor });
    assert!(app.world().get::<GotoLineState>(editor).unwrap().active);

    press_key(&mut app, KeyCode::Escape, Key::Escape, None);
    app.update();
    assert!(!app.world().get::<GotoLineState>(editor).unwrap().active);
    assert_eq!(
        carets(&app, editor),
        2,
        "that Escape only closed go-to-line"
    );

    press_key(&mut app, KeyCode::Escape, Key::Escape, None);
    app.update();
    assert_eq!(carets(&app, editor), 1);
}

#[test]
fn tab_indents_unless_tab_focus_mode_is_on() {
    let mut app = input_app();
    let editor = spawn_focused_editor(&mut app, "x\n");
    app.world_mut()
        .get_mut::<SelectionState>(editor)
        .unwrap()
        .selections
        .set_cursor(0);

    app.world_mut()
        .get_mut::<crate::settings::Misc>(editor)
        .unwrap()
        .tab_focus_mode = true;
    app.update();
    press_key(&mut app, KeyCode::Tab, Key::Tab, None);
    app.update();
    assert_eq!(
        text_of(&app, editor),
        "x\n",
        "Tab is left to focus navigation"
    );

    // Escape leaves tab focus mode.
    press_key(&mut app, KeyCode::Escape, Key::Escape, None);
    app.update();
    app.update();
    press_key(&mut app, KeyCode::Tab, Key::Tab, None);
    app.update();
    assert_ne!(text_of(&app, editor), "x\n", "Tab indents again");
}

#[test]
fn the_editor_is_in_tab_order_through_upstream() {
    let mut app = input_app();
    let editor = spawn_focused_editor(&mut app, "x\n");
    assert!(app
        .world()
        .get::<bevy::input_focus::tab_navigation::TabIndex>(editor)
        .is_some());
}

#[test]
fn a_queued_collapse_is_not_an_escape_press() {
    let mut app = input_app();
    let editor = spawn_focused_editor(&mut app, "ab\n");
    app.world_mut().trigger(ToggleGotoLine { entity: editor });
    app.world_mut()
        .get_mut::<bevy_instanced_text_editor::TextEditQueue>(editor)
        .unwrap()
        .queue_edit(bevy::text::TextEdit::CollapseSelection);
    app.update();
    assert!(
        app.world().get::<GotoLineState>(editor).unwrap().active,
        "only the Escape key closes go-to-line"
    );
}
