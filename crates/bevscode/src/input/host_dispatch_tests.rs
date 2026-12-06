//! Proof that a host without leafwing can still drive the editor.
//!
//! The `leafwing` feature is meant to gate a *dependency*, not behaviour: with
//! it off, [`execute_editor_action`] should still queue the matching command
//! on the focused editor, so a host that owns its input pipeline loses
//! nothing but the keybinding layer.
//!
//! That claim is only worth as much as a test that runs with the feature off —
//! so these deliberately do **not** name a leafwing type, and the module is not
//! feature-gated. They stand in for the host we are about to write in dawai.

#![cfg(test)]

use bevy::prelude::*;

use super::dispatch::{execute_editor_action, DispatchParams};
use super::keybindings::EditorAction;
use crate::types::marker::CodeEditor;

/// Drive one action per run, set by the test through this resource.
#[derive(Resource)]
struct RequestedAction(Option<EditorAction>);

/// A host-owned dispatch system: decides an action by whatever means it likes
/// (here, a resource the test writes) and calls into bevscode. This is the
/// shape a real host's `KeyCode -> EditorAction` system would take.
fn host_dispatch_system(
    mut requested: ResMut<RequestedAction>,
    mut params: DispatchParams,
    #[cfg(feature = "lsp")] pending: ResMut<
        crate::input::handlers::lsp_followup::PendingActionFollowup,
    >,
    #[cfg(feature = "lsp")] editor_query: Query<
        (
            &mut crate::types::CursorState,
            &mut crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>,
            &mut crate::types::GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(not(feature = "lsp"))] editor_query: Query<
        (
            &crate::types::CursorState,
            &crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>,
            &mut crate::types::GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(feature = "lsp")] lsp_query: super::dispatch::DispatchLspQuery,
) {
    let Some(action) = requested.0.take() else {
        return;
    };
    execute_editor_action(
        action,
        &mut params,
        #[cfg(feature = "lsp")]
        pending,
        editor_query,
        #[cfg(feature = "lsp")]
        lsp_query,
    );
}

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    // `InputPlugin` registers the KeyboardInput/MouseWheel/GamepadButtonChanged
    // messages that `InputFocusPlugin`'s dispatchers read. Note this is Bevy's
    // own input, not leafwing — bevscode still needs a focus notion regardless
    // of who binds the keys.
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    crate::test_support::add_text_plugins(&mut app);
    app.add_plugins(bevy::input_focus::InputFocusPlugin);
    app.insert_resource(RequestedAction(None));
    #[cfg(feature = "lsp")]
    app.init_resource::<crate::input::handlers::lsp_followup::PendingActionFollowup>();
    // `bevy_picking`'s input systems read `WindowEvent`, and a headless app has
    // no `WindowPlugin` to register it. Same workaround as `scroll_flicker_tests`.
    app.add_message::<bevy::window::WindowEvent>();
    // The editing plugin (which applies queued commands) and
    // `CodeEditorPlugin` (the IDE messages plus Save/Open).
    //
    // Deliberately *not* `EditorDispatchPlugin` — that is the keybinding
    // frontend, and the whole point is that a host works without it. Using the
    app.add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin);
    app.add_plugins(crate::plugin::CodeEditorPlugin);
    crate::test_support::add_editor_prerequisites(&mut app);
    app.add_systems(Update, host_dispatch_system);
    crate::test_support::finish(&mut app);
    app
}

/// Spawn a focused editor on `"hello\nworld\n"` with the caret at 0.
fn spawn_focused_editor(app: &mut App) -> Entity {
    let entity = app
        .world_mut()
        .spawn((
            CodeEditor,
            crate::types::CursorState::default(),
            crate::types::SelectionState::default(),
            crate::types::GotoLineState::default(),
            crate::settings::Misc::default(),
            crate::settings::AutoEdit::default(),
            crate::settings::Indentation::default(),
            crate::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                bevy_instanced_text_editor::RopeBuffer::new("hello\nworld\n"),
            ),
        ))
        .id();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(entity, bevy::input_focus::FocusCause::Navigated);
    entity
}

fn caret(app: &App, entity: Entity) -> usize {
    app.world()
        .get::<crate::types::SelectionState>(entity)
        .unwrap()
        .selections
        .primary()
        .head_offset()
        .0
}

fn text(app: &App, entity: Entity) -> String {
    app.world()
        .get::<crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(entity)
        .unwrap()
        .rope()
        .to_string()
}

/// The core claim: no leafwing anywhere, and a navigation action still moves
/// the caret.
#[test]
fn host_can_dispatch_without_leafwing() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app);

    app.world_mut().resource_mut::<RequestedAction>().0 = Some(EditorAction::MoveCursorRight);
    app.update();

    assert_eq!(caret(&app, entity), 1, "MoveCursorRight moves the caret");
}

/// Mutation guard for the test above: if `execute_editor_action` queued
/// the same motion whatever it was handed, the previous test would still
/// pass. A different action must do something different.
#[test]
fn a_different_action_does_not_move_right() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app);

    app.world_mut().resource_mut::<RequestedAction>().0 = Some(EditorAction::MoveCursorDown);
    app.update();

    assert_eq!(caret(&app, entity), 6, "MoveCursorDown goes to line 2");
}

/// `Misc::read_only` gating lives in the execution half, so it must still work
/// for a host that never touches leafwing. Without this, the read-only flag
/// would silently become leafwing-only.
#[test]
fn read_only_still_gates_mutating_actions_for_a_host() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app);
    app.world_mut()
        .entity_mut(entity)
        .get_mut::<crate::settings::Misc>()
        .unwrap()
        .read_only = true;

    app.world_mut().resource_mut::<RequestedAction>().0 = Some(EditorAction::DeleteForward);
    app.update();

    assert_eq!(
        text(&app, entity),
        "hello\nworld\n",
        "read_only must suppress a mutating action regardless of what selected it",
    );
}

/// The other side of the gate: a non-mutating action is unaffected by
/// `read_only`, so the test above is measuring the gate and not a dead path.
#[test]
fn read_only_leaves_navigation_alone() {
    let mut app = make_app();
    let entity = spawn_focused_editor(&mut app);
    app.world_mut()
        .entity_mut(entity)
        .get_mut::<crate::settings::Misc>()
        .unwrap()
        .read_only = true;

    app.world_mut().resource_mut::<RequestedAction>().0 = Some(EditorAction::MoveCursorRight);
    app.update();

    assert_eq!(
        caret(&app, entity),
        1,
        "read_only must not suppress navigation"
    );
}
