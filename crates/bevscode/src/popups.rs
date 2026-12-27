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

use bevy::clipboard::Clipboard;
use bevy::ecs::entity::EntityHashMap;
use bevy::feathers::palette;
use bevy::feathers::tokens::{LISTROW_BG_SELECTED, MENU_BG, MENU_BORDER, TEXT_DIM, TEXT_MAIN};
use bevy::input::mouse::MouseScrollUnit;
use bevy::input_focus::{AcquireFocus, InputFocus};
use bevy::picking::events::{
    PointerClick, PointerEnter, PointerLeave, PointerMove, PointerPress, PointerScroll,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::OverrideClip;
use bevy::ui_widgets::popover::{Popover, PopoverAlign, PopoverPlacement, PopoverSide};
use bevy::ui_widgets::{Activate, Button};
use bevy_code_editor::completion::CompletionMenu;
use bevy_code_editor::diagnostics::{Diagnostic, DiagnosticColors, Severity};
use bevy_code_editor::input::commands::ApplyCompletion;
use bevy_code_editor::popup::TextAnchor;
use bevy_code_editor::prelude::{CodeEditor, CursorState};
use bevy_code_editor_lsp::commands::ApplyCodeAction;
use bevy_code_editor_lsp::lsp_ui::{
    CodeActionGroup, HoverLifecycle, HoverText, LspCodeActionsPopup, LspHoverPopup, LspRenamePopup,
    LspSignatureHelpPopup, RenameField,
};
use bevy_code_editor_lsp::settings::LspConfig;
use bevy_markdown::{MarkdownDocument, MarkdownFonts, MarkdownSource};
use lsp_types::{MarkupKind, ParameterLabel, SignatureInformation};

use crate::fields::selectable_text;
use crate::sync::{PlainCodeBlocks, ThemedBackground, ThemedBorder, ThemedMarkdown, ThemedText};
use crate::tokens::{DIAGNOSTIC_ERROR, DIAGNOSTIC_HINT, DIAGNOSTIC_INFO, DIAGNOSTIC_WARNING};

/// The root node of a drawn popup (its card). Its parent is a frame that
/// places it (Bevy's `Popover`), whose parent is the popup's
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

/// A group's heading in a drawn list (code actions by kind): not a row.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Debug, Clone)]
pub struct PopupHeading;

/// Above Feathers' menus (100) and dialogs (99): a popup belongs to the
/// editor the pointer and keys are in.
const POPUP_Z: i32 = 110;
const FONT_SIZE: f32 = 13.0;

/// What spawning a card's contents needs besides what it shows.
pub(crate) struct CardCx {
    pub editor: Entity,
    /// The editor's font face: a card reads as part of the editor, and the
    /// editor's font has the glyphs its text uses (Bevy's default font is a
    /// subset without `…`).
    pub font: FontSource,
}

impl CardCx {
    fn font(&self) -> TextFont {
        TextFont {
            font: self.font.clone(),
            ..TextFont::from_font_size(FONT_SIZE)
        }
    }
}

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
    fn spawn(content: &Self::Content, cx: &CardCx, card: &mut ChildSpawnerCommands);

    /// Observers on the card itself.
    fn observe_card(_card: &mut EntityCommands, _editor: Entity) {}

    /// Update the card under `anchor` from `old` to `new` in place, if
    /// that's all that changed (a list's selection), returning whether it
    /// did. Otherwise the card is rebuilt.
    fn update_in_place(
        _old: &Self::Content,
        _new: &Self::Content,
        _anchor: Entity,
        _commands: &mut Commands,
    ) -> bool {
        false
    }
}

/// On the [`TextAnchor`] of popup `M`: what its card shows.
#[derive(Component)]
pub(crate) struct Shown<M: PopupView> {
    content: M::Content,
    font: FontSource,
    view: PhantomData<fn() -> M>,
}

type PopupEditor<'a, M> = (
    Entity,
    Ref<'a, M>,
    Ref<'a, CursorState>,
    Option<Ref<'a, LspConfig>>,
    Option<Ref<'a, TextFont>>,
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
    for (editor, model, cursor, config, font) in &editors {
        let anchor = existing.remove(&editor);
        let changed = model.is_changed()
            || cursor.is_changed()
            || config.as_ref().is_some_and(|c| c.is_changed())
            || font.as_ref().is_some_and(|f| f.is_changed());
        let card_cx = CardCx {
            editor,
            font: font.map(|f| f.font.clone()).unwrap_or_default(),
        };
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
                            font: card_cx.font.clone(),
                            view: PhantomData,
                        },
                        ChildOf(editor),
                    ))
                    .id();
                spawn_card::<M>(&mut commands, anchor, &card_cx, &content);
            }
            (Some((offset, content)), Some(anchor)) => {
                let Ok((_, _, mut text_anchor, mut shown)) = anchors.get_mut(anchor) else {
                    continue;
                };
                text_anchor.set_if_neq(TextAnchor { offset });
                if shown.font != card_cx.font
                    || shown.content != content
                        && !M::update_in_place(&shown.content, &content, anchor, &mut commands)
                {
                    commands.entity(anchor).despawn_related::<Children>();
                    spawn_card::<M>(&mut commands, anchor, &card_cx, &content);
                    shown.font = card_cx.font.clone();
                }
                if shown.content != content {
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
    cx: &CardCx,
    content: &M::Content,
) {
    let editor = cx.editor;
    // `Popover` places a node against its parent, the text anchor, which
    // is as wide as a caret. A card right under it would be laid out
    // against that width: its text wrapped as narrow as it goes while the
    // card's height is worked out, and the card left taller than what it
    // shows. So the popover is a frame as wide as a card may get, and the
    // card inside takes the width its content needs, up to that (CSS's
    // fit-content). Every placement starts at the anchor's left edge, so
    // the frame's width doesn't move the card.
    let frame = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: px(MAX_WIDTH),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                ..default()
            },
            // The frame past the card's edge isn't there for the pointer.
            Pickable::IGNORE,
            Popover {
                positions: M::placements(),
                window_margin: 8.0,
            },
            // Not clipped to the editor, and over everything else.
            OverrideClip,
            GlobalZIndex(POPUP_Z),
            ChildOf(anchor),
        ))
        .id();
    let mut card = commands.spawn((
        PopupCard,
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
            max_width: percent(100),
            max_height: px(320),
            // Long hovers scroll; the wheel over a card is the card's.
            overflow: Overflow::scroll_y(),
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
        // Lifted off the editor like Feathers' menus.
        BoxShadow::new(
            Srgba::BLACK.with_alpha(0.9).into(),
            px(0),
            px(0),
            px(1),
            px(4),
        ),
        ChildOf(frame),
    ));
    // Presses, moves and scrolls on the card are not the editor's (they
    // would move the caret, ask for a hover behind the card, or scroll it).
    card.observe(|mut press: On<PointerPress>| press.propagate(false))
        .observe(|mut moved: On<PointerMove>| moved.propagate(false))
        // Nor is focus: a press beside a card's text field leaves it there.
        .observe(|mut acquire: On<AcquireFocus>| acquire.propagate(false))
        .observe(scroll_card);
    M::observe_card(&mut card, editor);
    card.with_children(|card| M::spawn(content, cx, card));
}

/// The widest a card gets, in logical pixels.
const MAX_WIDTH: f32 = 480.0;

/// Pixels per wheel line, as Bevy's scroll examples use.
const LINE_HEIGHT: f32 = 21.0;

/// The wheel over a card scrolls it, within its content.
fn scroll_card(
    mut scroll: On<PointerScroll>,
    mut cards: Query<(&mut ScrollPosition, &ComputedNode)>,
) {
    scroll.propagate(false);
    let Ok((mut position, computed)) = cards.get_mut(scroll.entity) else {
        return;
    };
    let lines = match scroll.unit {
        MouseScrollUnit::Line => LINE_HEIGHT,
        MouseScrollUnit::Pixel => 1.0,
    };
    let inv = computed.inverse_scale_factor();
    let max = ((computed.content_size().y - computed.size().y) * inv).max(0.0);
    let y = (position.y - scroll.y * lines).clamp(0.0, max);
    if position.y != y {
        position.y = y;
    }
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

fn main_text() -> ThemedText {
    ThemedText {
        token: TEXT_MAIN,
        fallback: palette::LIGHT_GRAY_1,
    }
}

/// A diagnostic's message, then who reported it, as Monaco writes it:
/// `mismatched types rustc(E0308)`.
fn diagnostic_line(diagnostic: &Diagnostic) -> String {
    let by = match (&diagnostic.source, &diagnostic.code) {
        (Some(source), Some(code)) => format!(" {source}({code})"),
        (Some(source), None) => format!(" {source}"),
        (None, Some(code)) => format!(" ({code})"),
        (None, None) => String::new(),
    };
    format!("{}{by}", diagnostic.message)
}

fn diagnostic_text(severity: Severity) -> ThemedText {
    let defaults = DiagnosticColors::default();
    let (token, fallback) = match severity {
        Severity::Error => (DIAGNOSTIC_ERROR, defaults.error),
        Severity::Warning => (DIAGNOSTIC_WARNING, defaults.warning),
        Severity::Information => (DIAGNOSTIC_INFO, defaults.info),
        Severity::Hint => (DIAGNOSTIC_HINT, defaults.hint),
    };
    ThemedText { token, fallback }
}

fn dim_text() -> ThemedText {
    ThemedText {
        token: TEXT_DIM,
        fallback: palette::LIGHT_GRAY_2,
    }
}

/// One row of a list popup: its label, what's drawn dimmed right after
/// the label, and what's drawn dimmed at the row's end.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ListRow {
    label: String,
    after_label: Option<String>,
    end: Option<String>,
    /// A group's heading, drawn above the row (code actions by kind); not
    /// a row itself, so the rows keep their indices.
    heading: Option<String>,
}

impl ListRow {
    fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..default()
        }
    }
}

/// The rows of a list popup (completion, code actions) on screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListContent {
    rows: Vec<ListRow>,
    /// The card's least width: a completion list keeps its width as
    /// details arrive for the selected entry.
    min_width: f32,
    /// The row shown selected, counted from the first on screen.
    active: Option<usize>,
    /// The index of the first row on screen.
    first: usize,
}

fn selected_row() -> ThemedBackground {
    ThemedBackground {
        token: LISTROW_BG_SELECTED,
        fallback: palette::GRAY_3,
    }
}

/// The cards under `anchor` (each in its frame).
fn cards_under(world: &World, anchor: Entity) -> Vec<Entity> {
    let children = |e: Entity| -> Vec<Entity> {
        world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default()
    };
    children(anchor).into_iter().flat_map(children).collect()
}

/// Move a list's selection without rebuilding its rows, when only the
/// selection changed.
fn reselect_list(
    old: &ListContent,
    new: &ListContent,
    anchor: Entity,
    commands: &mut Commands,
) -> bool {
    if old.rows != new.rows || old.first != new.first {
        return false;
    }
    let active = new.active.map(|a| new.first + a);
    commands.queue(move |world: &mut World| {
        let mut rows = world.query::<(Entity, &PopupRow, &ChildOf)>();
        let cards = cards_under(world, anchor);
        let rows: Vec<(Entity, bool)> = rows
            .iter(world)
            .filter(|(_, _, child_of)| cards.contains(&child_of.parent()))
            .map(|(row, r, _)| (row, Some(r.index) == active))
            .collect();
        for (row, selected) in rows {
            let mut row = world.entity_mut(row);
            match (selected, row.contains::<ThemedBackground>()) {
                (true, false) => {
                    row.insert(selected_row());
                }
                (false, true) => {
                    row.remove::<ThemedBackground>()
                        .insert(BackgroundColor(Color::NONE));
                }
                _ => {}
            }
        }
    });
    true
}

/// A completion list's least width (Monaco's is about 430 px at its
/// default font): wide enough that the selected entry's detail, which a
/// server sends when it's selected, rarely widens it.
const COMPLETION_MIN_WIDTH: f32 = 320.0;

/// The widest a row's end text gets before it's clipped.
const END_MAX_WIDTH: f32 = 220.0;

fn spawn_list(
    content: &ListContent,
    cx: &CardCx,
    card: &mut ChildSpawnerCommands,
    accept: fn(Entity, usize, &mut Commands),
) {
    let editor = cx.editor;
    // One line, so a row measures as wide as its text.
    let no_wrap = || TextLayout::no_wrap();
    for (i, row_content) in content.rows.iter().enumerate() {
        let index = content.first + i;
        if let Some(heading) = &row_content.heading {
            card.spawn((
                PopupHeading,
                Node {
                    padding: UiRect {
                        left: px(8),
                        right: px(8),
                        top: px(if i == 0 { 2 } else { 6 }),
                        bottom: px(2),
                    },
                    ..default()
                },
            ))
            .with_child((
                Text::new(heading.clone()),
                TextFont {
                    font_size: FontSize::Px(FONT_SIZE - 2.0),
                    ..cx.font()
                },
                dim_text(),
                no_wrap(),
            ));
        }
        let mut row = card.spawn((
            PopupRow { index },
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Baseline,
                column_gap: px(16),
                justify_content: JustifyContent::SpaceBetween,
                min_width: px(content.min_width),
                padding: UiRect::axes(px(8), px(3)),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
        ));
        if content.active == Some(i) {
            row.insert(selected_row());
        }
        row.observe(move |click: On<PointerClick>, mut commands: Commands| {
            if click.button == PointerButton::Primary {
                accept(editor, index, &mut commands);
            }
        });
        row.with_children(|row| {
            row.spawn((
                Text::new(row_content.label.clone()),
                cx.font(),
                main_text(),
                no_wrap(),
            ))
            .with_children(|label| {
                if let Some(after) = &row_content.after_label {
                    label.spawn((TextSpan::new(after.clone()), cx.font(), dim_text()));
                }
            });
            if let Some(end) = &row_content.end {
                row.spawn((Node {
                    max_width: px(END_MAX_WIDTH),
                    overflow: Overflow::clip_x(),
                    ..default()
                },))
                    .with_child((Text::new(end.clone()), cx.font(), dim_text(), no_wrap()));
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
            .map(|entry| ListRow {
                label: entry.label.clone(),
                after_label: entry.label_detail.clone(),
                end: entry.description.clone().or_else(|| entry.detail.clone()),
                heading: None,
            })
            .collect::<Vec<_>>();
        let active = self.active().checked_sub(first).filter(|&a| a < rows.len());
        Some((
            self.anchor(),
            ListContent {
                rows,
                active,
                first,
                min_width: COMPLETION_MIN_WIDTH,
            },
        ))
    }

    fn spawn(content: &ListContent, cx: &CardCx, card: &mut ChildSpawnerCommands) {
        spawn_list(content, cx, card, |entity, item_index, commands| {
            commands.trigger(ApplyCompletion { entity, item_index });
        });
    }

    fn update_in_place(
        old: &ListContent,
        new: &ListContent,
        anchor: Entity,
        commands: &mut Commands,
    ) -> bool {
        reselect_list(old, new, anchor, commands)
    }

    /// The card holds only the rows on screen, so the wheel scrolls the
    /// list itself, a row per wheel line (pixel deltas add up to rows).
    fn observe_card(card: &mut EntityCommands, editor: Entity) {
        card.observe(
            move |scroll: On<PointerScroll>,
                  mut pixels: Local<f32>,
                  mut menus: Query<(&mut CompletionMenu, Option<&LspConfig>)>| {
                let Ok((mut menu, config)) = menus.get_mut(editor) else {
                    return;
                };
                let rows = match scroll.unit {
                    MouseScrollUnit::Line => -scroll.y.round(),
                    MouseScrollUnit::Pixel => {
                        *pixels -= scroll.y;
                        let rows = (*pixels / LINE_HEIGHT).trunc();
                        *pixels -= rows * LINE_HEIGHT;
                        rows
                    }
                };
                if rows == 0.0 {
                    return;
                }
                let on_screen = config.map_or(10, |c| c.completion.max_items);
                let before = menu.scroll();
                menu.bypass_change_detection()
                    .scroll_by(rows as isize, on_screen);
                if menu.scroll() != before {
                    menu.set_changed();
                }
            },
        );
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
        // The actions come grouped by kind (`group_code_actions`); each
        // group is headed when there's more than one.
        let groups: Vec<CodeActionGroup> = self.actions.iter().map(CodeActionGroup::of).collect();
        let headed = groups.windows(2).any(|pair| pair[0] != pair[1]);
        let rows = self
            .actions
            .iter()
            .enumerate()
            .map(|(i, action)| {
                let title = match action {
                    bevy_code_editor_lsp::lsp_ui::CodeActionOrCommand::Action(action) => {
                        &action.title
                    }
                    bevy_code_editor_lsp::lsp_ui::CodeActionOrCommand::Command(command) => {
                        &command.title
                    }
                };
                let starts_group = i == 0 || groups[i - 1] != groups[i];
                ListRow {
                    heading: (headed && starts_group).then(|| groups[i].label().to_string()),
                    ..ListRow::new(title.clone())
                }
            })
            .collect::<Vec<_>>();
        let active = Some(self.selected_index).filter(|&a| a < rows.len());
        Some((
            self.anchor.unwrap_or(cx.caret),
            ListContent {
                rows,
                active,
                first: 0,
                min_width: 0.0,
            },
        ))
    }

    fn spawn(content: &ListContent, cx: &CardCx, card: &mut ChildSpawnerCommands) {
        spawn_list(content, cx, card, |entity, index, commands| {
            commands.trigger(ApplyCodeAction { entity, index });
        });
    }

    fn update_in_place(
        old: &ListContent,
        new: &ListContent,
        anchor: Entity,
        commands: &mut Commands,
    ) -> bool {
        reselect_list(old, new, anchor, commands)
    }
}

/// What a hover card shows: the diagnostics under the pointer, each with
/// its severity, then the server's answer (markdown or not), either of
/// which may be missing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HoverContent {
    diagnostics: Vec<(Severity, String)>,
    answer: Option<(String, bool)>,
}

impl PopupView for LspHoverPopup {
    type Content = HoverContent;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Top, PopoverSide::Bottom])
    }

    fn content(&self, _cx: &PopupCx) -> Option<(usize, HoverContent)> {
        let display = self.display.as_ref()?;
        let content = HoverContent {
            diagnostics: display
                .diagnostics
                .iter()
                .map(|d| (d.severity, diagnostic_line(d)))
                .collect(),
            answer: (!display.content.trim().is_empty()).then(|| {
                (
                    display.content.clone(),
                    display.kind == MarkupKind::Markdown,
                )
            }),
        };
        if content.diagnostics.is_empty() && content.answer.is_none() {
            return None;
        }
        Some((self.trigger_char_index.0, content))
    }

    fn spawn(content: &HoverContent, cx: &CardCx, card: &mut ChildSpawnerCommands) {
        for (severity, line) in &content.diagnostics {
            hover_text(card, line, cx, diagnostic_text(*severity));
        }
        let Some((answer, markdown)) = &content.answer else {
            return;
        };
        if !content.diagnostics.is_empty() {
            card.spawn((
                Node {
                    height: px(1),
                    margin: UiRect::vertical(px(4)),
                    ..default()
                },
                ThemedBackground {
                    token: MENU_BORDER,
                    fallback: palette::WARM_GRAY_1,
                },
            ));
        }
        if *markdown {
            let view = card
                .spawn((
                    MarkdownSource(answer.clone()),
                    ThemedMarkdown,
                    cx.font(),
                    MarkdownFonts {
                        mono: cx.font.clone(),
                        ..default()
                    },
                    // Code on the card's own background, as Monaco's hovers
                    // draw it: the card is already a box.
                    PlainCodeBlocks,
                ))
                .id();
            // Not for one that reads as nothing (a comment, a rule).
            if !MarkdownDocument::parse(answer).plain_text().is_empty() {
                copy_button(card, cx, view);
            }
        } else {
            hover_text(card, answer, cx, main_text());
        }
    }

    /// The pointer on the card keeps it open: the adapter's hiding delay
    /// leaves it be while `pointer_in_popup` is set. Enter and leave, not
    /// over and out: those bubble from every node in the card, so moving
    /// from a row onto the card's padding would read as leaving it.
    fn observe_card(card: &mut EntityCommands, editor: Entity) {
        card.observe(
            move |_: On<PointerEnter>, mut lifecycles: Query<&mut HoverLifecycle>| {
                if let Ok(mut lifecycle) = lifecycles.get_mut(editor) {
                    lifecycle.pointer_in_popup = true;
                }
            },
        )
        .observe(
            move |_: On<PointerLeave>, mut lifecycles: Query<&mut HoverLifecycle>| {
                if let Ok(mut lifecycle) = lifecycles.get_mut(editor) {
                    lifecycle.pointer_in_popup = false;
                }
            },
        );
    }
}

/// The button that copies a markdown hover, in the card's top right corner
/// while the pointer is on the card.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct CopyHoverButton {
    pub editor: Entity,
    /// The markdown view it copies.
    pub view: Entity,
}

/// A markdown hover's [`CopyHoverButton`] was used: `text` is on the
/// clipboard. In an app without Bevy's `Clipboard` it isn't, and is the
/// app's to copy. Fired on the editor.
#[derive(EntityEvent, Clone, Debug, PartialEq, Eq)]
pub struct HoverCopied {
    pub entity: Entity,
    pub text: String,
}

const COPY: &str = "Copy";
const COPIED: &str = "Copied";
/// Room for [`COPIED`] at [`FONT_SIZE`], in logical pixels.
const COPY_WIDTH: f32 = 60.0;

/// The button, beside the text (the card is padded for it, so it covers
/// nothing) and in place while the text scrolls.
fn copy_button(card: &mut ChildSpawnerCommands, cx: &CardCx, view: Entity) {
    let entity = card.target_entity();
    card.commands()
        .entity(entity)
        .entry::<Node>()
        .and_modify(|mut node| node.padding.right = px(COPY_WIDTH + 8.0));
    card.spawn((
        CopyHoverButton {
            editor: cx.editor,
            view,
        },
        Button,
        IgnoreScroll(BVec2::new(false, true)),
        Node {
            position_type: PositionType::Absolute,
            top: px(4),
            right: px(4),
            width: px(COPY_WIDTH),
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(3)),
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
        Visibility::Hidden,
    ))
    .observe(copy_hover)
    .with_children(|button| {
        button.spawn((Text::new(COPY), cx.font(), dim_text(), Pickable::IGNORE));
    });
}

/// Copies the view's document as plain text, and says so.
fn copy_hover(
    activate: On<Activate>,
    buttons: Query<(&CopyHoverButton, &Children)>,
    documents: Query<&MarkdownDocument>,
    mut labels: Query<&mut Text>,
    clipboard: Option<ResMut<Clipboard>>,
    mut commands: Commands,
) {
    let Ok((button, children)) = buttons.get(activate.entity) else {
        return;
    };
    let Ok(document) = documents.get(button.view) else {
        return;
    };
    let text = document.plain_text();
    if let Some(mut clipboard) = clipboard {
        if let Err(err) = clipboard.set_text(text.as_str()) {
            warn!("couldn't copy the hover: {err:?}");
            return;
        }
        set_label(children, &mut labels, COPIED);
    }
    commands.trigger(HoverCopied {
        entity: button.editor,
        text,
    });
}

fn set_label(children: &Children, labels: &mut Query<&mut Text>, label: &str) {
    for &child in children {
        if let Ok(mut text) = labels.get_mut(child) {
            if text.0 != label {
                text.0 = label.into();
            }
        }
    }
}

/// The copy button shows while the pointer is on the card, and offers to
/// copy again the next time.
fn show_copy_buttons(
    mut buttons: Query<(&CopyHoverButton, &mut Visibility, &Children)>,
    lifecycles: Query<&HoverLifecycle>,
    mut labels: Query<&mut Text>,
) {
    for (button, mut visibility, children) in &mut buttons {
        let on_card = lifecycles
            .get(button.editor)
            .is_ok_and(|lifecycle| lifecycle.pointer_in_popup);
        if on_card {
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
            set_label(children, &mut labels, COPY);
        }
    }
}

/// Text of a hover that can be selected and copied. (Markdown can't yet:
/// Bevy's `Text`, which it is made of, has no selection; it has a
/// [`CopyHoverButton`].)
fn hover_text(card: &mut ChildSpawnerCommands, text: &str, cx: &CardCx, color: ThemedText) {
    let input = selectable_text(card, text, cx.font(), color);
    card.commands()
        .entity(input)
        .insert(HoverText { editor: cx.editor });
}

/// Selecting past the edge of a card scrolls it to the selection's moving
/// end, when that end moves: the wheel can still scroll away from it.
fn scroll_to_selection(
    focus: Res<InputFocus>,
    texts: Query<(&EditableText, &ComputedNode, &UiGlobalTransform), With<HoverText>>,
    parents: Query<&ChildOf>,
    mut cards: Query<(&mut ScrollPosition, &ComputedNode, &UiGlobalTransform), With<PopupCard>>,
    mut last: Local<Option<(Entity, f64)>>,
) {
    let Some((entity, (text, node, transform))) =
        focus.get().and_then(|e| Some((e, texts.get(e).ok()?)))
    else {
        *last = None;
        return;
    };
    let Some(end) = text.editor().cursor_geometry(0.0) else {
        return;
    };
    let previous = last.replace((entity, end.y0));
    if previous == Some((entity, end.y0)) {
        return;
    }
    let Some(card) = parents.iter_ancestors(entity).find(|&e| cards.contains(e)) else {
        return;
    };
    let Ok((mut scroll, card, card_transform)) = cards.get_mut(card) else {
        return;
    };
    // In physical pixels, as both nodes are laid out.
    let text_top = transform.translation.y - node.size().y / 2.0;
    let (top, bottom) = (text_top + end.y0 as f32, text_top + end.y1 as f32);
    let inside = card.content_box();
    let card_top = card_transform.translation.y + inside.min.y;
    let card_bottom = card_transform.translation.y + inside.max.y;
    let by = if top < card_top {
        top - card_top
    } else if bottom > card_bottom {
        bottom - card_bottom
    } else {
        return;
    };
    let inv = card.inverse_scale_factor();
    let max = ((card.content_size().y - card.size().y) * inv).max(0.0);
    scroll.y = (scroll.y + by * inv).clamp(0.0, max);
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
    let parameters = signature.parameters.as_ref()?;
    let parameter = parameters.get(index)?;
    let label = &signature.label;
    match &parameter.label {
        // Found in order after the opening parenthesis, so a short name
        // doesn't match the function's name or an earlier parameter.
        ParameterLabel::Simple(_) => {
            let mut from = label.find('(').map_or(0, |open| open + 1);
            let mut found = None;
            for parameter in &parameters[..=index] {
                let ParameterLabel::Simple(name) = &parameter.label else {
                    continue;
                };
                let start = from + label[from..].find(name.as_str())?;
                from = start + name.len();
                found = Some(start..from);
            }
            found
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

    fn spawn(content: &SignatureContent, cx: &CardCx, card: &mut ChildSpawnerCommands) {
        let label = &content.label;
        let active = content.active.clone().unwrap_or(label.len()..label.len());
        card.spawn((Text::default(), cx.font(), dim_text()))
            .with_children(|text| {
                for (range, emphasis) in [
                    (0..active.start, false),
                    (active.clone(), true),
                    (active.end..label.len(), false),
                ] {
                    if range.is_empty() {
                        continue;
                    }
                    let mut span = text.spawn((TextSpan::new(&label[range]), cx.font()));
                    // The parameter being typed: brighter, bold where the
                    // font has a bold face, and underlined, as Monaco
                    // marks it.
                    if emphasis {
                        span.insert((
                            main_text(),
                            TextFont {
                                weight: FontWeight::BOLD,
                                ..cx.font()
                            },
                            Underline,
                        ));
                    } else {
                        span.insert(dim_text());
                    }
                }
            });
    }
}

/// The rename card is rebuilt only when the popup opens on a name: the
/// field owns what's typed after.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RenameContent {
    name: String,
}

impl PopupView for LspRenamePopup {
    type Content = RenameContent;

    fn placements() -> Vec<PopoverPlacement> {
        placements([PopoverSide::Bottom, PopoverSide::Top])
    }

    fn content(&self, cx: &PopupCx) -> Option<(usize, RenameContent)> {
        match self {
            LspRenamePopup::Editing { original_text, .. } => Some((
                cx.caret,
                RenameContent {
                    name: original_text.clone(),
                },
            )),
            _ => None,
        }
    }

    fn spawn(content: &RenameContent, cx: &CardCx, card: &mut ChildSpawnerCommands) {
        let field = crate::fields::text_field(card, &content.name, cx.font(), 200.0);
        card.commands()
            .entity(field)
            .insert(RenameField { editor: cx.editor });
    }
}

/// Every popup view, in `PostUpdate`.
pub(crate) fn add_systems(app: &mut App, set: impl SystemSet + Copy) {
    app.register_type::<PopupCard>()
        .register_type::<PopupRow>()
        .register_type::<PopupHeading>()
        .register_type::<CopyHoverButton>()
        .add_systems(
            PostUpdate,
            (
                sync_popup::<CompletionMenu>,
                sync_popup::<LspHoverPopup>,
                sync_popup::<LspSignatureHelpPopup>,
                sync_popup::<LspCodeActionsPopup>,
                sync_popup::<LspRenamePopup>,
                show_copy_buttons,
            )
                .in_set(set),
        )
        // Once the text has applied the frame's keys and drags; the card
        // is laid out scrolled in the next frame.
        .add_systems(
            PostUpdate,
            scroll_to_selection
                .after(bevy::ui::widget::update_editable_text_layout)
                .run_if(resource_exists::<InputFocus>),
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
        // Not the "a" in "max", nor the first parameter's "a".
        let mut max = signature(
            "fn max(a: i32, a2: i32)",
            ParameterLabel::Simple("a".into()),
        );
        max.parameters.as_mut().unwrap().push(ParameterInformation {
            label: ParameterLabel::Simple("a".into()),
            documentation: None,
        });
        assert_eq!(active_parameter(&max, 0), Some(7..8));
        assert_eq!(active_parameter(&max, 1), Some(15..16));
        let past_end = signature("f()", ParameterLabel::LabelOffsets([2, 9]));
        assert_eq!(active_parameter(&past_end, 0), None);
    }
}
