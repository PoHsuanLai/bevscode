//! Theme tokens → widget components, for widgets marked [`ThemedEditor`] or
//! [`ThemedMarkdown`], and single colours ([`ThemedBackground`],
//! [`ThemedText`], [`ThemedBorder`]).
//!
//! Runs when [`UiTheme`] changes, when a widget is marked, and when its
//! [`ThemeContext`] changes or goes (Feathers propagates it from
//! containers). Each
//! colour is the token's if the theme has it, else the widget's own: its
//! derived decoration colours, or its defaults. So the result depends on
//! the theme alone, and switching to a theme without a token undoes it.

use bevy::ecs::component::Mutable;
use bevy::ecs::entity::EntityHashSet;
use bevy::feathers::theme::{SurfaceLevel, ThemeContext, ThemeToken, UiTheme};
use bevy::prelude::*;
use bevy_code_editor::diagnostics::DiagnosticColors;
use bevy_code_editor::settings::{
    EditorDecorationColors, SyntaxColors, DEFAULT_BACKGROUND, DEFAULT_CARET, DEFAULT_FOREGROUND,
    DEFAULT_SELECTION,
};
use bevy_instanced_text::{TextCursorColor, TextSelectionColor};
use bevy_markdown::{CodeColors, MarkdownColors};

use crate::theme::theme_color;
use crate::tokens::*;

/// Styles a `CodeEditor` from the theme's `bevscode.editor.*`,
/// `bevscode.diagnostic.*` and `bevscode.syntax.*` tokens. The theme owns
/// these colours: they are rewritten on every theme change. Line spacing
/// isn't a colour: [`code_editor`](crate::code_editor) sets
/// [`LINE_HEIGHT`](crate::LINE_HEIGHT); a bundle adds it itself.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ThemedEditor;

/// Styles a `Markdown` view from the theme's `bevscode.markdown.*` and
/// `bevscode.syntax.*` tokens. The theme owns these colours: they are
/// rewritten on every theme change.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct ThemedMarkdown;

/// A themed markdown view whose code blocks sit on its parent's background
/// (no box), as a popup card's do: the card is already one.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct PlainCodeBlocks;

/// A component setting one colour of its entity from a theme token, or
/// from `fallback` when the theme lacks it (unlike Feathers'
/// `ThemeBackgroundColor` and kin, which show fuchsia).
pub(crate) trait ThemedColor: Component {
    /// The component the colour goes into.
    type Target: Component<Mutability = Mutable>;
    fn token(&self) -> &ThemeToken;
    fn fallback(&self) -> Color;
    fn apply(color: Color, target: &mut Mut<Self::Target>);
}

/// Sets a node's `BackgroundColor` from a theme token, or `fallback` when
/// the theme lacks it (unlike Feathers' `ThemeBackgroundColor`, which
/// shows fuchsia). The [`code_editor`](crate::code_editor) row uses it so
/// the gutter sits on the editor's colour.
#[derive(Component, Clone, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(BackgroundColor)]
pub struct ThemedBackground {
    pub token: ThemeToken,
    pub fallback: Color,
}

impl ThemedColor for ThemedBackground {
    type Target = BackgroundColor;
    fn token(&self) -> &ThemeToken {
        &self.token
    }
    fn fallback(&self) -> Color {
        self.fallback
    }
    fn apply(color: Color, target: &mut Mut<BackgroundColor>) {
        target.set_if_neq(BackgroundColor(color));
    }
}

/// Sets a text entity's (or text span's) `TextColor` from a theme token,
/// or `fallback` when the theme lacks it.
#[derive(Component, Clone, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(TextColor)]
pub struct ThemedText {
    pub token: ThemeToken,
    pub fallback: Color,
}

impl ThemedColor for ThemedText {
    type Target = TextColor;
    fn token(&self) -> &ThemeToken {
        &self.token
    }
    fn fallback(&self) -> Color {
        self.fallback
    }
    fn apply(color: Color, target: &mut Mut<TextColor>) {
        target.set_if_neq(TextColor(color));
    }
}

/// Sets all four sides of a node's `BorderColor` from a theme token, or
/// `fallback` when the theme lacks it.
#[derive(Component, Clone, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(BorderColor)]
pub struct ThemedBorder {
    pub token: ThemeToken,
    pub fallback: Color,
}

impl ThemedColor for ThemedBorder {
    type Target = BorderColor;
    fn token(&self) -> &ThemeToken {
        &self.token
    }
    fn fallback(&self) -> Color {
        self.fallback
    }
    fn apply(color: Color, target: &mut Mut<BorderColor>) {
        target.set_if_neq(BorderColor::all(color));
    }
}

/// Entities to re-sync this frame without a theme change: those whose
/// `ThemeContext` was removed (reparented out of a container).
fn removed_contexts(removed: &mut RemovedComponents<ThemeContext>) -> EntityHashSet {
    removed.read().collect()
}

/// Whether an entity needs its colours rewritten: the theme changed, its
/// marker was added or changed, or its surface context changed or went.
fn needs_sync<T: Component>(
    theme_changed: bool,
    marker: &Ref<T>,
    context: &Option<Ref<ThemeContext>>,
    removed: &EntityHashSet,
    entity: Entity,
) -> bool {
    theme_changed
        || marker.is_changed()
        || context.as_ref().is_some_and(|c| c.is_changed())
        || removed.contains(&entity)
}

type ThemedItem<C> = (
    Entity,
    Ref<'static, C>,
    Option<Ref<'static, ThemeContext>>,
    &'static mut <C as ThemedColor>::Target,
);

/// Writes each `C`'s colour into its target.
pub(crate) fn sync_themed<C: ThemedColor>(
    theme: Res<UiTheme>,
    mut removed: RemovedComponents<ThemeContext>,
    mut nodes: Query<ThemedItem<C>>,
) {
    let removed = removed_contexts(&mut removed);
    for (entity, themed, context, mut target) in &mut nodes {
        if !needs_sync(theme.is_changed(), &themed, &context, &removed, entity) {
            continue;
        }
        let look = Lookup::new(&theme, context.as_deref());
        C::apply(look.or(themed.token(), themed.fallback()), &mut target);
    }
}

/// Looks tokens up in one theme and surface.
struct Lookup<'a> {
    theme: &'a UiTheme,
    context: SurfaceLevel,
}

impl Lookup<'_> {
    fn new<'a>(theme: &'a UiTheme, context: Option<&ThemeContext>) -> Lookup<'a> {
        Lookup {
            theme,
            context: context.map(|c| c.0).unwrap_or_default(),
        }
    }

    fn get(&self, token: &ThemeToken) -> Option<Color> {
        theme_color(self.theme, token, self.context)
    }

    fn or(&self, token: &ThemeToken, fallback: Color) -> Color {
        self.get(token).unwrap_or(fallback)
    }
}

type EditorItem = (
    Entity,
    Ref<'static, ThemedEditor>,
    Option<Ref<'static, ThemeContext>>,
    &'static mut BackgroundColor,
    &'static mut TextColor,
    Option<&'static mut TextCursorColor>,
    Option<&'static mut TextSelectionColor>,
    Option<&'static mut EditorDecorationColors>,
    Option<&'static mut DiagnosticColors>,
    Option<&'static SyntaxColors>,
);

pub(crate) fn sync_editors(
    theme: Res<UiTheme>,
    mut removed: RemovedComponents<ThemeContext>,
    mut editors: Query<EditorItem>,
    mut commands: Commands,
) {
    let removed = removed_contexts(&mut removed);
    for (
        entity,
        marker,
        context,
        mut background,
        mut text,
        caret,
        selection,
        decorations,
        diagnostics,
        syntax,
    ) in &mut editors
    {
        if !needs_sync(theme.is_changed(), &marker, &context, &removed, entity) {
            continue;
        }
        let look = Lookup::new(&theme, context.as_deref());
        let bg = look.or(&EDITOR_BG, DEFAULT_BACKGROUND);
        background.set_if_neq(BackgroundColor(bg));
        text.set_if_neq(TextColor(look.or(&EDITOR_TEXT, DEFAULT_FOREGROUND)));
        // The text crate's colour components have no `PartialEq`.
        let caret_color = look.or(&EDITOR_CARET, DEFAULT_CARET);
        if let Some(mut caret) = caret.filter(|c| c.0 != caret_color) {
            caret.0 = caret_color;
        }
        let selection_color = look.or(&EDITOR_SELECTION, DEFAULT_SELECTION);
        if let Some(mut selection) = selection.filter(|s| s.0 != selection_color) {
            selection.0 = selection_color;
        }
        if let Some(mut decorations) = decorations {
            decorations.set_if_neq(EditorDecorationColors {
                line_numbers: look.get(&EDITOR_LINE_NUMBERS),
                line_numbers_active: look.get(&EDITOR_LINE_NUMBERS_ACTIVE),
                separator: look.get(&EDITOR_SEPARATOR),
                indent_guide: look.get(&EDITOR_INDENT_GUIDE),
                bracket_match: look.get(&EDITOR_BRACKET_MATCH),
                line_highlight: look.get(&EDITOR_LINE_HIGHLIGHT),
                fold_background: look.get(&EDITOR_FOLD_BG),
                whitespace: look.get(&EDITOR_WHITESPACE),
                link: look.get(&EDITOR_LINK),
            });
        }
        if let Some(mut diagnostics) = diagnostics {
            let default = DiagnosticColors::default();
            diagnostics.set_if_neq(DiagnosticColors {
                error: look.or(&DIAGNOSTIC_ERROR, default.error),
                warning: look.or(&DIAGNOSTIC_WARNING, default.warning),
                info: look.or(&DIAGNOSTIC_INFO, default.info),
                hint: look.or(&DIAGNOSTIC_HINT, default.hint),
            });
        }
        // Without syntax tokens the editor picks its preset by background;
        // with some, they go over that preset.
        let mut colors: Option<SyntaxColors> = None;
        for (token, captures) in SYNTAX_CAPTURES {
            if let Some(color) = look.get(token) {
                let colors = colors.get_or_insert_with(|| SyntaxColors::for_background(bg).clone());
                for capture in *captures {
                    colors.0.insert((*capture).to_string(), color);
                }
            }
        }
        match colors {
            Some(colors) if syntax != Some(&colors) => {
                commands.entity(entity).insert(colors);
            }
            None if syntax.is_some() => {
                commands.entity(entity).remove::<SyntaxColors>();
            }
            _ => {}
        }
    }
}

type MarkdownItem = (
    Entity,
    Ref<'static, ThemedMarkdown>,
    Option<Ref<'static, ThemeContext>>,
    &'static mut TextColor,
    &'static mut MarkdownColors,
    Option<&'static CodeColors>,
    Has<PlainCodeBlocks>,
);

pub(crate) fn sync_markdown(
    theme: Res<UiTheme>,
    mut removed: RemovedComponents<ThemeContext>,
    mut views: Query<MarkdownItem>,
    mut commands: Commands,
) {
    let removed = removed_contexts(&mut removed);
    for (entity, marker, context, mut text, mut colors, code, plain) in &mut views {
        if !needs_sync(theme.is_changed(), &marker, &context, &removed, entity) {
            continue;
        }
        let look = Lookup::new(&theme, context.as_deref());
        let text_color = look.or(&MARKDOWN_TEXT, TextColor::default().0);
        text.set_if_neq(TextColor(text_color));
        let boxed = |token| {
            if plain {
                Some(Color::NONE)
            } else {
                look.get(token)
            }
        };
        colors.set_if_neq(MarkdownColors {
            link: look.get(&MARKDOWN_LINK),
            code_bg: boxed(&MARKDOWN_CODE_BG),
            code_border: boxed(&MARKDOWN_CODE_BORDER),
            inline_code_bg: look.get(&MARKDOWN_INLINE_CODE_BG),
            blockquote_border: look.get(&MARKDOWN_BLOCKQUOTE_BORDER),
            hr: look.get(&MARKDOWN_RULE),
        });
        // Without syntax tokens the view picks its preset by text colour;
        // with some, they go over that preset.
        let mut themed = CodeColors::for_text(text_color);
        let mut any = false;
        let mut set = |token: &ThemeToken, field: &mut Color| {
            if let Some(color) = look.get(token) {
                *field = color;
                any = true;
            }
        };
        set(&SYNTAX_KEYWORD, &mut themed.keyword);
        // Markdown has no control-flow colour of its own.
        set(&SYNTAX_FUNCTION, &mut themed.function);
        set(&SYNTAX_TYPE, &mut themed.type_name);
        set(&SYNTAX_VARIABLE, &mut themed.variable);
        set(&SYNTAX_CONSTANT, &mut themed.constant);
        set(&SYNTAX_STRING, &mut themed.string);
        set(&SYNTAX_COMMENT, &mut themed.comment);
        set(&SYNTAX_OPERATOR, &mut themed.operator);
        set(&SYNTAX_PUNCTUATION, &mut themed.punctuation);
        set(&SYNTAX_PROPERTY, &mut themed.property);
        set(&SYNTAX_CONSTRUCTOR, &mut themed.constructor);
        set(&SYNTAX_LABEL, &mut themed.label);
        set(&SYNTAX_ESCAPE, &mut themed.escape);
        set(&SYNTAX_EMBEDDED, &mut themed.embedded);
        if any {
            if code != Some(&themed) {
                commands.entity(entity).insert(themed);
            }
        } else if code.is_some() {
            commands.entity(entity).remove::<CodeColors>();
        }
    }
}
