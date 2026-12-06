//! Completion popup renderer.
//!
//! Reads [`CompletionPopupData`] and (re)builds a vertical list of
//! `Node` items under the popup entity. Each row mirrors tempera's
//! context-menu item layout (label left, optional detail right,
//! `MenuTokens.item_height` tall, `item_padding_x` horizontal padding)
//! so completion lists look identical to the dropdowns elsewhere in
//! the user's tempera apps. Clicking a row accepts it
//! ([`ApplyCompletion`](crate::input::commands::ApplyCompletion)).

use bevy::picking::events::{PointerClick, PointerPress};
use bevy::prelude::*;

use crate::completion::CompletionKind;
use crate::input::commands::ApplyCompletion;
use crate::lsp_ui::components::{CompletionItemData, CompletionPopupData};
use crate::lsp_ui::state::CompletionLifecycle;
use crate::ui_kit::PopupChrome;

use super::anchor::{PopupAnchor, PopupPlacement};
use super::chrome::{apply_chrome, attach_popup_observers, clear_children, PopupTarget};

pub fn update_completion_popup(
    mut commands: Commands,
    mut popups: super::chrome::PopupUpdateQuery<CompletionPopupData>,
    mut lifecycles: Query<&mut CompletionLifecycle>,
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
            attach_popup_observers::<CompletionLifecycle>(&mut commands, entity, data.editor);
            // A press on the menu is not a press on the text under it.
            commands
                .entity(entity)
                .observe(|mut press: On<PointerPress>| press.propagate(false))
                .observe(|mut click: On<PointerClick>| click.propagate(false));
        }

        let item_height = data.height / data.max_visible.max(1) as f32;

        let editor = data.editor;
        commands.entity(entity).with_children(|p| {
            let start = data.scroll_offset;
            let end = (start + data.max_visible).min(data.items.len());
            for (i, item) in data.items[start..end].iter().enumerate() {
                let absolute = start + i;
                let selected = absolute == data.selected_index;
                spawn_item(p, item, selected, item_height, &chrome).observe(
                    move |_: On<PointerClick>, mut commands: Commands| {
                        commands.trigger(ApplyCompletion {
                            entity: editor,
                            item_index: absolute,
                        });
                    },
                );
            }
        });
    }
}

/// The glyph drawn before an entry of `kind`.
pub const fn kind_glyph(kind: CompletionKind) -> &'static str {
    match kind {
        CompletionKind::Function => "ƒ",
        CompletionKind::Variable => "𝑥",
        CompletionKind::StructOrClass => "○",
        CompletionKind::Interface => "◇",
        CompletionKind::Module => "□",
        CompletionKind::Property => "▪",
        CompletionKind::Constant => "𝐶",
        CompletionKind::Enum => "∈",
        CompletionKind::EnumMember => "∋",
        CompletionKind::Keyword => "⌘",
        CompletionKind::Snippet => "✂",
        CompletionKind::TypeParameter => "𝑇",
        CompletionKind::Word => "𝑤",
        CompletionKind::Other => "•",
    }
}

fn spawn_item<'a>(
    parent: &'a mut ChildSpawnerCommands,
    item: &CompletionItemData,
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
    let muted = chrome.palette.muted_foreground;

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
        row.spawn((
            Text::new(kind_glyph(item.kind)),
            chrome.body_font(),
            TextColor(muted),
        ));
        row.spawn((Text::new(&item.label), chrome.body_font(), TextColor(fg)));
        if let Some(detail) = &item.detail {
            row.spawn((Text::new(detail), chrome.body_font(), TextColor(muted)));
        }
    });
    row
}
