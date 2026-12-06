//! Code-actions popup renderer.
//!
//! Mirrors the completion popup row layout: a vertical list with one
//! row per action, the selected row highlighted with the tempera accent
//! background. Icons are pre-resolved Unicode glyphs from the sync
//! layer for now.

use bevy::picking::events::{PointerClick, PointerPress};
use bevy::prelude::*;

use crate::input::commands::ApplyCodeAction;
use crate::lsp_ui::components::{CodeActionItemData, CodeActionsPopupData};
use crate::lsp_ui::state::CodeActionsLifecycle;
use crate::ui_kit::PopupChrome;

use super::anchor::{PopupAnchor, PopupPlacement};
use super::chrome::{apply_chrome, attach_popup_observers, clear_children, PopupTarget};

pub fn update_code_actions_popup(
    mut commands: Commands,
    mut popups: super::chrome::PopupUpdateQuery<CodeActionsPopupData>,
    mut lifecycles: Query<&mut CodeActionsLifecycle>,
    anchor: PopupAnchor,
    chrome: PopupChrome,
) {
    for (entity, data, mut node, children, observers_attached) in popups.iter_mut() {
        let placed = apply_chrome(
            &mut commands,
            entity,
            &mut node,
            &anchor,
            &chrome,
            &PopupTarget {
                editor: data.editor,
                line: data.line,
                character: data.character,
                size: Vec2::new(data.width, data.height),
                placement: PopupPlacement::PreferBelow,
            },
        );
        clear_children(&mut commands, children);
        if placed.is_none() {
            continue;
        }

        if let Ok(mut lc) = lifecycles.get_mut(data.editor) {
            if lc.popup_entity != Some(entity) {
                lc.popup_entity = Some(entity);
            }
        }
        if !observers_attached {
            attach_popup_observers::<CodeActionsLifecycle>(&mut commands, entity, data.editor);
            // A press on the list is not a press on the text under it.
            commands
                .entity(entity)
                .observe(|mut press: On<PointerPress>| press.propagate(false))
                .observe(|mut click: On<PointerClick>| click.propagate(false));
        }

        let row_count = data
            .actions
            .len()
            .clamp(1, crate::lsp_ui::state::CODE_ACTIONS_MAX);
        let row_height = data.height / row_count as f32;

        let editor = data.editor;
        commands.entity(entity).with_children(|p| {
            for (index, action) in data.actions.iter().enumerate() {
                let selected = index == data.selected_index;
                spawn_action_row(p, action, selected, row_height, &chrome).observe(
                    move |_: On<PointerClick>, mut commands: Commands| {
                        commands.trigger(ApplyCodeAction {
                            entity: editor,
                            index,
                        });
                    },
                );
            }
        });
    }
}

fn spawn_action_row<'a>(
    parent: &'a mut ChildSpawnerCommands,
    action: &CodeActionItemData,
    selected: bool,
    height: f32,
    chrome: &PopupChrome,
) -> EntityCommands<'a> {
    let bg = if selected {
        chrome.palette.accent
    } else {
        Color::NONE
    };
    let fg = if selected {
        chrome.palette.accent_foreground
    } else {
        chrome.palette.popover_foreground
    };

    let mut row = parent.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(height),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            padding: UiRect::axes(
                Val::Px(chrome.menu.item_padding_x),
                Val::Px(chrome.spacing.xxs),
            ),
            column_gap: Val::Px(chrome.spacing.sm),
            border_radius: BorderRadius::all(Val::Px(chrome.spacing.corner_radius_tiny)),
            ..default()
        },
        BackgroundColor(bg),
    ));
    row.with_children(|row| {
        row.spawn((Text::new(action.icon()), chrome.body_font(), TextColor(fg)));
        row.spawn((Text::new(&action.title), chrome.body_font(), TextColor(fg)));
    });
    row
}
