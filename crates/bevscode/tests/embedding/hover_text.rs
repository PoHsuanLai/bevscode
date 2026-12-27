//! A hover's text, selected and copied: presses, drags and keys go through
//! Bevy's own observers (picking events, press-to-focus, `TextInput`).

use std::time::Duration;

use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::tab_navigation::TabNavigationPlugin;
use bevy::input_focus::{pointer_focus::PointerFocusPlugin, FocusCause, FocusedInput, InputFocus};
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerDrag, PointerMove, PointerPress};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::text::{EditableText, TextLayoutInfo};
use bevy::ui_widgets::TextInputPlugin;
use bevy_code_editor::diagnostics::{Diagnostic, Severity};
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::types::{GotoLineField, GotoLineState};
use bevy_code_editor_lsp::lsp_ui::{
    HoverLifecycle, HoverText, LspHoverPopup, LspRenamePopup, RenameField,
};
use lsp_types::MarkupKind;

use super::popups::{cards, hover, pipeline_app_with, the_card};

const LONG: &str = "expected `Result<Vec<String>, Error>`, found `Option<Vec<String>>` \
    because the function returns early here";

/// The popups' app, with Bevy's text input and focus on press, a primary
/// window (focus is dispatched from it), and an editor laid out in it.
fn app() -> (App, Entity) {
    let mut app = pipeline_app_with(|app| {
        app.add_plugins((TextInputPlugin, TabNavigationPlugin, PointerFocusPlugin));
    });
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    let size = UVec2::new(1200, 800);
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: size,
                    scale_factor: 1.0,
                }),
                ..default()
            },
            viewport: Some(Viewport {
                physical_size: size,
                ..default()
            }),
            ..default()
        },
    ));
    let editor = app
        .world_mut()
        .spawn((
            CodeEditor,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ))
        .id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(editor, FocusCause::Navigated);
    app.update();
    (app, editor)
}

/// Show a hover with these diagnostics and answer, laid out.
fn show(app: &mut App, editor: Entity, diagnostics: &[&str], answer: &str) {
    let mut shown = hover(answer, MarkupKind::PlainText);
    shown.diagnostics = diagnostics
        .iter()
        .map(|message| Diagnostic {
            message: message.to_string(),
            severity: Severity::Error,
            ..default()
        })
        .collect();
    let mut popup = LspHoverPopup::default();
    popup.show(shown);
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    settle(app);
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
}

fn fields<F: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut query = world.query_filtered::<Entity, With<F>>();
    let mut found: Vec<_> = query.iter(world).collect();
    found.sort();
    found
}

fn focus(app: &App) -> Option<Entity> {
    app.world().resource::<InputFocus>().get()
}

fn pointer_at(position: Vec2) -> Pointer {
    let target = bevy::window::WindowRef::Primary
        .normalize(Some(Entity::PLACEHOLDER))
        .unwrap();
    Pointer::new(
        PointerId::Mouse,
        Location {
            target: bevy::camera::NormalizedRenderTarget::Window(target),
            position,
        },
    )
}

fn hit() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

/// The left and right ends of `entity`'s first line, just inside it.
fn ends(app: &App, entity: Entity) -> (Vec2, Vec2) {
    let node = app.world().get::<ComputedNode>(entity).unwrap();
    let center = app
        .world()
        .get::<UiGlobalTransform>(entity)
        .unwrap()
        .translation;
    let half = node.size() / 2.0;
    let y = center.y - half.y + 5.0;
    (
        Vec2::new(center.x - half.x + 0.5, y),
        Vec2::new(center.x + half.x - 0.5, y),
    )
}

fn press(app: &mut App, entity: Entity, at: Vec2, count: u8) {
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: pointer_at(at),
        button: PointerButton::Primary,
        hit: hit(),
        count,
    });
    app.world_mut().flush();
    app.update();
}

fn drag(app: &mut App, entity: Entity, from: Vec2, to: Vec2) {
    app.world_mut().trigger(PointerDrag {
        entity,
        pointer: pointer_at(to),
        button: PointerButton::Primary,
        distance: to - from,
        delta: to - from,
    });
    app.world_mut().flush();
    app.update();
}

fn key(app: &mut App, key: Key, code: KeyCode, text: Option<&str>) {
    let window = fields::<Window>(app)[0];
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: key.clone(),
            state,
            text: text.map(Into::into),
            repeat: false,
            window,
        });
        app.update();
    }
}

fn selected(app: &App, text: Entity) -> Option<String> {
    app.world()
        .get::<EditableText>(text)
        .unwrap()
        .editor()
        .selected_text()
        .map(str::to_string)
}

fn shown(app: &App, editor: Entity) -> bool {
    app.world()
        .get::<LspHoverPopup>(editor)
        .unwrap()
        .is_visible()
}

fn pass(app: &mut App, ms: u64) {
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(ms),
    ));
    app.update();
    app.update();
}

/// The hidden `Text` gives the input its room: every line of a wrapped
/// message, in a card no wider than it may get.
#[test]
fn a_wrapped_message_gets_the_room_it_needs() {
    let (mut app, editor) = app();
    let message = format!("{LONG}\nand a second line");
    show(&mut app, editor, &[&message], "");
    let text = fields::<HoverText>(&mut app)[0];
    let world = app.world();
    let node = world.get::<ComputedNode>(text).unwrap().size();
    let laid_out = world.get::<TextLayoutInfo>(text).unwrap().size;
    let siblings = world.get::<ChildOf>(text).unwrap().parent();
    let twin = world.get::<Children>(siblings).unwrap()[0];
    let twin = world.get::<TextLayoutInfo>(twin).unwrap().size;
    assert!(node.x > 100.0 && node.x <= 480.0, "{node}");
    assert!(
        laid_out.y > 13.0 * 1.2 * 2.5,
        "wrapped, and broken: {laid_out}"
    );
    assert_eq!(laid_out.y.ceil(), twin.y.ceil(), "the two wrap alike");
    assert!(node.y >= laid_out.y, "{node} fits {laid_out}");
}

#[test]
fn dragging_over_a_diagnostic_selects_it_and_past_the_card_keeps_the_hover() {
    let (mut app, editor) = app();
    show(&mut app, editor, &["mismatched types"], "");
    let text = fields::<HoverText>(&mut app)[0];
    let (left, right) = ends(&app, text);
    press(&mut app, text, left, 1);
    assert_eq!(focus(&app), Some(text), "the press focuses the text");
    drag(&mut app, text, left, right);
    assert_eq!(selected(&app, text).as_deref(), Some("mismatched types"));

    // The drag goes on over the editor: neither its moves nor the hiding
    // delay close the hover, though the pointer isn't on the card.
    app.world_mut()
        .get_mut::<HoverLifecycle>(editor)
        .unwrap()
        .arm_dismiss(100);
    app.world_mut().trigger(PointerMove {
        entity: editor,
        pointer: pointer_at(Vec2::new(900.0, 700.0)),
        hit: HitData::new(
            Entity::PLACEHOLDER,
            0.0,
            Some(Vec3::new(0.25, 0.4, 0.0)),
            None,
        ),
        delta: Vec2::splat(200.0),
    });
    app.world_mut().flush();
    pass(&mut app, 200);
    assert!(shown(&app, editor));
    assert_eq!(selected(&app, text).as_deref(), Some("mismatched types"));
}

#[test]
fn keys_in_a_hovers_text_select_but_edit_nothing() {
    #[derive(Resource, Default)]
    struct AtEditor(usize);
    let (mut app, editor) = app();
    // An app's keymap on the editor.
    app.init_resource::<AtEditor>();
    app.world_mut()
        .entity_mut(editor)
        .observe(|_: On<FocusedInput<KeyboardInput>>, mut seen: ResMut<AtEditor>| seen.0 += 1);
    show(&mut app, editor, &[], "plain words");
    let text = fields::<HoverText>(&mut app)[0];
    let (left, _) = ends(&app, text);
    press(&mut app, text, left, 1);
    key(
        &mut app,
        Key::Character("x".into()),
        KeyCode::KeyX,
        Some("x"),
    );
    key(&mut app, Key::Enter, KeyCode::Enter, Some("\r"));
    key(&mut app, Key::Backspace, KeyCode::Backspace, None);
    // Bevy's input lets Tab bubble.
    key(&mut app, Key::Tab, KeyCode::Tab, Some("\t"));
    let value = |app: &App| {
        app.world()
            .get::<EditableText>(text)
            .unwrap()
            .value()
            .to_string()
    };
    assert_eq!(value(&app), "plain words");
    assert_eq!(
        app.world().resource::<AtEditor>().0,
        0,
        "none is the editor's"
    );
    let buffer = app
        .world()
        .get::<bevy_code_editor::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>(
            editor,
        )
        .unwrap();
    assert_eq!(buffer.rope().len_chars(), 0, "nor the editor's text");
    press(&mut app, text, left, 2);
    assert_eq!(selected(&app, text).as_deref(), Some("plain"));
}

#[test]
fn escape_closes_the_hover_and_gives_the_editor_the_keys() {
    let (mut app, editor) = app();
    show(&mut app, editor, &["mismatched types"], "");
    let text = fields::<HoverText>(&mut app)[0];
    let (left, _) = ends(&app, text);
    press(&mut app, text, left, 1);
    key(&mut app, Key::Escape, KeyCode::Escape, None);
    assert!(!shown(&app, editor));
    assert!(cards(&mut app, editor).is_empty());
    assert_eq!(focus(&app), Some(editor));
}

/// From one of a hover's texts to another, or to the card's padding, the
/// hover stays; to something else, it closes.
#[test]
fn a_hover_closes_when_focus_leaves_it() {
    let (mut app, editor) = app();
    show(&mut app, editor, &["first", "second"], "");
    let texts = fields::<HoverText>(&mut app);
    for &text in &texts {
        let (left, _) = ends(&app, text);
        press(&mut app, text, left, 1);
        assert_eq!(focus(&app), Some(text));
        assert!(shown(&app, editor));
    }
    let (_, card) = the_card(&mut app, editor);
    press(&mut app, card, Vec2::ZERO, 1);
    assert_eq!(focus(&app), Some(texts[1]), "the card itself takes none");
    assert!(shown(&app, editor));

    // Even with the pointer still on the card (a key moved focus).
    app.world_mut()
        .get_mut::<HoverLifecycle>(editor)
        .unwrap()
        .pointer_in_popup = true;
    let elsewhere = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(elsewhere, FocusCause::Navigated);
    app.update();
    assert!(!shown(&app, editor));
    app.update();
    assert_eq!(focus(&app), Some(elsewhere), "focus isn't taken back");
}

/// A selection dragged into the part of a long hover its card clips
/// scrolls the card there; the wheel then isn't fought.
#[test]
fn selecting_past_a_long_cards_edge_scrolls_it() {
    let (mut app, editor) = app();
    let lines: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    show(&mut app, editor, &[], &lines.join("\n"));
    let text = fields::<HoverText>(&mut app)[0];
    let (_, card) = the_card(&mut app, editor);
    let scroll = |app: &App| app.world().get::<ScrollPosition>(card).unwrap().y;
    let (left, _) = ends(&app, text);
    press(&mut app, text, left, 1);
    settle(&mut app);
    assert_eq!(scroll(&app), 0.0, "what is pressed is in view");
    let shown = app.world().get::<ComputedNode>(card).unwrap().size().y;
    drag(&mut app, text, left, left + Vec2::new(0.0, shown + 60.0));
    settle(&mut app);
    let scrolled = scroll(&app);
    assert!(scrolled > 30.0, "followed the drag: {scrolled}");
    app.world_mut().get_mut::<ScrollPosition>(card).unwrap().y = 5.0;
    settle(&mut app);
    assert_eq!(scroll(&app), 5.0, "scrolled away by the wheel");
}

/// New content rebuilds the card under a focused text: the editor gets the
/// keys, and the new card isn't held open by the old text's focus.
#[test]
fn a_rebuilt_hover_gives_focus_back() {
    let (mut app, editor) = app();
    show(&mut app, editor, &["old"], "");
    let text = fields::<HoverText>(&mut app)[0];
    let (left, _) = ends(&app, text);
    press(&mut app, text, left, 1);
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(hover("new", MarkupKind::PlainText));
    settle(&mut app);
    assert!(app.world().get_entity(text).is_err());
    assert_eq!(focus(&app), Some(editor));
    assert!(shown(&app, editor));
    assert!(!app.world().get::<HoverLifecycle>(editor).unwrap().held());
}

/// A press in an open field places its caret. (It gave focus to the
/// editor, which closed the field.)
#[test]
fn a_press_in_a_text_field_keeps_it_open() {
    let (mut app, editor) = app();
    let mut rename = LspRenamePopup::Preparing {
        position: default(),
    };
    rename.enter_editing(default(), "origin".into());
    app.world_mut().entity_mut(editor).insert(rename);
    settle(&mut app);
    let field = fields::<RenameField>(&mut app)[0];
    let (left, _) = ends(&app, field);
    press(&mut app, field, left, 1);
    settle(&mut app);
    assert_eq!(focus(&app), Some(field));
    assert!(app
        .world()
        .get::<LspRenamePopup>(editor)
        .unwrap()
        .is_visible());

    *app.world_mut().get_mut::<LspRenamePopup>(editor).unwrap() = LspRenamePopup::Idle;
    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .active = true;
    settle(&mut app);
    let field = fields::<GotoLineField>(&mut app)[0];
    let (left, _) = ends(&app, field);
    press(&mut app, field, left, 1);
    settle(&mut app);
    assert_eq!(focus(&app), Some(field));
    assert!(app.world().get::<GotoLineState>(editor).unwrap().active);
}
