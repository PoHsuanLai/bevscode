//! The editor context menu's view: Bevy's `MenuPopup`, drawn from
//! bevy_code_editor's [`EditorContextMenu`] and
//! [`EditorContextMenuEntries`].
//!
//! The card is under a node in the editor (at the right-click, or a
//! [`TextAnchor`] at the caret), so the menu's `MenuEvent`s bubble to the
//! editor, which closes it on `CloseAll` and takes focus back on
//! `FocusRoot`. Bevy's menu does the rest: arrows, Home and End move
//! between items, Enter, Space or a click activates one, Escape or a
//! click outside closes it.
//!
//! [`spawn_context_menu`] draws the same menu for another view, with its own
//! items; `bevscode_terminal` does for terminals.

use bevy::ecs::entity::EntityHashMap;
use bevy::feathers::palette;
use bevy::feathers::tokens::{MENUITEM_BG_HOVER, MENUITEM_TEXT, MENU_BG, MENU_BORDER, TEXT_DIM};
use bevy::input_focus::tab_navigation::{NavAction, TabIndex};
use bevy::input_focus::InputFocus;
use bevy::picking::events::{PointerMove, PointerPress};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::OverrideClip;
use bevy::ui_widgets::popover::{Popover, PopoverAlign, PopoverPlacement, PopoverSide};
use bevy::ui_widgets::{MenuFocusState, MenuItem, MenuPopup};
use bevy_code_editor::context_menu::{
    ContextMenuItem, ContextMenuSystems, EditorContextMenu, EditorContextMenuEntries,
    ShownContextMenuEntries,
};
use bevy_code_editor::popup::TextAnchor;
use bevy_code_editor::prelude::{CodeEditor, CursorState};

use crate::sync::{ThemedBackground, ThemedText};

/// The node in an editor its context menu is placed against.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ContextMenuAnchor;

/// A [`ContextMenuAnchor`] of an editor's menu, which
/// [`sync_context_menus`] keeps; other views' menus are theirs to close.
#[derive(Component)]
pub(crate) struct EditorMenuAnchor;

/// A line between two groups of a drawn context menu.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ContextMenuSeparator;

/// A row of a drawn context menu that does something, an editor's or
/// another view's: highlighted under the pointer or with focus.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ContextMenuRow;

/// Over the editor's popups (110): the menu has the keys while it's open.
const MENU_Z: i32 = 120;
const FONT_SIZE: f32 = 13.0;
const ROW_HEIGHT: f32 = 24.0;

type MenuEditor<'a> = (
    Entity,
    Ref<'a, EditorContextMenu>,
    Ref<'a, ShownContextMenuEntries>,
    &'a CursorState,
    &'a ComputedNode,
    Option<&'a TextFont>,
);

/// Spawn, move or despawn each editor's context menu. Runs before Bevy's
/// menu takes focus for a new menu: a menu opened again where it already
/// is (a right-click with it open) is set opening now, so Bevy gives it
/// focus back this frame instead of closing it for having lost it.
pub(crate) fn sync_context_menus(
    editors: Query<MenuEditor, With<CodeEditor>>,
    anchors: Query<(Entity, &ChildOf, &Children), With<EditorMenuAnchor>>,
    mut popups: Query<&mut MenuFocusState, With<MenuPopup>>,
    frames: Query<&Children>,
    entries: Res<EditorContextMenuEntries>,
    mut commands: Commands,
) {
    let mut existing: EntityHashMap<(Entity, Entity)> = anchors
        .iter()
        .filter_map(|(anchor, child_of, children)| {
            let card = children
                .iter()
                .find_map(|frame| frames.get(frame).ok()?.first().copied());
            Some((child_of.parent(), (anchor, card?)))
        })
        .collect();
    for (editor, menu, listed, cursor, computed, font) in &editors {
        let relisted = listed.is_changed() || entries.is_changed();
        let shown = existing.remove(&editor);
        let EditorContextMenu::Open { at } = *menu else {
            if let Some((anchor, _)) = shown {
                commands.entity(anchor).despawn();
            }
            continue;
        };
        if !menu.is_changed() && !relisted && shown.is_some() {
            continue;
        }
        let anchor = match shown {
            Some((anchor, card)) if !relisted => {
                if let Ok(mut state) = popups.get_mut(card) {
                    *state = MenuFocusState::Opening(NavAction::First);
                }
                anchor
            }
            _ => {
                if let Some((anchor, _)) = shown {
                    commands.entity(anchor).despawn();
                }
                let font = font.map(|f| f.font.clone()).unwrap_or_default();
                let rows = listed.0.iter().filter_map(|&index| {
                    let entry = entries.0.get(index)?;
                    Some(ContextMenuEntryRow {
                        label: entry.label.clone(),
                        keys: entry.keys.clone(),
                        group: entry.group,
                        item: ContextMenuItem {
                            editor,
                            entry: index,
                        },
                    })
                });
                let anchor = spawn_context_menu(&mut commands, editor, rows, font);
                commands.entity(anchor).insert(EditorMenuAnchor);
                anchor
            }
        };
        place(&mut commands, anchor, at, cursor, computed);
    }
    for &(anchor, _) in existing.values() {
        commands.entity(anchor).despawn();
    }
}

/// The [`ContextMenuAnchor`]'s node for a menu at `at`, in logical pixels
/// from the corner of `host`, the node it is under.
pub fn context_menu_node(at: Vec2, host: &ComputedNode) -> Node {
    // An absolute node's `left`/`top` are from inside the border.
    let at = at - host.border.min_inset * host.inverse_scale_factor();
    Node {
        position_type: PositionType::Absolute,
        left: px(at.x),
        top: px(at.y),
        ..default()
    }
}

/// At the right-click (`at`, from the editor's corner) or the caret.
fn place(
    commands: &mut Commands,
    anchor: Entity,
    at: Option<Vec2>,
    cursor: &CursorState,
    editor: &ComputedNode,
) {
    let mut anchor = commands.entity(anchor);
    match at {
        Some(at) => {
            anchor
                .remove::<TextAnchor>()
                .insert(context_menu_node(at, editor));
        }
        None => {
            anchor.insert(TextAnchor {
                offset: cursor.position.0,
            });
        }
    }
}

/// A row to draw in a context menu: what [`spawn_context_menu`] takes.
pub struct ContextMenuEntryRow<B: Bundle> {
    pub label: String,
    /// The keys that do the same, shown beside the label.
    pub keys: Option<String>,
    /// A separator is drawn where this changes from one row to the next.
    pub group: u32,
    /// Put on the row's [`MenuItem`]: what tells an `Activate` observer
    /// which entry it is, and for whom.
    pub item: B,
}

/// Draw a context menu under `host`, the way an editor's is drawn: a Bevy
/// [`MenuPopup`] that takes focus, whose `MenuEvent`s bubble to `host`.
/// Returns its [`ContextMenuAnchor`]: place it (see [`context_menu_node`])
/// and despawn it to close the menu.
pub fn spawn_context_menu<B: Bundle>(
    commands: &mut Commands,
    host: Entity,
    rows: impl IntoIterator<Item = ContextMenuEntryRow<B>>,
    font: FontSource,
) -> Entity {
    let font = TextFont {
        font,
        ..TextFont::from_font_size(FONT_SIZE)
    };
    let anchor = commands
        .spawn((
            ContextMenuAnchor,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ChildOf(host),
        ))
        .id();
    let frame = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
            Popover {
                positions: [PopoverSide::Bottom, PopoverSide::Top]
                    .into_iter()
                    .map(|side| PopoverPlacement {
                        side,
                        align: PopoverAlign::Start,
                        gap: 2.0,
                    })
                    .collect(),
                window_margin: 8.0,
            },
            OverrideClip,
            GlobalZIndex(MENU_Z),
            ChildOf(anchor),
        ))
        .id();
    let mut card = commands.spawn((
        MenuPopup::default(),
        MenuFocusState::Opening(NavAction::First),
        Node {
            flex_direction: FlexDirection::Column,
            min_width: px(200),
            padding: UiRect::vertical(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        ThemedBackground {
            token: MENU_BG,
            fallback: palette::GRAY_1,
        },
        crate::sync::ThemedBorder {
            token: MENU_BORDER,
            fallback: palette::WARM_GRAY_1,
        },
        BoxShadow::new(
            Srgba::BLACK.with_alpha(0.9).into(),
            px(0),
            px(0),
            px(1),
            px(4),
        ),
        ChildOf(frame),
    ));
    // Presses and moves on the menu are not the editor's.
    card.observe(|mut press: On<PointerPress>| press.propagate(false))
        .observe(|mut moved: On<PointerMove>| moved.propagate(false));
    card.with_children(|card| {
        let mut group = None;
        for entry in rows {
            if group.is_some_and(|g| g != entry.group) {
                card.spawn((
                    ContextMenuSeparator,
                    Node {
                        height: px(1),
                        margin: UiRect::vertical(px(4)),
                        ..default()
                    },
                    ThemedBackground {
                        token: MENU_BORDER,
                        fallback: palette::WARM_GRAY_1,
                    },
                    Pickable::IGNORE,
                ));
            }
            group = Some(entry.group);
            card.spawn((
                MenuItem,
                TabIndex(0),
                Hovered::default(),
                ContextMenuRow,
                entry.item,
                Node {
                    height: px(ROW_HEIGHT),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(24),
                    padding: UiRect::horizontal(px(12)),
                    ..default()
                },
                ThemedBackground {
                    token: MENU_BG,
                    fallback: palette::GRAY_1,
                },
            ))
            .with_children(|item| {
                item.spawn((
                    Text::new(entry.label),
                    font.clone(),
                    ThemedText {
                        token: MENUITEM_TEXT,
                        fallback: palette::LIGHT_GRAY_1,
                    },
                    Pickable::IGNORE,
                ));
                if let Some(keys) = entry.keys {
                    item.spawn((
                        Text::new(keys),
                        font.clone(),
                        ThemedText {
                            token: TEXT_DIM,
                            fallback: palette::LIGHT_GRAY_2,
                        },
                        Pickable::IGNORE,
                    ));
                }
            });
        }
    });
    anchor
}

/// The item under the pointer, or with focus, is highlighted.
pub(crate) fn highlight_context_menu_items(
    mut items: Query<(Entity, &Hovered, &mut ThemedBackground), With<ContextMenuRow>>,
    focus: Res<InputFocus>,
) {
    for (item, hovered, mut background) in &mut items {
        let lit = hovered.get() || focus.get() == Some(item);
        let token = if lit { MENUITEM_BG_HOVER } else { MENU_BG };
        if background.token != token {
            background.token = token;
        }
    }
}

pub(crate) fn add_systems(app: &mut App, set: impl SystemSet + Copy) {
    // bevy_code_editor's plugin adds it with the editor's entries; a
    // test app drawing a menu without the plugin has none.
    app.init_resource::<EditorContextMenuEntries>()
        .register_type::<ContextMenuAnchor>()
        .register_type::<ContextMenuSeparator>()
        .register_type::<ContextMenuRow>()
        .add_systems(
            PostUpdate,
            (
                // Bevy's menu gives focus only to an item visibility has
                // reached, and closes a menu that hasn't taken focus: a
                // menu spawned after visibility propagates would close in
                // the frame it opens.
                sync_context_menus
                    .after(ContextMenuSystems::Entries)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
                highlight_context_menu_items,
            )
                .in_set(set)
                .before(bevy::ui_widgets::MenuFocusSystem),
        );
}
