//! The gutter as parts: separate UI nodes that point at an editor with
//! [`EditorPartOf`], the way Bevy's `Scrollbar` points at its scroll area.
//! The host places them as ordinary flex nodes (left of the text, right of
//! it, reordered, or not at all); each draws from the editor's
//! [`VisibleLines`], so wrap, folds and scroll stay aligned as long as the
//! part's top is level with the editor's.
//!
//! - [`LineNumbers`]: the line-number column (instanced text).
//! - [`FoldGutter`]: fold chevrons; a press toggles the fold on its line.
//! - [`GlyphMargin`]: [`GlyphMarkers`](crate::plugin::GlyphMarkers) icons;
//!   a press triggers [`GlyphMarginClicked`](crate::plugin::GlyphMarginClicked)
//!   on the editor.
//! - [`ChangeBars`]: the bars of the editor's
//!   [`GutterDecorations`](crate::plugin::GutterDecorations).
//! - [`GutterSeparator`]: the 1 px line between gutter and text.
//!
//! Each part sizes its own width from the editor's font. [`spawn_code_editor`]
//! spawns the standard row: glyph margin, numbers, fold chevrons, change
//! bars, separator, then the editor.

use bevy::picking::events::{PointerLeave, PointerMove, PointerPress, PointerScroll};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::scene::{bsn, Scene};
use bevy::ui::ScrollPosition;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;

use crate::display_map::VisibleLines;
use crate::text_view::{CellPx, InstancedText};
use crate::types::{CodeEditor, FoldState, HoveredGutterLine};

/// Links a gutter part to the editor it shows. When the editor despawns the
/// part loses the link and is emptied (no text, no markers, zero width); it
/// isn't despawned with it, since the host placed it.
///
/// An entity holds one part component: a [`GlyphMargin`] and
/// [`ChangeBars`] on one node would be sized as the first and draw both.
///
/// Derives `FromTemplate` like `ChildOf`, so a scene names the editor:
/// `bsn! { #editor CodeEditor } ... FoldGutter EditorPartOf(#editor)`.
#[derive(Component, FromTemplate, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, PartialEq)]
#[relationship(relationship_target = EditorParts)]
pub struct EditorPartOf(pub Entity);

/// The parts showing an editor ([`EditorPartOf`]'s other side).
#[derive(Component, Default, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
#[relationship_target(relationship = EditorPartOf)]
pub struct EditorParts(Vec<Entity>);

impl EditorParts {
    /// The part entities.
    pub fn parts(&self) -> &[Entity] {
        &self.0
    }
}

/// How [`LineNumbers`] labels lines.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Reflect,
)]
#[reflect(Debug, PartialEq)]
pub enum LineNumbersMode {
    /// Every line's number.
    #[default]
    On,
    /// Distance from the caret's line (which shows its own number).
    Relative,
    /// Every tenth line, and the caret's.
    Interval,
}

/// The line-number column. Its own entity is the text view: one row per
/// visible row of the editor, right-aligned, the caret lines in the
/// active colour.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(
    Node = Node { overflow: Overflow::clip(), ..default() },
    InstancedText<String>,
    bevy_instanced_text::LineStyles,
    bevy::text::TextLayout = bevy::text::TextLayout::no_wrap().with_justify(bevy::text::Justify::Right),
    bevy_instanced_text::TextColor,
    ScrollPosition,
)]
pub struct LineNumbers {
    pub mode: LineNumbersMode,
    /// The column is at least this many digits wide.
    pub min_chars: u32,
}

impl Default for LineNumbers {
    fn default() -> Self {
        Self {
            mode: LineNumbersMode::On,
            min_chars: 2,
        }
    }
}

/// The fold-chevron column (`Folding::show_controls` picks which chevrons
/// show). A press on a foldable line toggles its fold.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(Node = Node { overflow: Overflow::clip(), ..default() })]
pub struct FoldGutter;

/// The glyph-margin column: the editor's `GlyphMarkers` as icons, and
/// deleted-line marks from its `GutterDecorations`.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(Node = Node { overflow: Overflow::clip(), ..default() })]
pub struct GlyphMargin {
    /// At least this wide; it grows with the line height.
    pub min_width: f32,
}

impl Default for GlyphMargin {
    fn default() -> Self {
        Self { min_width: 16.0 }
    }
}

/// The change-bar column: the editor's `GutterDecorations` as thin bars.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(Node = Node { overflow: Overflow::clip(), ..default() })]
pub struct ChangeBars {
    pub width: f32,
}

impl Default for ChangeBars {
    fn default() -> Self {
        Self { width: 10.0 }
    }
}

/// A 1 px line in the editor's separator colour.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(Node = Node { width: Val::Px(1.0), ..default() }, BackgroundColor)]
pub struct GutterSeparator;

/// What [`spawn_code_editor`] spawned.
#[derive(Clone, Copy, Debug)]
pub struct CodeEditorRow {
    /// The row node holding the gutter parts and the editor.
    pub row: Entity,
    pub editor: Entity,
}

/// The editor's `Node` in the standard assembly: it fills the rest of the
/// row, with 10 px of top padding and 4 px left of its text.
fn editor_node() -> Node {
    Node {
        flex_grow: 1.0,
        min_width: Val::Px(0.0),
        padding: UiRect {
            left: Val::Px(4.0),
            top: Val::Px(10.0),
            ..default()
        },
        ..default()
    }
}

/// The standard assembly as a scene: a row (named `CodeEditorRow`, a
/// stretched flex row) holding a [`GlyphMargin`], [`LineNumbers`],
/// [`FoldGutter`], [`ChangeBars`] and a [`GutterSeparator`] linked to the
/// editor (named `CodeEditor`), which fills the rest of the row and takes
/// `editor`'s entries (its text, grammar, settings, a `Node` patch). Size
/// the row by patching its `Node` after including the scene. The editor
/// draws [`DEFAULT_BACKGROUND`] unless `editor` sets a `BackgroundColor`,
/// and the gutter parts take the editor's background.
/// [`spawn_code_editor`] spawns the same with bundles, for code that needs
/// the entities.
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # use bevy::scene::bsn;
/// # use bevy_code_editor::prelude::*;
/// # fn setup(mut commands: Commands) {
/// commands.spawn_scene(bsn! {
///     @bevy_code_editor::gutter::code_editor(bsn! { TextSource("fn main() {}\n") })
///     Node { width: percent(100), height: percent(100) }
/// });
/// # }
/// ```
///
/// [`DEFAULT_BACKGROUND`]: crate::settings::DEFAULT_BACKGROUND
pub fn code_editor(editor: impl Scene) -> impl Scene {
    use crate::settings::DEFAULT_BACKGROUND;
    let editor_node = editor_node();
    bsn! {
        #CodeEditorRow
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
        }
        Children [
            #GlyphMargin GlyphMargin EditorPartOf(#CodeEditor)
            --
            #LineNumbers LineNumbers EditorPartOf(#CodeEditor)
            --
            #FoldGutter FoldGutter EditorPartOf(#CodeEditor)
            --
            #ChangeBars ChangeBars EditorPartOf(#CodeEditor)
            --
            #GutterSeparator GutterSeparator EditorPartOf(#CodeEditor)
            --
            #CodeEditor
            CodeEditor
            editor_node
            // `Node` requires a transparent `BackgroundColor`, which would
            // win over `CodeEditor`'s required one.
            BackgroundColor(DEFAULT_BACKGROUND)
            @editor
        ]
    }
}

/// Spawn the standard assembly ([`code_editor`]'s, with bundles): a row
/// node (`row`, typically the host's `Node` sizing it and its
/// `RenderLayers`; its flex direction and alignment are set to a stretched
/// row) holding a [`GlyphMargin`], [`LineNumbers`], [`FoldGutter`],
/// [`ChangeBars`] and a [`GutterSeparator`] linked to the editor (`editor`,
/// a [`CodeEditor`] and its settings), which fills the rest of the row. The
/// editor gets 10 px of top padding and 4 px left of its text unless
/// `editor` brings its own `Node`. The editor draws [`DEFAULT_BACKGROUND`]
/// unless `editor` brings a `BackgroundColor` (`BackgroundColor(Color::NONE)`
/// for a see-through editor), and the gutter parts take the editor's
/// background.
///
/// [`DEFAULT_BACKGROUND`]: crate::settings::DEFAULT_BACKGROUND
pub fn spawn_code_editor(
    commands: &mut Commands,
    row: impl Bundle,
    editor: impl Bundle,
) -> CodeEditorRow {
    let row = commands
        .spawn((Node::default(), Name::new("CodeEditorRow")))
        .insert(row)
        .id();
    // The parts align with the editor only in a stretched row.
    commands.entity(row).entry::<Node>().and_modify(|mut node| {
        node.flex_direction = FlexDirection::Row;
        node.align_items = AlignItems::Stretch;
    });
    let editor = commands
        .spawn((
            editor_node(),
            // `Node` requires a transparent `BackgroundColor`, which would
            // win over `CodeEditor`'s required one; `editor` may override.
            BackgroundColor(crate::settings::DEFAULT_BACKGROUND),
            Name::new("CodeEditor"),
        ))
        .insert(editor)
        .id();
    let part = |name: &'static str| (EditorPartOf(editor), ChildOf(row), Name::new(name));
    commands.spawn((GlyphMargin::default(), part("GlyphMargin")));
    commands.spawn((LineNumbers::default(), part("LineNumbers")));
    commands.spawn((FoldGutter, part("FoldGutter")));
    commands.spawn((ChangeBars::default(), part("ChangeBars")));
    commands.spawn((GutterSeparator, part("GutterSeparator")));
    commands.entity(editor).insert(ChildOf(row));
    CodeEditorRow { row, editor }
}

/// The editor's row height in px, from its font.
pub(crate) fn editor_line_height(font: &TextFont, line_height: &bevy::text::LineHeight) -> f32 {
    crate::text_view::line_height_px(*line_height, font.font_size)
}

/// Width of a [`GlyphMargin`] for rows `line_height` px tall.
pub(crate) fn glyph_margin_width(margin: &GlyphMargin, line_height: f32) -> f32 {
    line_height.max(margin.min_width)
}

/// Width of a [`FoldGutter`] for rows `line_height` px tall (none when
/// `Folding::show_controls` is `Never`).
pub(crate) fn fold_gutter_width(folding: &crate::settings::Folding, line_height: f32) -> f32 {
    match folding.show_controls {
        crate::settings::ShowFoldingControls::Never => 0.0,
        _ => line_height.max(16.0),
    }
}

fn digit_count(n: usize) -> u32 {
    n.max(1).ilog10() + 1
}

type EditorMetrics<'w, 's> = Query<
    'w,
    's,
    (
        &'static TextFont,
        &'static bevy::text::LineHeight,
        &'static MonoCellWidth,
        &'static InstancedText<RopeBuffer>,
        &'static crate::settings::Folding,
    ),
    With<CodeEditor>,
>;

type SizedParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static EditorPartOf,
        &'static mut Node,
        Option<&'static LineNumbers>,
        Option<&'static FoldGutter>,
        Option<&'static GlyphMargin>,
        Option<&'static ChangeBars>,
    ),
    Or<(
        With<LineNumbers>,
        With<FoldGutter>,
        With<GlyphMargin>,
        With<ChangeBars>,
    )>,
>;

/// Size each part's width from its editor's font, line height and line
/// count (a [`LineNumbers`] part's horizontal `Px` padding added). The
/// plugin owns parts' `Node::width`.
pub(crate) fn size_gutter_parts(editors: EditorMetrics, mut parts: SizedParts) {
    for (part_of, mut node, numbers, fold, glyph, bars) in &mut parts {
        let Ok((font, line_height, mono, buffer, folding)) = editors.get(part_of.0) else {
            continue;
        };
        let line_height = editor_line_height(font, line_height);
        // Box sizing is border-box: the numbers' horizontal padding adds to
        // their text. Icon parts centre their markers in the whole node and
        // take no padding.
        let px = |v: Val| if let Val::Px(v) = v { v } else { 0.0 };
        let width = if let Some(numbers) = numbers {
            let chars = digit_count(buffer.len_lines())
                .max(numbers.min_chars)
                .max(1);
            mono.px() * chars as f32 + px(node.padding.left) + px(node.padding.right)
        } else if fold.is_some() {
            fold_gutter_width(folding, line_height)
        } else if let Some(glyph) = glyph {
            glyph_margin_width(glyph, line_height)
        } else if let Some(bars) = bars {
            bars.width.max(0.0)
        } else {
            continue;
        };
        let width = Val::Px(width);
        if node.width != width {
            node.width = width;
        }
    }
}

/// Parts take their editor's `RenderLayers`, so a host drawing editors to
/// several cameras gets the gutter on the same one.
pub(crate) fn sync_part_render_layers(
    mut commands: Commands,
    editors: Query<Option<&bevy::camera::visibility::RenderLayers>, With<CodeEditor>>,
    parts: Query<(
        Entity,
        &EditorPartOf,
        Option<&bevy::camera::visibility::RenderLayers>,
    )>,
) {
    for (part, part_of, layers) in &parts {
        let Ok(editor_layers) = editors.get(part_of.0) else {
            continue;
        };
        match (editor_layers, layers) {
            (Some(want), Some(have)) if want == have => {}
            (Some(want), _) => {
                commands.entity(part).insert(want.clone());
            }
            (None, Some(_)) => {
                commands
                    .entity(part)
                    .remove::<bevy::camera::visibility::RenderLayers>();
            }
            (None, None) => {}
        }
    }
}

type PartColors<'w, 's> = Query<
    'w,
    's,
    (
        &'static EditorPartOf,
        Has<GutterSeparator>,
        &'static mut BackgroundColor,
    ),
    Without<CodeEditor>,
>;

/// Gutter parts take their editor's background, so the gutter reads as part
/// of the editor whatever is behind the row; separators take its separator
/// colour.
pub(crate) fn sync_part_colors(
    editors: Query<crate::settings::EditorColors, With<CodeEditor>>,
    mut parts: PartColors,
) {
    for (part_of, separator, mut color) in &mut parts {
        let Ok(colors) = editors.get(part_of.0) else {
            continue;
        };
        let want = if separator {
            colors.palette().separator
        } else {
            colors.background.0
        };
        if color.0 != want {
            color.0 = want;
        }
    }
}

type PartHit<'w, 's> = Query<'w, 's, (&'static EditorPartOf, &'static ComputedNode)>;

type HoverEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static VisibleLines,
        &'static ScrollPosition,
        &'static mut HoveredGutterLine,
    ),
    With<CodeEditor>,
>;

/// Hovering a part sets its editor's [`HoveredGutterLine`] (which
/// `Folding::show_controls::Mouseover` shows a chevron on).
pub(crate) fn on_part_hover(
    trigger: On<PointerMove>,
    parts: PartHit,
    toggles: Query<&crate::plugin::gutter_decorations::GutterFoldChevron>,
    mut editors: HoverEditors,
) {
    let event = trigger.event();
    let Ok((part_of, computed)) = parts.get(event.entity) else {
        return;
    };
    let Ok((visible, scroll, mut hovered)) = editors.get_mut(part_of.0) else {
        return;
    };
    let original = trigger.original_event_target();
    let line = if original == event.entity {
        let Some(local) = crate::input::mouse::hit_to_local_px(&event.hit, computed) else {
            return;
        };
        visible.line_at_y(local.y, scroll.y).map(|l| l as usize)
    } else if let Ok(toggle) = toggles.get(original) {
        // Over a fold toggle: its line (the hit is measured in the toggle).
        Some(toggle.line)
    } else {
        return;
    };
    if hovered.0 != line {
        hovered.0 = line;
    }
}

/// Leaving a part clears its editor's [`HoveredGutterLine`].
pub(crate) fn on_part_out(
    trigger: On<PointerLeave>,
    parts: Query<&EditorPartOf>,
    mut editors: Query<&mut HoveredGutterLine, With<CodeEditor>>,
) {
    let Ok(part_of) = parts.get(trigger.event().entity) else {
        return;
    };
    if let Ok(mut hovered) = editors.get_mut(part_of.0) {
        if hovered.0.is_some() {
            hovered.0 = None;
        }
    }
}

type FoldPressEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static VisibleLines,
        &'static ScrollPosition,
        &'static mut FoldState,
        &'static crate::settings::Folding,
    ),
    With<CodeEditor>,
>;

/// A primary press on a [`FoldGutter`] beside a fold toggle toggles the
/// fold starting on the line under it. (A press on the toggle itself is
/// the toggle's: it proposes `ValueChange<bool>`, see
/// [`on_fold_toggle_change`]. Without Bevy's `CheckboxPlugin` the press
/// reaches the part, which toggles the toggle's line.)
pub(crate) fn on_fold_gutter_press(
    trigger: On<PointerPress>,
    parts: Query<(&EditorPartOf, &ComputedNode), With<FoldGutter>>,
    toggles: Query<&crate::plugin::gutter_decorations::GutterFoldChevron>,
    mut editors: FoldPressEditors,
) {
    let event = trigger.event();
    if event.button != PointerButton::Primary {
        return;
    }
    let Ok((part_of, computed)) = parts.get(event.entity) else {
        return;
    };
    let Ok((visible, scroll, mut folds, folding)) = editors.get_mut(part_of.0) else {
        return;
    };
    if !folding.enabled {
        return;
    }
    let original = trigger.original_event_target();
    let line = if original == event.entity {
        let Some(local) = crate::input::mouse::hit_to_local_px(&event.hit, computed) else {
            return;
        };
        let Some(line) = visible.line_at_y(local.y, scroll.y) else {
            return;
        };
        line as usize
    } else if let Ok(toggle) = toggles.get(original) {
        toggle.line
    } else {
        return;
    };
    if folds.is_foldable_line(line) {
        folds.toggle_fold_at_line(line);
    }
}

/// A press on a [`GlyphMargin`] triggers
/// [`GlyphMarginClicked`](crate::plugin::GlyphMarginClicked) on its editor.
pub(crate) fn on_glyph_margin_press(
    trigger: On<PointerPress>,
    parts: Query<(&EditorPartOf, &ComputedNode), With<GlyphMargin>>,
    editors: Query<(&VisibleLines, &ScrollPosition), With<CodeEditor>>,
    mut commands: Commands,
) {
    let event = trigger.event();
    if trigger.original_event_target() != event.entity {
        return;
    }
    let Ok((part_of, computed)) = parts.get(event.entity) else {
        return;
    };
    let Some(local) = crate::input::mouse::hit_to_local_px(&event.hit, computed) else {
        return;
    };
    let Ok((visible, scroll)) = editors.get(part_of.0) else {
        return;
    };
    let Some(line) = visible.line_at_y(local.y, scroll.y) else {
        return;
    };
    commands.trigger(crate::plugin::GlyphMarginClicked {
        entity: part_of.0,
        line: line as usize,
        button: event.button,
    });
}

type ToggleEditors<'w, 's> =
    Query<'w, 's, (&'static mut FoldState, &'static crate::settings::Folding), With<CodeEditor>>;

/// The press a fold toggle's click will finish: its button and the line
/// the toggle showed then (pooled toggles move between lines).
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct TogglePress {
    button: PointerButton,
    line: usize,
}

/// Record each press on a fold toggle, so its `ValueChange` can be
/// checked against it.
pub(crate) fn on_fold_toggle_press(
    press: On<PointerPress>,
    toggles: Query<&crate::plugin::gutter_decorations::GutterFoldChevron>,
    mut commands: Commands,
) {
    if press.original_event_target() != press.entity {
        return;
    }
    if let Ok(toggle) = toggles.get(press.entity) {
        commands.entity(press.entity).insert(TogglePress {
            button: press.button,
            line: toggle.line,
        });
    }
}

/// A fold toggle's `ValueChange<bool>` (`true` = expanded) folds or
/// unfolds its region; the toggle's `Checked` then follows `FoldState`.
/// Only a primary click, on the line the toggle showed when pressed,
/// counts (Bevy's checkbox reports any button).
pub(crate) fn on_fold_toggle_change(
    change: On<bevy::ui_widgets::ValueChange<bool>>,
    toggles: Query<(
        &crate::plugin::gutter_decorations::GutterFoldChevron,
        &ChildOf,
        Option<&TogglePress>,
    )>,
    parts: Query<&EditorPartOf, With<FoldGutter>>,
    mut editors: ToggleEditors,
) {
    let Ok((toggle, child_of, press)) = toggles.get(change.source) else {
        return;
    };
    let Some(press) = press else {
        return;
    };
    if press.button != PointerButton::Primary || press.line != toggle.line {
        return;
    }
    let Ok(part_of) = parts.get(child_of.parent()) else {
        return;
    };
    let Ok((mut folds, folding)) = editors.get_mut(part_of.0) else {
        return;
    };
    if folding.enabled
        && folds.is_foldable_line(toggle.line)
        && folds.is_folded_line(toggle.line) == change.value
    {
        folds.toggle_fold_at_line(toggle.line);
    }
}

/// A pressed fold toggle takes input focus (Bevy's checkbox does); give it
/// straight back to the editor, so typing continues whether or not the
/// press became a click.
pub(crate) fn return_focus_from_toggles(
    focus: Option<ResMut<bevy::input_focus::InputFocus>>,
    toggles: Query<&ChildOf, With<crate::plugin::gutter_decorations::GutterFoldChevron>>,
    parts: Query<&EditorPartOf>,
) {
    let Some(mut focus) = focus else {
        return;
    };
    let Some(focused) = focus.get() else {
        return;
    };
    let Ok(child_of) = toggles.get(focused) else {
        return;
    };
    if let Ok(part_of) = parts.get(child_of.parent()) {
        focus.set(part_of.0, bevy::input_focus::FocusCause::Navigated);
    }
}

/// A press on a gutter part (or anything in it) focuses its editor. The
/// parts sit beside the editor in the row, not inside it, so Bevy's
/// click-to-focus request would otherwise bubble up to the window and clear
/// focus.
pub(crate) fn focus_editor_from_part(
    mut acquire: On<bevy::input_focus::AcquireFocus>,
    parts: Query<&EditorPartOf>,
    focus: Option<ResMut<bevy::input_focus::InputFocus>>,
) {
    let Ok(part_of) = parts.get(acquire.event_target()) else {
        return;
    };
    acquire.propagate(false);
    if let Some(mut focus) = focus.filter(|f| f.get() != Some(part_of.0)) {
        focus.set(part_of.0, bevy::input_focus::FocusCause::Pressed);
    }
}

/// A press on the editor's row, outside every part and the editor, focuses
/// the editor: the request reaches an entity holding that `CodeEditor` and
/// a part linked to it (the gutter's row). Parts' hit tests leave out their
/// shared edges, so the pixel column where two parts meet is the row's (a
/// click at x = 80, where one part ends and the next starts, cleared
/// focus). Any other container is left alone: a press on its blank space
/// clears focus as usual.
pub(crate) fn focus_editor_from_row(
    mut acquire: On<bevy::input_focus::AcquireFocus>,
    children: Query<&Children>,
    editors: Query<(), With<CodeEditor>>,
    parts: Query<&EditorPartOf>,
    focus: Option<ResMut<bevy::input_focus::InputFocus>>,
) {
    let Ok(children) = children.get(acquire.event_target()) else {
        return;
    };
    let Some(editor) = children
        .iter()
        .filter_map(|child| parts.get(child).ok().map(|part_of| part_of.0))
        .find(|editor| editors.contains(*editor) && children.contains(editor))
    else {
        return;
    };
    acquire.propagate(false);
    if let Some(mut focus) = focus.filter(|f| f.get() != Some(editor)) {
        focus.set(editor, bevy::input_focus::FocusCause::Pressed);
    }
}

/// A wheel over a part scrolls its editor.
pub(crate) fn forward_part_scroll(
    mut trigger: On<PointerScroll>,
    parts: Query<&EditorPartOf>,
    mut commands: Commands,
) {
    let Ok(part_of) = parts.get(trigger.event().entity) else {
        return;
    };
    trigger.propagate(false);
    let mut scroll = trigger.event().clone();
    scroll.entity = part_of.0;
    commands.trigger(scroll);
}

type CaretEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static VisibleLines,
        &'static ScrollPosition,
        &'static InstancedText<RopeBuffer>,
        &'static mut crate::types::SelectionState,
    ),
    With<CodeEditor>,
>;

/// A primary press on a [`LineNumbers`] part puts the caret at the start
/// of the line beside it and focuses the editor.
pub(crate) fn on_line_numbers_press(
    trigger: On<PointerPress>,
    parts: Query<(&EditorPartOf, &ComputedNode), With<LineNumbers>>,
    mut editors: CaretEditors,
    focus: Option<ResMut<bevy::input_focus::InputFocus>>,
) {
    let event = trigger.event();
    if event.button != PointerButton::Primary {
        return;
    }
    if trigger.original_event_target() != event.entity {
        return;
    }
    let Ok((part_of, computed)) = parts.get(event.entity) else {
        return;
    };
    let Some(local) = crate::input::mouse::hit_to_local_px(&event.hit, computed) else {
        return;
    };
    let Ok((visible, scroll, buffer, mut sel)) = editors.get_mut(part_of.0) else {
        return;
    };
    let Some(line) = visible.line_at_y(local.y, scroll.y) else {
        return;
    };
    let line = (line as usize).min(buffer.len_lines().saturating_sub(1));
    sel.selections.set_cursor(buffer.line_to_char(line));
    if let Some(mut focus) = focus {
        focus.set(part_of.0, bevy::input_focus::FocusCause::Navigated);
    }
}

type UnlinkedParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        Option<&'static Children>,
        Option<&'static mut InstancedText<String>>,
    ),
>;

/// A part that lost its editor (the editor despawned) is emptied.
pub(crate) fn on_part_unlinked(
    trigger: On<Remove<EditorPartOf>>,
    mut parts: UnlinkedParts,
    mut commands: Commands,
) {
    let Ok((mut node, children, text)) = parts.get_mut(trigger.event().entity) else {
        return;
    };
    node.width = Val::Px(0.0);
    if let Some(mut text) = text {
        text.clear();
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).try_despawn();
    }
}

/// Registers the parts and their systems.
pub struct GutterPlugin;

impl Plugin for GutterPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<EditorPartOf>()
            .register_type::<EditorParts>()
            .register_type::<LineNumbers>()
            .register_type::<FoldGutter>()
            .register_type::<GlyphMargin>()
            .register_type::<ChangeBars>()
            .register_type::<GutterSeparator>()
            .register_type::<crate::plugin::gutter_decorations::GutterTokens>()
            .init_resource::<crate::plugin::gutter_decorations::GutterTokens>();
        app.add_systems(
            PostUpdate,
            (size_gutter_parts, sync_part_render_layers, sync_part_colors)
                .before(bevy::ui::UiSystems::Layout),
        );
        app.add_systems(
            PreUpdate,
            return_focus_from_toggles.after(bevy::picking::PickingSystems::Last),
        );
        app.add_systems(
            PostUpdate,
            crate::plugin::line_numbers::sync_line_numbers
                .before(bevy::ui::UiSystems::Layout)
                .before(bevy_instanced_text::TextLayoutSystems),
        );
        app.add_observer(on_part_hover)
            .add_observer(on_part_out)
            .add_observer(on_fold_gutter_press)
            .add_observer(on_glyph_margin_press)
            .add_observer(on_line_numbers_press)
            .add_observer(on_fold_toggle_change)
            .add_observer(on_fold_toggle_press)
            .add_observer(forward_part_scroll)
            .add_observer(focus_editor_from_part)
            .add_observer(focus_editor_from_row)
            .add_observer(on_part_unlinked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part in a scene names its editor with `#editor`, resolved like
    /// `ChildOf` (design D20).
    #[test]
    fn a_scene_names_the_editor_a_part_shows() {
        use bevy::scene::prelude::*;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ));
        let world = app.world_mut();
        let row = world
            .spawn_scene(bsn! {
                Children [
                    FoldGutter EditorPartOf(#editor)
                    --
                    LineNumbers EditorPartOf(#editor)
                    --
                    #editor
                ]
            })
            .unwrap()
            .id();
        let children: Vec<Entity> = world.get::<Children>(row).unwrap().to_vec();
        let editor = children[2];
        assert_eq!(world.get::<Name>(editor).unwrap().as_str(), "editor");
        for part in &children[..2] {
            assert_eq!(
                world.get::<EditorPartOf>(*part),
                Some(&EditorPartOf(editor))
            );
        }
        assert_eq!(
            world.get::<EditorParts>(editor).unwrap().parts(),
            &children[..2]
        );
    }

    /// The scene and `spawn_code_editor` build the same assembly, and the
    /// scene's `editor` entries reach the editor (patching its `Node`).
    #[test]
    fn the_scene_matches_spawn_code_editor() {
        use bevy::ecs::system::RunSystemOnce;
        use bevy::scene::prelude::*;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ));
        let world = app.world_mut();
        let scene_row = world
            .spawn_scene(code_editor(bsn! { Node { padding: UiRect::all(px(2)) } }))
            .unwrap()
            .id();
        let spawned = world
            .run_system_once(|mut commands: Commands| {
                spawn_code_editor(
                    &mut commands,
                    (),
                    (
                        CodeEditor,
                        Node {
                            padding: UiRect::all(px(2)),
                            ..editor_node()
                        },
                    ),
                )
            })
            .unwrap();
        world.flush();

        let shape = |world: &World, row: Entity| {
            let node = world.get::<Node>(row).unwrap();
            let children: Vec<Entity> = world.get::<Children>(row).unwrap().to_vec();
            let editor = *children.last().unwrap();
            let names: Vec<String> = children
                .iter()
                .map(|c| world.get::<Name>(*c).unwrap().to_string())
                .collect();
            let parts_link = children[..children.len() - 1]
                .iter()
                .all(|p| world.get::<EditorPartOf>(*p) == Some(&EditorPartOf(editor)));
            let editor_node = world.get::<Node>(editor).unwrap();
            (
                world.get::<Name>(row).unwrap().to_string(),
                node.flex_direction,
                node.align_items,
                names,
                parts_link,
                world.get::<CodeEditor>(editor).is_some(),
                (
                    editor_node.flex_grow,
                    editor_node.min_width,
                    editor_node.padding,
                ),
                world.get::<BackgroundColor>(editor).map(|b| b.0),
            )
        };
        let from_scene = shape(world, scene_row);
        assert_eq!(from_scene, shape(world, spawned.row));
        assert_eq!(from_scene.6 .2, UiRect::all(px(2)));
        assert_eq!(from_scene.7, Some(crate::settings::DEFAULT_BACKGROUND));
    }

    #[test]
    fn digit_counts() {
        assert_eq!(digit_count(0), 1);
        assert_eq!(digit_count(9), 1);
        assert_eq!(digit_count(10), 2);
        assert_eq!(digit_count(12345), 5);
    }
}
