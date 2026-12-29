//! The editor context menu, drawn by Bevy's `MenuPopup`: what it lists,
//! where it opens, and its pointer and keys run through the editor's and
//! Bevy's own observers (picking events, keyboard dispatch to focus).

use std::time::Duration;

use bevscode::context_menu::{ContextMenuAnchor, ContextMenuSeparator};
use bevy::camera::visibility::VisibilitySystems;
use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::backend::HitData;
use bevy::picking::events::{PointerClick, PointerPress};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::ui_widgets::{MenuFocusState, MenuItem, MenuPopup};
use bevy_code_editor::context_menu::{
    groups, ContextMenuAppExt, EditorContextMenu, EditorContextMenuEntries, OpenContextMenu,
};
use bevy_code_editor::prelude::{CodeEditor, CursorState};
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::{RopeBuffer, TextEditQueue};

/// The entries the tests' actions ran, with the editor they ran on.
#[derive(Resource, Default)]
struct Ran(Vec<(&'static str, Entity)>);

fn record(name: &'static str) -> impl Fn(In<Entity>, ResMut<Ran>) {
    move |In(editor), mut ran| ran.0.push((name, editor))
}

/// Stands in for `VisibilityPlugin` (which wants the render assets):
/// Bevy's menu focuses only items visibility has reached.
fn everything_visible(mut nodes: Query<&mut InheritedVisibility>) {
    for mut visibility in &mut nodes {
        visibility.set_if_neq(InheritedVisibility::VISIBLE);
    }
}

/// The editor, Bevy's UI, picking, focus and menus, and a camera with a
/// render target so the editor is laid out; no window.
fn app() -> App {
    use bevy::time::TimePlugin;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
    app.add_plugins((
        TimePlugin,
        bevy::input::InputPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::scene::ScenePlugin,
        bevy::text::TextPlugin,
        bevy::picking::DefaultPickingPlugins,
        bevy::ui::UiPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>()
        .init_asset::<bevy::image::TextureAtlasLayout>()
        .init_resource::<Ran>()
        .add_systems(
            PostUpdate,
            everything_visible.in_set(VisibilitySystems::VisibilityPropagate),
        )
        .add_plugins(bevy_code_editor::plugin::CodeEditorPlugin)
        .add_plugins((bevy_markdown::BevyMarkdownPlugin, bevscode::BevscodePlugin))
        .add_plugins((
            bevy::ui_widgets::popover::PopoverPlugin,
            bevy::ui_widgets::MenuPlugin,
            bevy::ui_widgets::ButtonPlugin,
        ))
        .add_plugins((
            bevy::input_focus::InputDispatchPlugin,
            bevy_instanced_text::InstancedTextPlugin,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
        ))
        .add_context_menu_entry("test.go", "Go", groups::NAVIGATE, record("go"))
        .add_context_menu_entry("test.peek", "Peek", groups::NAVIGATE, record("peek"));
    app.finish();
    app.cleanup();
    // Bevy dispatches keys to focus only with a primary window.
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
    app
}

const TEXT: &str = "fn main() {\n    let x = 1;\n}\n";

fn editor(app: &mut App) -> Entity {
    let editor = app
        .world_mut()
        .spawn((
            CodeEditor,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(TEXT)),
        ))
        .id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(editor, FocusCause::Navigated);
    for _ in 0..3 {
        app.update();
    }
    editor
}

fn text(app: &App, editor: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(editor)
        .unwrap()
        .rope()
        .to_string()
}

/// Where the menu is open (at the pointer), to within float error.
fn open_at(app: &App, editor: Entity) -> Option<Vec2> {
    match menu(app, editor) {
        EditorContextMenu::Open { at } => at.map(|at| (at * 100.0).round() / 100.0),
        EditorContextMenu::Closed => None,
    }
}

fn menu(app: &App, editor: Entity) -> EditorContextMenu {
    *app.world().get::<EditorContextMenu>(editor).unwrap()
}

/// An absolute node's `left` and `top`, to within float error.
fn rounded(node: &Node) -> Vec2 {
    let (Val::Px(x), Val::Px(y)) = (node.left, node.top) else {
        panic!("not placed in pixels: {node:?}");
    };
    (Vec2::new(x, y) * 100.0).round() / 100.0
}

fn focus(app: &App) -> Option<Entity> {
    app.world().resource::<InputFocus>().get()
}

/// The drawn menu under `editor`: its anchor and its `MenuPopup`.
fn drawn(app: &mut App, editor: Entity) -> Option<(Entity, Entity)> {
    let world = app.world_mut();
    let mut anchors = world.query_filtered::<(Entity, &ChildOf), With<ContextMenuAnchor>>();
    let anchors: Vec<Entity> = anchors
        .iter(world)
        .filter(|(_, c)| c.parent() == editor)
        .map(|(e, _)| e)
        .collect();
    assert!(anchors.len() <= 1, "one menu at most: {anchors:?}");
    let anchor = *anchors.first()?;
    let frame = world.get::<Children>(anchor)?[0];
    let popup = world.get::<Children>(frame)?[0];
    assert!(world.get::<MenuPopup>(popup).is_some());
    Some((anchor, popup))
}

/// The items of `popup`: label, keys, and whether a separator is above.
fn items(app: &App, popup: Entity) -> Vec<(Entity, String, Option<String>, bool)> {
    let world = app.world();
    let mut out = Vec::new();
    let mut separated = false;
    for child in world.get::<Children>(popup).unwrap().iter() {
        if world.get::<ContextMenuSeparator>(child).is_some() {
            separated = true;
            continue;
        }
        assert!(world.get::<MenuItem>(child).is_some());
        let texts: Vec<String> = world
            .get::<Children>(child)
            .unwrap()
            .iter()
            .map(|t| world.get::<Text>(t).unwrap().0.clone())
            .collect();
        out.push((
            child,
            texts[0].clone(),
            texts.get(1).cloned(),
            std::mem::take(&mut separated),
        ));
    }
    out
}

fn pointer() -> bevy::picking::events::Pointer {
    let target = bevy::window::WindowRef::Primary
        .normalize(Some(Entity::PLACEHOLDER))
        .unwrap();
    bevy::picking::events::Pointer::new(
        PointerId::Mouse,
        Location {
            target: bevy::camera::NormalizedRenderTarget::Window(target),
            position: Vec2::ZERO,
        },
    )
}

/// A press of `button` on `entity` at node-local logical pixels `at`.
fn press(app: &mut App, entity: Entity, button: PointerButton, at: Vec2) {
    let computed = app.world().get::<ComputedNode>(entity).unwrap();
    let size = computed.size() * computed.inverse_scale_factor();
    let normalized = at / size - Vec2::splat(0.5);
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: pointer(),
        button,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, Some(normalized.extend(0.0)), None),
        count: 1,
    });
    app.world_mut().flush();
}

/// A primary click on a menu item, as Bevy's picking sends it: a press,
/// then the click.
fn click(app: &mut App, entity: Entity) {
    press(app, entity, PointerButton::Primary, Vec2::ONE);
    app.world_mut().trigger(PointerClick {
        entity,
        pointer: pointer(),
        button: PointerButton::Primary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        duration: Duration::ZERO,
        count: 1,
    });
    app.world_mut().flush();
}

fn key(app: &mut App, key_code: KeyCode, logical_key: Key) {
    let text = match &logical_key {
        Key::Character(c) => Some(c.clone()),
        _ => None,
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: logical_key.clone(),
            state,
            text: text.clone().filter(|_| state == ButtonState::Pressed),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }
    app.update();
}

/// Open from the keyboard (`OpenContextMenu`) and let Bevy's menu take
/// focus.
fn open(app: &mut App, editor: Entity) -> Entity {
    app.world_mut().trigger(OpenContextMenu { entity: editor });
    app.update();
    app.update();
    drawn(app, editor).expect("a menu").1
}

#[test]
fn the_menu_lists_its_entries_by_group_with_their_keys() {
    let mut app = app();
    app.world_mut()
        .resource_mut::<EditorContextMenuEntries>()
        .set_keys("editor.copy", "Ctrl+C");
    let editor = editor(&mut app);
    let popup = open(&mut app, editor);
    let items = items(&app, popup);
    let shown: Vec<(&str, Option<&str>, bool)> = items
        .iter()
        .map(|(_, label, keys, sep)| (label.as_str(), keys.as_deref(), *sep))
        .collect();
    assert_eq!(
        shown,
        [
            ("Go", None, false),
            ("Peek", None, false),
            ("Cut", None, true),
            ("Copy", Some("Ctrl+C"), false),
            ("Paste", None, false),
        ]
    );
}

/// Entries are asked for as the menu opens: a read-only editor's menu has
/// no Cut or Paste, and gets them back once editable. A right-click that
/// changes the list with the menu open redraws it, with focus.
#[test]
fn an_entry_is_listed_only_where_its_condition_holds() {
    #[derive(Resource)]
    struct CanPeek(bool);
    let mut app = app();
    app.insert_resource(CanPeek(false))
        .show_context_menu_entry_when("test.peek", |_: In<Entity>, can: Res<CanPeek>| can.0);
    let editor = editor(&mut app);
    let read_only = |app: &mut App, to: bool| {
        app.world_mut()
            .get_mut::<bevy_code_editor::settings::Misc>(editor)
            .unwrap()
            .read_only = to;
    };
    let labels = |app: &App, popup: Entity| -> Vec<String> {
        items(app, popup).into_iter().map(|i| i.1).collect()
    };
    read_only(&mut app, true);
    let popup = open(&mut app, editor);
    assert_eq!(labels(&app, popup), ["Go", "Copy"]);

    read_only(&mut app, false);
    app.world_mut().resource_mut::<CanPeek>().0 = true;
    app.update();
    assert_eq!(labels(&app, popup), ["Go", "Copy"], "as it opened");
    press(
        &mut app,
        editor,
        PointerButton::Secondary,
        Vec2::new(60.0, 10.0),
    );
    app.update();
    app.update();
    let (_, popup) = drawn(&mut app, editor).expect("still open");
    assert_eq!(labels(&app, popup), ["Go", "Peek", "Cut", "Copy", "Paste"]);
    assert_eq!(focus(&app), Some(items(&app, popup)[0].0));
}

/// Opening one editor's menu leaves another's open one as it was listed.
#[test]
fn a_menu_opening_does_not_relist_another() {
    use bevy_code_editor::context_menu::ShownContextMenuEntries;
    #[derive(Resource)]
    struct CanPeek(bool);
    let mut app = app();
    app.insert_resource(CanPeek(false))
        .show_context_menu_entry_when("test.peek", |_: In<Entity>, can: Res<CanPeek>| can.0);
    let (first, second) = (editor(&mut app), editor(&mut app));
    let listed = |app: &App, e: Entity| {
        app.world()
            .get::<ShownContextMenuEntries>(e)
            .unwrap()
            .0
            .len()
    };
    let open = |app: &mut App, e: Entity| {
        *app.world_mut().get_mut::<EditorContextMenu>(e).unwrap() =
            EditorContextMenu::Open { at: None };
        app.world_mut().run_schedule(PostUpdate);
    };
    open(&mut app, first);
    assert_eq!(listed(&app, first), 4);
    app.world_mut().resource_mut::<CanPeek>().0 = true;
    open(&mut app, first);
    assert_eq!(listed(&app, first), 5, "opened again");
    app.world_mut().resource_mut::<CanPeek>().0 = false;
    open(&mut app, second);
    assert_eq!((listed(&app, first), listed(&app, second)), (5, 4));
}

#[test]
fn a_menu_with_nothing_to_list_does_not_open() {
    let mut app = app();
    app.world_mut()
        .resource_mut::<EditorContextMenuEntries>()
        .0
        .clear();
    let editor = editor(&mut app);
    app.world_mut().trigger(OpenContextMenu { entity: editor });
    app.update();
    app.update();
    assert_eq!(menu(&app, editor), EditorContextMenu::Closed);
    assert!(drawn(&mut app, editor).is_none());
    assert_eq!(focus(&app), Some(editor));
}

#[test]
fn opened_from_the_keyboard_it_is_at_the_caret_and_has_focus() {
    let mut app = app();
    let editor = editor(&mut app);
    app.world_mut()
        .get_mut::<CursorState>(editor)
        .unwrap()
        .position
        .0 = 14;
    let popup = open(&mut app, editor);
    let (anchor, _) = drawn(&mut app, editor).unwrap();
    assert_eq!(
        app.world()
            .get::<bevy_code_editor::popup::TextAnchor>(anchor)
            .map(|a| a.offset),
        Some(14)
    );
    assert_eq!(
        app.world().get::<MenuFocusState>(popup),
        Some(&MenuFocusState::Open)
    );
    assert_eq!(focus(&app), Some(items(&app, popup)[0].0));
}

#[test]
fn clicking_an_item_runs_it_on_the_editor_closes_the_menu_and_refocuses() {
    let mut app = app();
    let editor = editor(&mut app);
    let popup = open(&mut app, editor);
    let peek = items(&app, popup)[1].0;
    click(&mut app, peek);
    app.update();
    assert_eq!(app.world().resource::<Ran>().0, [("peek", editor)]);
    assert_eq!(menu(&app, editor), EditorContextMenu::Closed);
    app.update();
    assert!(drawn(&mut app, editor).is_none());
    assert_eq!(focus(&app), Some(editor));
}

#[test]
fn arrows_move_between_items_and_enter_runs_one() {
    let mut app = app();
    let editor = editor(&mut app);
    let popup = open(&mut app, editor);
    let items = items(&app, popup);
    key(&mut app, KeyCode::ArrowDown, Key::ArrowDown);
    assert_eq!(focus(&app), Some(items[1].0));
    key(&mut app, KeyCode::Enter, Key::Enter);
    app.update();
    assert_eq!(app.world().resource::<Ran>().0, [("peek", editor)]);
    assert_eq!(menu(&app, editor), EditorContextMenu::Closed);
    assert_eq!(focus(&app), Some(editor));
    // Enter went to the menu, not the editor.
    assert_eq!(text(&app, editor), TEXT);
}

#[test]
fn escape_closes_the_menu_and_typing_reaches_nothing() {
    let mut app = app();
    let editor = editor(&mut app);
    open(&mut app, editor);
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()));
    assert_eq!(text(&app, editor), TEXT, "typing with the menu open");
    assert!(menu(&app, editor).is_open());
    key(&mut app, KeyCode::Escape, Key::Escape);
    app.update();
    assert_eq!(menu(&app, editor), EditorContextMenu::Closed);
    assert!(drawn(&mut app, editor).is_none());
    assert_eq!(focus(&app), Some(editor));
    // And the editor has the keys again.
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()));
    assert_eq!(text(&app, editor), format!("a{TEXT}"));
}

#[test]
fn focus_leaving_the_menu_closes_it() {
    let mut app = app();
    let editor = editor(&mut app);
    open(&mut app, editor);
    let elsewhere = app.world_mut().spawn(Node::default()).id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(elsewhere, FocusCause::Pressed);
    app.update();
    app.update();
    assert_eq!(menu(&app, editor), EditorContextMenu::Closed);
    assert!(drawn(&mut app, editor).is_none());
    assert_eq!(focus(&app), Some(elsewhere), "focus stays where it went");
}

#[test]
fn a_right_click_moves_the_caret_and_opens_the_menu_there() {
    let mut app = app();
    let editor = editor(&mut app);
    let at = Vec2::new(200.0, 30.0);
    press(&mut app, editor, PointerButton::Secondary, at);
    assert_eq!(open_at(&app, editor), Some(at));
    let caret = app.world().get::<CursorState>(editor).unwrap().position.0;
    assert!(caret > 11, "on the second line: {caret}");
    app.update();
    app.update();
    let (anchor, popup) = drawn(&mut app, editor).expect("a menu");
    let node = app.world().get::<Node>(anchor).unwrap();
    assert_eq!(rounded(node), at);
    assert_eq!(focus(&app), Some(items(&app, popup)[0].0));
    // A primary press doesn't open it.
    let mut app2 = self::app();
    let editor2 = self::editor(&mut app2);
    press(&mut app2, editor2, PointerButton::Primary, at);
    assert_eq!(menu(&app2, editor2), EditorContextMenu::Closed);
}

#[test]
fn a_right_click_in_the_selection_keeps_it() {
    let mut app = app();
    let editor = editor(&mut app);
    {
        let mut entity = app.world_mut().entity_mut(editor);
        let mut cursor = *entity.get::<CursorState>().unwrap();
        cursor.position.0 = TEXT.len();
        let mut selection = entity
            .get_mut::<bevy_code_editor::types::SelectionState>()
            .unwrap();
        selection.apply_primary_with_anchor(&cursor, 0);
        *entity.get_mut::<CursorState>().unwrap() = cursor;
    }
    press(
        &mut app,
        editor,
        PointerButton::Secondary,
        Vec2::new(40.0, 10.0),
    );
    let selected = |app: &App| -> Vec<(usize, usize)> {
        app.world()
            .get::<bevy_code_editor::types::SelectionState>(editor)
            .unwrap()
            .selection_ranges()
            .iter()
            .map(|(start, end)| (start.0, end.0))
            .collect()
    };
    assert!(menu(&app, editor).is_open());
    assert_eq!(selected(&app), [(0, TEXT.len())]);
    // The menu takes focus from the editor, which used to drop it.
    app.update();
    app.update();
    assert!(focus(&app).is_some_and(|focused| focused != editor));
    assert_eq!(selected(&app), [(0, TEXT.len())]);
    // So does anything else that takes focus, or nothing having it.
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(editor, bevy::input_focus::FocusCause::Navigated);
    app.update();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .clear();
    app.update();
    app.update();
    assert_eq!(selected(&app), [(0, TEXT.len())]);
}

#[test]
fn a_second_right_click_moves_the_open_menu() {
    let mut app = app();
    let editor = editor(&mut app);
    press(
        &mut app,
        editor,
        PointerButton::Secondary,
        Vec2::new(200.0, 30.0),
    );
    app.update();
    app.update();
    let (anchor, popup) = drawn(&mut app, editor).expect("a menu");
    let at = Vec2::new(60.0, 10.0);
    press(&mut app, editor, PointerButton::Secondary, at);
    app.update();
    app.update();
    assert_eq!(open_at(&app, editor), Some(at));
    let (moved, same_popup) = drawn(&mut app, editor).expect("still open");
    assert_eq!((moved, same_popup), (anchor, popup));
    assert_eq!(rounded(app.world().get::<Node>(anchor).unwrap()), at);
    assert_eq!(focus(&app), Some(items(&app, popup)[0].0));
}

/// Cut runs the editor's own: the test has no system clipboard, which a
/// cut writes first, so this checks it reaches the editor's queue.
#[test]
fn cut_from_the_menu_queues_the_editors_cut() {
    let mut app = app();
    let editor = editor(&mut app);
    let popup = open(&mut app, editor);
    let cut = items(&app, popup)
        .into_iter()
        .find(|i| i.1 == "Cut")
        .unwrap()
        .0;
    click(&mut app, cut);
    let queue = app.world().get::<TextEditQueue>(editor).unwrap();
    assert!(
        matches!(queue.pending(), [bevy::text::TextEdit::Cut]),
        "{:?}",
        queue.pending()
    );
    app.update();
    assert!(app.world().get::<TextEditQueue>(editor).unwrap().is_empty());
    assert!(drawn(&mut app, editor).is_none(), "the menu is gone");
}

/// Another view's menu, drawn with `spawn_context_menu`, stays until that
/// view closes it, whatever the editors' menus do.
#[test]
fn another_views_menu_is_left_alone() {
    use bevscode::context_menu::{context_menu_node, spawn_context_menu, ContextMenuEntryRow};
    let mut app = app();
    let editor = editor(&mut app);
    let view = app
        .world_mut()
        .spawn((Node::default(), InheritedVisibility::VISIBLE))
        .id();
    let computed = *app.world().get::<ComputedNode>(view).unwrap();
    let mut commands = app.world_mut().commands();
    let row = ContextMenuEntryRow {
        label: "Copy".into(),
        keys: None,
        group: 0,
        item: (),
    };
    let anchor = spawn_context_menu(&mut commands, view, [row], default());
    commands
        .entity(anchor)
        .insert(context_menu_node(Vec2::ZERO, &computed));
    app.world_mut().flush();
    app.update();
    app.update();
    let (_, popup) = drawn(&mut app, view).expect("still open");
    let item = items(&app, popup)[0].0;
    assert_eq!(focus(&app), Some(item));

    app.world_mut().trigger(OpenContextMenu { entity: editor });
    app.update();
    assert!(drawn(&mut app, editor).is_some());
}
