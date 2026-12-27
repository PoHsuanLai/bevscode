//! Text fields: Bevy's `TextInput`, styled as the editor's. Each is
//! spawned for a behaviour crate's field marker, which does the rest
//! (`GotoLineField`, `RenameField`): focus, Enter, Escape.

use bevy::feathers::palette;
use bevy::feathers::tokens::{
    FOCUS_RING, MENU_BG, MENU_BORDER, TEXT_DIM, TEXT_INPUT_BG, TEXT_INPUT_TEXT,
};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::AcquireFocus;
use bevy::picking::events::PointerPress;
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle};
use bevy::ui_widgets::TextInput;
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::types::{GotoLineField, GotoLineState};

use crate::sync::{ThemedBackground, ThemedBorder, ThemedText};

const FONT_SIZE: f32 = 13.0;
/// Over the editor's text and its gutter.
const BOX_Z: i32 = 105;

/// A one-line text field, Bevy's `TextInput`, in a box `min_width` wide,
/// holding `text`; returns the field (the box's child), for the caller to
/// mark with what it's for.
pub(crate) fn text_field(
    parent: &mut ChildSpawnerCommands,
    text: &str,
    font: TextFont,
    min_width: f32,
) -> Entity {
    let mut field = Entity::PLACEHOLDER;
    parent
        .spawn((
            Node {
                min_width: px(min_width),
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(6), px(3)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            ThemedBackground {
                token: TEXT_INPUT_BG,
                fallback: palette::GRAY_0,
            },
            // Focused, as the field takes the keys.
            ThemedBorder {
                token: FOCUS_RING,
                fallback: palette::ACCENT,
            },
        ))
        .with_children(|frame| {
            field = frame
                .spawn((
                    TextInput,
                    FIELD_FOCUS,
                    EditableText {
                        cursor_width: 0.15,
                        ..EditableText::new(text)
                    },
                    font,
                    TextLayout::no_wrap(),
                    ThemedText {
                        token: TEXT_INPUT_TEXT,
                        fallback: palette::LIGHT_GRAY_1,
                    },
                    TextCursorStyle {
                        color: palette::LIGHT_GRAY_1,
                        ..selection_style()
                    },
                    Node {
                        flex_grow: 1.0,
                        ..default()
                    },
                ))
                .id();
        });
    field
}

/// A press in a field focuses it. Without a `TabIndex` Bevy gives the
/// focus to the nearest ancestor with one: the editor. Not a tab stop, as
/// a popup's field is only there while the popup is.
const FIELD_FOCUS: TabIndex = TabIndex(-1);

fn selection_style() -> TextCursorStyle {
    TextCursorStyle {
        selection_color: palette::ACCENT.with_alpha(0.45),
        unfocused_selection_color: palette::ACCENT.with_alpha(0.2),
        ..default()
    }
}

/// `text` to read, select and copy: a read-only `TextInput`, wrapped to
/// the parent's width; returns the input, for the caller to mark.
///
/// Bevy sizes a `TextInput` by a count of lines and digits, not by its
/// text. So a hidden `Text` with the same text, font and wrapping takes
/// the room the text needs, and the input fills it.
#[cfg(feature = "lsp")]
pub(crate) fn selectable_text(
    parent: &mut ChildSpawnerCommands,
    text: &str,
    font: TextFont,
    color: ThemedText,
) -> Entity {
    let mut input = Entity::PLACEHOLDER;
    parent.spawn(Node::default()).with_children(|frame| {
        frame.spawn((
            Text::new(text),
            font.clone(),
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
        input = frame
            .spawn((
                TextInput,
                bevy::text::TextReadWriteMode::ReadOnly,
                FIELD_FOCUS,
                EditableText {
                    allow_newlines: true,
                    visible_lines: None,
                    // It all fits: nothing to scroll into view.
                    cursor_margin: Vec2::ZERO,
                    cursor_width: 0.0,
                    ..EditableText::new(text)
                },
                font,
                color,
                TextCursorStyle {
                    color: Color::NONE,
                    ..selection_style()
                },
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ))
            .id();
    });
    input
}

/// The go-to-line box over an editor's top right corner, while its
/// [`GotoLineState`] is active.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct GotoLineBox {
    pub editor: Entity,
}

type GotoLineEditor<'a> = (Entity, &'a GotoLineState, Option<&'a TextFont>);

/// Open or close each editor's go-to-line box with its state.
pub(crate) fn sync_goto_line_boxes(
    editors: Query<GotoLineEditor, (With<CodeEditor>, Changed<GotoLineState>)>,
    boxes: Query<(Entity, &GotoLineBox)>,
    mut commands: Commands,
) {
    for (editor, state, font) in &editors {
        let open = boxes
            .iter()
            .find(|(_, b)| b.editor == editor)
            .map(|(e, _)| e);
        match (state.active, open) {
            (true, None) => spawn_goto_line_box(&mut commands, editor, font),
            (false, Some(open)) => commands.entity(open).despawn(),
            _ => {}
        }
    }
}

fn spawn_goto_line_box(commands: &mut Commands, editor: Entity, font: Option<&TextFont>) {
    let font = TextFont {
        font: font.map(|f| f.font.clone()).unwrap_or_default(),
        ..TextFont::from_font_size(FONT_SIZE)
    };
    let mut field = Entity::PLACEHOLDER;
    commands
        .spawn((
            GotoLineBox { editor },
            Node {
                position_type: PositionType::Absolute,
                top: px(6),
                right: px(24),
                align_items: AlignItems::Center,
                column_gap: px(8),
                padding: UiRect::all(px(6)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(4)),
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
            BoxShadow::new(
                Srgba::BLACK.with_alpha(0.9).into(),
                px(0),
                px(0),
                px(1),
                px(4),
            ),
            GlobalZIndex(BOX_Z),
            ChildOf(editor),
        ))
        // A press in the box isn't the editor's (it would move the caret
        // and take focus from the field).
        .observe(|mut press: On<PointerPress>| press.propagate(false))
        .observe(|mut acquire: On<AcquireFocus>| acquire.propagate(false))
        .with_children(|row| {
            row.spawn((
                Text::new("Go to line"),
                font.clone(),
                ThemedText {
                    token: TEXT_DIM,
                    fallback: palette::LIGHT_GRAY_2,
                },
            ));
            field = text_field(row, "", font, 120.0);
        });
    commands.entity(field).insert(GotoLineField { editor });
}
