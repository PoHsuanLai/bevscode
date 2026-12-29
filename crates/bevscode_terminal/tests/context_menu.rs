//! A terminal's context menu: what it lists, what its items do, and that it
//! closes.

use bevscode::context_menu::ContextMenuAnchor;
use bevscode_terminal::context_menu::{TerminalMenuAction, TerminalMenuItem};
use bevscode_terminal::BevscodeTerminalPlugin;
use bevy::input_focus::{FocusCause, InputFocus, InputFocusPlugin};
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerPress};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::ui_widgets::popover::PopoverPlugin;
use bevy::ui_widgets::{Activate, MenuAction, MenuEvent, MenuPlugin};
use bevy_instanced_text::{InstancedText, SelectionState};
use bevy_terminal_emulator::prelude::*;
use TerminalMenuAction::{Copy, Paste, SelectAll};

#[derive(Resource, Default)]
struct Asked(Vec<TerminalMenuAction>);

/// Never updated: the menus' plugins are there to be found, and the tests
/// run observers only.
fn app() -> (App, Entity) {
    app_with(|app| {
        app.add_plugins((bevscode::BevscodePlugin, MenuPlugin, PopoverPlugin));
    })
}

fn app_with(menus: impl FnOnce(&mut App)) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputFocusPlugin, BevscodeTerminalPlugin));
    menus(&mut app);
    // Only this plugin's: the others would ask for what they need to run.
    BevscodeTerminalPlugin.finish(&mut app);
    app.init_resource::<Asked>()
        .add_observer(|_: On<TerminalCopySelection>, mut asked: ResMut<Asked>| asked.0.push(Copy))
        .add_observer(|_: On<TerminalPasteClipboard>, mut asked: ResMut<Asked>| {
            asked.0.push(Paste)
        });
    let terminal = app
        .world_mut()
        .spawn((
            TerminalView,
            InstancedText::<String>::new("$ ls  \nsrc   \n      \n"),
            ComputedNode {
                size: Vec2::new(400.0, 200.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
        ))
        .id();
    (app, terminal)
}

fn right_click(app: &mut App, terminal: Entity) {
    let window = bevy::window::WindowRef::Primary
        .normalize(Some(Entity::PLACEHOLDER))
        .unwrap();
    app.world_mut().trigger(PointerPress {
        entity: terminal,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(window),
                position: Vec2::ZERO,
            },
        ),
        button: PointerButton::Secondary,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, Some(Vec3::ZERO), None),
        count: 1,
    });
    app.world_mut().flush();
}

fn items(app: &mut App) -> Vec<(TerminalMenuAction, Entity)> {
    let mut items = app.world_mut().query::<(Entity, &TerminalMenuItem)>();
    let mut items: Vec<_> = items
        .iter(app.world())
        .map(|(entity, item)| (item.action, entity))
        .collect();
    items.sort_by_key(|(action, _)| *action as u8);
    items
}

fn listed(app: &mut App) -> Vec<TerminalMenuAction> {
    items(app).into_iter().map(|(action, _)| action).collect()
}

fn activate(app: &mut App, action: TerminalMenuAction) {
    let (_, entity) = *items(app).iter().find(|(a, _)| *a == action).unwrap();
    app.world_mut().trigger(Activate { entity });
    app.world_mut().flush();
}

#[test]
fn it_lists_what_the_terminal_can_do() {
    let (mut app, terminal) = app();
    right_click(&mut app, terminal);
    assert_eq!(listed(&mut app), [Paste, SelectAll], "nothing to copy");

    activate(&mut app, SelectAll);
    let selection = app.world().get::<SelectionState>(terminal).unwrap();
    let primary = selection.selections.primary();
    assert_eq!(
        (primary.start().0, primary.end().0),
        (0, "$ ls  \nsrc".len()),
        "not the blank rows"
    );

    right_click(&mut app, terminal);
    assert_eq!(listed(&mut app), [Copy, Paste, SelectAll], "one menu");
    activate(&mut app, Copy);
    activate(&mut app, Paste);
    assert_eq!(app.world().resource::<Asked>().0, [Copy, Paste]);

    app.world_mut()
        .entity_mut(terminal)
        .remove::<TerminalInput>();
    right_click(&mut app, terminal);
    assert_eq!(listed(&mut app), [Copy, SelectAll], "a read-only view");
}

/// Closed with focus in it, the menu gives the terminal focus back.
#[test]
fn it_closes_and_gives_focus_back() {
    let (mut app, terminal) = app();
    right_click(&mut app, terminal);
    let (_, item) = items(&mut app)[0];
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(item, FocusCause::Navigated);
    app.world_mut().trigger(MenuEvent {
        source: item,
        action: MenuAction::CloseAll,
    });
    app.world_mut().flush();
    let mut menus = app
        .world_mut()
        .query_filtered::<(), With<ContextMenuAnchor>>();
    assert_eq!(menus.iter(app.world()).count(), 0);
    assert!(items(&mut app).is_empty());
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(terminal));
}

/// An app that only themes its terminals has nothing to run a menu with.
#[test]
fn there_is_none_without_the_menu_plugins() {
    let (mut app, terminal) = app_with(|_| {});
    right_click(&mut app, terminal);
    assert!(items(&mut app).is_empty());
}
