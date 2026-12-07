//! Views of the language-server adapter's popups (the `lsp` feature):
//! completion, hover, signature help, code actions and the rename field.
//!
//! The adapter keeps each popup's state on the editor (opening, closing,
//! the selected row, what Escape does); a view only draws that state and
//! turns a click on a row into the adapter's command. Each popup is a card
//! under a [`TextAnchor`] child of the editor, placed by Bevy's `Popover`
//! next to the character it is about, and rebuilt only when what it shows
//! changes.

use std::marker::PhantomData;
use std::ops::Range;

use bevy::ecs::entity::EntityHashMap;
use bevy::feathers::palette;
use bevy::feathers::tokens::{
    LISTROW_BG_SELECTED, MENU_BG, MENU_BORDER, TEXT_DIM, TEXT_INPUT_BG, TEXT_INPUT_TEXT, TEXT_MAIN,
};
use bevy::picking::events::{PointerClick, PointerMove, PointerOut, PointerOver, PointerPress};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui::OverrideClip;
use bevy::ui_widgets::popover::{Popover, PopoverAlign, PopoverPlacement, PopoverSide};
use bevy_code_editor::popup::TextAnchor;
use bevy_code_editor::prelude::{CodeEditor, CursorState};
use bevy_code_editor_lsp::commands::{ApplyCodeAction, ApplyCompletion};
use bevy_code_editor_lsp::completion::CompletionMenu;
use bevy_code_editor_lsp::lsp_ui::{
    HoverLifecycle, LspCodeActionsPopup, LspHoverPopup, LspRenamePopup, LspSignatureHelpPopup,
};
use bevy_code_editor_lsp::settings::LspConfig;
use bevy_markdown::MarkdownSource;
use lsp_types::{MarkupKind, ParameterLabel, SignatureInformation};

use crate::sync::{ThemedBackground, ThemedBorder, ThemedMarkdown, ThemedText};

/// The root node of a drawn popup (its card). Its parent is the popup's
/// [`TextAnchor`], a child of the editor.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct PopupCard;

/// One row of a drawn completion menu or code actions list. `index` is
/// what accepting it passes to the adapter's command.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, Clone)]
pub struct PopupRow {
    pub index: usize,
}

/// Above Feathers' menus (100) and dialogs (99): a popup belongs to the
/// editor the pointer and keys are in.
const POPUP_Z: i32 = 110;
const FONT_SIZE: f32 = 13.0;

/// What a view needs besides its popup's state.
pub(crate) struct PopupCx<'a> {
    pub caret: usize,
    pub config: Option<&'a LspConfig>,
}

/// A popup state component on the editor, and how to draw it.
pub(crate) trait PopupView: Component {
    /// What the card shows: it is rebuilt when this changes.
    type Content: Clone + PartialEq + Send + Sync + 'static;

    /// Where the card goes around its character, in order of preference.
    fn placements() -> Vec<PopoverPlacement>;

    /// The character the card is about and what it shows, or `None` while
    /// the popup is closed.
    fn content(&self, cx: &PopupCx) -> Option<(usize, Self::Content)>;

    /// Spawn the card's contents.
    fn spawn(content: &Self::Content, editor: Entity, card: &mut ChildSpawnerCommands);

    /// Observers on the card itself.
    fn observe_card(_card: &mut EntityCommands, _editor: Entity) {}
}

/// On the [`TextAnchor`] of popup `M`: what its card shows.
#[derive(Component)]
pub(crate) struct Shown<M: PopupView> {
    content: M::Content,
    view: PhantomData<fn() -> M>,
}

type PopupEditor<'a, M> = (
    Entity,
    Ref<'a, M>,
    Ref<'a, CursorState>,
    Option<Ref<'a, LspConfig>>,
);

/// Spawn, move, rebuild or despawn the card of popup `M` on each editor.
pub(crate) fn sync_popup<M: PopupView>(
    editors: Query<PopupEditor<M>, With<CodeEditor>>,
    mut anchors: Query<(Entity, &ChildOf, &mut TextAnchor, &mut Shown<M>)>,
    mut commands: Commands,
) {
    let mut existing: EntityHashMap<Entity> = anchors
        .iter()
        .map(|(anchor, child_of, ..)| (child_of.parent(), anchor))
        .collect();
    for (editor, model, cursor, config) in &editors {
        let anchor = existing.remove(&editor);
        let changed = model.is_changed()
            || cursor.is_changed()
            || config.as_ref().is_some_and(|c| c.is_changed());
        if anchor.is_some() && !changed {
            continue;
        }
        let cx = PopupCx {
            caret: cursor.position.0,
            config: config.as_deref(),
        };
        match (model.content(&cx), anchor) {
            (None, None) => {}
            (None, Some(anchor)) => commands.entity(anchor).despawn(),
            (Some((offset, content)), None) => {
                let anchor = commands
                    .spawn((
                        TextAnchor { offset },
                        Shown::<M> {
                            content: content.clone(),
                            view: PhantomData,
                        },
                        ChildOf(editor),
                    ))
                    .id();
                spawn_card::<M>(&mut commands, anchor, editor, &content);
            }
            (Some((offset, content)), Some(anchor)) => {
                let Ok((_, _, mut text_anchor, mut shown)) = anchors.get_mut(anchor) else {
                    continue;
                };
                text_anchor.set_if_neq(TextAnchor { offset });
                if shown.content != content {
                    commands.entity(anchor).despawn_related::<Children>();
                    spawn_card::<M>(&mut commands, anchor, editor, &content);
                    shown.content = content;
                }
            }
        }
    }
    // Editors gone, or no longer with the popup's state.
    for &anchor in existing.values() {
        commands.entity(anchor).despawn();
    }
}

fn spawn_card<M: PopupView>(
    commands: &mut Commands,
    anchor: Entity,
    editor: Entity,
    content: &M::Content,
) {
    let mut card = commands.spawn((
        PopupCard,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
            max_width: px(480),
            max_height: px(320),
            overflow: Overflow::clip(),
            ..default()
        },
        ThemedBackground {
            token: MENU_BG,
            fallback: palette::GRAY_1,
        },
        ThemedBorder {
            token: MENU_BORDER,
            fallback: palette::WARM_GRAY_1,
        },
        Popover {
            positions: M::placements(),
            window_margin: 8.0,
        },
        // Not clipped to the editor, and over everything else.
        OverrideClip,
        GlobalZIndex(POPUP_Z),
        ChildOf(anchor),
    ));
    // Presses, moves and scrolls on the card are not the editor's (they
    // would move the caret, ask for a hover behind the card, or scroll).
    card.observe(|mut press: On<PointerPress>| press.propagate(false))
        .observe(|mut moved: On<PointerMove>| moved.propagate(false))
        .observe(|mut scroll: On<bevy::picking::events::PointerScroll>| scroll.propagate(false));
    M::observe_card(&mut card, editor);
    card.with_children(|card| M::spawn(content, editor, card));
}

fn placements(sides: [PopoverSide; 2]) -> Vec<PopoverPlacement> {
    sides
        .into_iter()
        .map(|side| PopoverPlacement {
            side,
            align: PopoverAlign::Start,
            gap: 2.0,
        })
        .collect()
}

fn font() -> TextFont {
    TextFont::from_font_size(FONT_SIZE)
}

fn main_text() -> ThemedText {
    ThemedText {
        token: TEXT_MAIN,
        fallback: palette::LIGHT_GRAY_1,
    }
}

fn dim_text() -> ThemedText {
    ThemedText {
        token: TEXT_DIM,
        fallback: palette::LIGHT_GRAY_2,
    }
}

/// The rows of a list popup (completion, code actions) on screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListContent {
    rows: Vec<(String, Option<String>)>,
    /// The row shown selected, counted from the first on screen.
    active: Option<usize>,
    /// The index of the first row on screen.
    first: usize,
}

fn spawn_list(
    content: &ListContent,
    editor: Entity,
    card: &mut ChildSpawnerCommands,
    accept: fn(Entity, usize, &mut Commands),
) {
    for (i, (label, detail)) in content.rows.iter().enumerate() {
        let index = content.first + i;
        let mut row = card.spawn((
            PopupRow { index },
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(12),
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::axes(px(6), px(2)),
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
        ));
        if content.active == Some(i) {
            row.insert(ThemedBackground {
                token: LISTROW_BG_SELECTED,
                fallback: palette::GRAY_3,
            });
        }
        row.observe(move |click: On<PointerClick>, mut commands: Commands| {
            if click.button == PointerButton::Primary {
                accept(editor, index, &mut commands);
            }
        });
        row.with_children(|row| {
            row.spawn((Text::new(label.clone()), font(), main_text()));
            if let Some(detail) = detail {
                row.spawn((Text::new(detail.clone()), font(), dim_text()));
            }
        });
    }
}

impl PopupView for CompletionMenu {
    type Content = ListContent;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Bottom, PopoverSide::Top])
    }

    fn content(&self, cx: &PopupCx) -> Option<(usize, ListContent)> {
        if !self.is_shown() {
            return None;
        }
        let rows_on_screen = cx.config.map_or(10, |c| c.completion.max_items).max(1);
        let first = self.scroll().min(self.visible().len());
        let end = (first + rows_on_screen).min(self.visible().len());
        let rows = (first..end)
            .filter_map(|i| self.visible_entry(i))
            .map(|entry| (entry.label.clone(), entry.detail.clone()))
            .collect::<Vec<_>>();
        let active = self.active().checked_sub(first).filter(|&a| a < rows.len());
        Some((
            self.anchor(),
            ListContent {
                rows,
                active,
                first,
            },
        ))
    }

    fn spawn(content: &ListContent, editor: Entity, card: &mut ChildSpawnerCommands) {
        spawn_list(content, editor, card, |entity, item_index, commands| {
            commands.trigger(ApplyCompletion { entity, item_index });
        });
    }
}

impl PopupView for LspCodeActionsPopup {
    type Content = ListContent;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Bottom, PopoverSide::Top])
    }

    fn content(&self, cx: &PopupCx) -> Option<(usize, ListContent)> {
        if !self.is_visible() {
            return None;
        }
        let rows = self
            .actions
            .iter()
            .map(|action| {
                let title = match action {
                    bevy_code_editor_lsp::lsp_ui::CodeActionOrCommand::Action(action) => {
                        &action.title
                    }
                    bevy_code_editor_lsp::lsp_ui::CodeActionOrCommand::Command(command) => {
                        &command.title
                    }
                };
                (title.clone(), None)
            })
            .collect::<Vec<_>>();
        let active = Some(self.selected_index).filter(|&a| a < rows.len());
        Some((
            self.anchor.unwrap_or(cx.caret),
            ListContent {
                rows,
                active,
                first: 0,
            },
        ))
    }

    fn spawn(content: &ListContent, editor: Entity, card: &mut ChildSpawnerCommands) {
        spawn_list(content, editor, card, |entity, index, commands| {
            commands.trigger(ApplyCodeAction { entity, index });
        });
    }
}

impl PopupView for LspHoverPopup {
    type Content = (String, bool);

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Top, PopoverSide::Bottom])
    }

    fn content(&self, _cx: &PopupCx) -> Option<(usize, (String, bool))> {
        let display = self.display.as_ref()?;
        let markdown = display.kind == MarkupKind::Markdown;
        Some((
            self.trigger_char_index.0,
            (display.content.clone(), markdown),
        ))
    }

    fn spawn(
        (content, markdown): &(String, bool),
        _editor: Entity,
        card: &mut ChildSpawnerCommands,
    ) {
        if *markdown {
            card.spawn((MarkdownSource(content.clone()), ThemedMarkdown));
        } else {
            card.spawn((Text::new(content.clone()), font(), main_text()));
        }
    }

    /// The pointer on the card keeps it open: the adapter's hiding delay
    /// leaves it be while `pointer_in_popup` is set.
    fn observe_card(card: &mut EntityCommands, editor: Entity) {
        card.observe(
            move |_: On<PointerOver>, mut lifecycles: Query<&mut HoverLifecycle>| {
                if let Ok(mut lifecycle) = lifecycles.get_mut(editor) {
                    lifecycle.pointer_in_popup = true;
                }
            },
        )
        .observe(
            move |_: On<PointerOut>, mut lifecycles: Query<&mut HoverLifecycle>| {
                if let Ok(mut lifecycle) = lifecycles.get_mut(editor) {
                    lifecycle.pointer_in_popup = false;
                }
            },
        );
    }
}

/// A signature's label and the bytes of its active parameter.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SignatureContent {
    label: String,
    active: Option<Range<usize>>,
}

/// The byte range of the active parameter in `signature`'s label.
fn active_parameter(signature: &SignatureInformation, fallback: usize) -> Option<Range<usize>> {
    let index = signature
        .active_parameter
        .map_or(fallback, |active| active as usize);
    let parameter = signature.parameters.as_ref()?.get(index)?;
    let label = &signature.label;
    match &parameter.label {
        ParameterLabel::Simple(name) => {
            let start = label.find(name.as_str())?;
            Some(start..start + name.len())
        }
        // UTF-16 offsets, the protocol's default encoding.
        ParameterLabel::LabelOffsets([start, end]) => {
            let byte = |utf16: u32| {
                let mut units = 0;
                for (byte, c) in label.char_indices() {
                    if units >= utf16 as usize {
                        return Some(byte);
                    }
                    units += c.len_utf16();
                }
                (units >= utf16 as usize).then_some(label.len())
            };
            let range = byte(*start)?..byte(*end)?;
            (range.start <= range.end).then_some(range)
        }
    }
}

impl PopupView for LspSignatureHelpPopup {
    type Content = SignatureContent;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Top, PopoverSide::Bottom])
    }

    fn content(&self, cx: &PopupCx) -> Option<(usize, SignatureContent)> {
        if !self.is_visible() {
            return None;
        }
        let signature = self.current_signature()?;
        Some((
            self.anchor.unwrap_or(cx.caret),
            SignatureContent {
                label: signature.label.clone(),
                active: active_parameter(signature, self.active_parameter),
            },
        ))
    }

    fn spawn(content: &SignatureContent, _editor: Entity, card: &mut ChildSpawnerCommands) {
        let label = &content.label;
        let active = content.active.clone().unwrap_or(label.len()..label.len());
        card.spawn((Text::default(), font(), dim_text()))
            .with_children(|text| {
                for (range, emphasis) in [
                    (0..active.start, false),
                    (active.clone(), true),
                    (active.end..label.len(), false),
                ] {
                    if range.is_empty() {
                        continue;
                    }
                    let style = if emphasis { main_text() } else { dim_text() };
                    text.spawn((TextSpan::new(&label[range]), font(), style));
                }
            });
    }
}

impl PopupView for LspRenamePopup {
    type Content = String;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Bottom, PopoverSide::Top])
    }

    fn content(&self, cx: &PopupCx) -> Option<(usize, String)> {
        match self {
            LspRenamePopup::Editing { new_name, .. } => Some((cx.caret, new_name.clone())),
            _ => None,
        }
    }

    fn spawn(new_name: &String, _editor: Entity, card: &mut ChildSpawnerCommands) {
        card.spawn((
            Node {
                min_width: px(160),
                padding: UiRect::axes(px(6), px(2)),
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
            ThemedBackground {
                token: TEXT_INPUT_BG,
                fallback: palette::GRAY_0,
            },
        ))
        .with_child((
            Text::new(new_name.clone()),
            font(),
            ThemedText {
                token: TEXT_INPUT_TEXT,
                fallback: palette::LIGHT_GRAY_1,
            },
        ));
    }
}

/// Every popup view, in `PostUpdate`.
pub(crate) fn add_systems(app: &mut App, set: impl SystemSet + Copy) {
    app.register_type::<PopupCard>()
        .register_type::<PopupRow>()
        .add_systems(
            PostUpdate,
            (
                sync_popup::<CompletionMenu>,
                sync_popup::<LspHoverPopup>,
                sync_popup::<LspSignatureHelpPopup>,
                sync_popup::<LspCodeActionsPopup>,
                sync_popup::<LspRenamePopup>,
            )
                .in_set(set),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::ParameterInformation;

    fn signature(label: &str, parameter: ParameterLabel) -> SignatureInformation {
        SignatureInformation {
            label: label.into(),
            documentation: None,
            parameters: Some(vec![ParameterInformation {
                label: parameter,
                documentation: None,
            }]),
            active_parameter: None,
        }
    }

    #[test]
    fn the_active_parameter_by_name_or_utf16_offsets() {
        let by_name = signature("fn f(a: i32)", ParameterLabel::Simple("a: i32".into()));
        assert_eq!(active_parameter(&by_name, 0), Some(5..11));
        // "é" is two bytes but one UTF-16 unit.
        let by_offsets = signature("fn é(a: i32)", ParameterLabel::LabelOffsets([5, 11]));
        assert_eq!(active_parameter(&by_offsets, 0), Some(6..12));
        assert_eq!(active_parameter(&by_name, 1), None, "no such parameter");
        let past_end = signature("f()", ParameterLabel::LabelOffsets([2, 9]));
        assert_eq!(active_parameter(&past_end, 0), None);
    }
}
