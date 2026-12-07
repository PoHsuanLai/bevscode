//! Row geometry under soft wrap and folds.
//!
//! Every overlay and hit test must place things on the row the layout drew,
//! not on "buffer line × line height". These tests lay out a document whose
//! first line wraps over several display rows (and, in the fold test, hide
//! lines), then check that the things after it land on the right row.

#![cfg(test)]

use bevy::ecs::system::RunSystemOnce;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerPress};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::text::{LineBreak, LineHeight, TextLayout};
use bevy::ui::ComputedNode;
use bevy_instanced_text::view::layout_produce::produce_layouts;
use bevy_instanced_text::{
    DisplayLayout, DisplayRow, HiddenLines, InstancedText, LineStyles, MonoCellWidth, TextWrap,
};
use bevy_instanced_text_editor::RopeBuffer;

use crate::display_map::{RowDecorations, RowLayer, RowPlacement};
use crate::settings::{CursorSettings, Rulers};
use crate::types::{CodeEditor, CursorState, FoldState, SelectionState};

const LINE_H: f32 = 20.0;
const CELL_W: f32 = 8.0;
/// Room for 10 cells per row.
const WRAP_W: f32 = 10.0 * CELL_W;
const NODE: Vec2 = Vec2::new(400.0, 400.0);

/// Line 0 wraps over several display rows; line 1 is indented one level.
const WRAPPED_THEN_INDENTED: &str = "aaaa bbbb cccc dddd eeee ffff\n    x\ny\n";

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    crate::test_support::add_text_plugins(&mut app);
    app.init_resource::<InputFocus>();
    app.init_resource::<ButtonInput<KeyCode>>();
    app
}

/// A code editor laid out with soft wrap at [`WRAP_W`].
fn spawn_wrapped_editor(app: &mut App, text: &str) -> Entity {
    let entity = app
        .world_mut()
        .spawn((
            CodeEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            ComputedNode {
                size: NODE,
                inverse_scale_factor: 1.0,
                ..default()
            },
            TextFont::from_font_size(14.0),
            LineHeight::Px(LINE_H),
            MonoCellWidth::Px(CELL_W),
            TextWrap {
                width: Some(WRAP_W),
                indent_px: 0.0,
            },
            TextLayout {
                linebreak: LineBreak::WordBoundary,
                ..default()
            },
            HiddenLines::default(),
            LineStyles::default(),
            DisplayLayout::default(),
        ))
        .id();
    // In this harness the first pass lays the text out unwrapped; the
    // second applies the wrap width.
    relayout(app);
    relayout(app);
    entity
}

fn relayout(app: &mut App) {
    app.world_mut()
        .run_system_once(produce_layouts::<RopeBuffer>)
        .unwrap();
    app.update();
}

fn layout(app: &App, entity: Entity) -> DisplayLayout {
    app.world().get::<DisplayLayout>(entity).unwrap().clone()
}

/// The first display row of `buffer_line`.
fn first_row_of(layout: &DisplayLayout, buffer_line: u32) -> DisplayRow {
    layout
        .lines
        .iter()
        .find(|r| r.buffer_row.0 == buffer_line)
        .unwrap_or_else(|| panic!("buffer line {buffer_line} is not laid out"))
        .display_row
}

/// Precondition for every test: line 0 really wraps.
fn assert_line_0_wraps(layout: &DisplayLayout) {
    let rows_of_line_0 = layout.lines.iter().filter(|r| r.buffer_row.0 == 0).count();
    assert!(
        rows_of_line_0 >= 2,
        "test setup: line 0 should wrap over several rows, got {rows_of_line_0}",
    );
}

#[test]
fn indent_guides_sit_on_the_indented_line_after_a_wrapped_line() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);

    app.world_mut()
        .run_system_once(crate::plugin::ui_elements::update_indent_guides)
        .unwrap();

    let guides = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Under, RowLayer::IndentGuides);
    let rows: Vec<DisplayRow> = guides.iter().map(|r| r.display_row).collect();
    assert_eq!(
        rows,
        vec![first_row_of(&layout, 1)],
        "the one guide belongs to line 1's row",
    );
}

#[test]
fn rulers_cover_every_laid_out_row_including_wrap_continuations() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .entity_mut(entity)
        .insert(Rulers(vec![crate::settings::RulerOption {
            column: 4,
            color: None,
        }]));
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);

    app.world_mut()
        .run_system_once(crate::plugin::ui_elements::update_rulers)
        .unwrap();

    let rulers = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Under, RowLayer::Rulers);
    let mut rows: Vec<u32> = rulers.iter().map(|r| r.display_row.0).collect();
    rows.sort_unstable();
    let mut expected: Vec<u32> = layout.lines.iter().map(|r| r.display_row.0).collect();
    expected.sort_unstable();
    assert_eq!(rows, expected);
}

#[test]
fn caret_after_a_wrapped_line_is_drawn_on_its_own_row() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);

    // Caret at the start of line 2 ("y").
    let line_2_start = WRAPPED_THEN_INDENTED.find("y\n").unwrap();
    {
        let world = app.world_mut();
        let mut e = world.entity_mut(entity);
        e.get_mut::<SelectionState>()
            .unwrap()
            .selections
            .set_cursor(line_2_start);
        e.get_mut::<CursorState>().unwrap().position.0 = line_2_start;
        e.insert(CursorSettings::default());
        world
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Pressed);
    }

    app.world_mut()
        .run_system_once(crate::plugin::cursor::push_cursor_overlays)
        .unwrap();

    let carets = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Over, RowLayer::Carets);
    assert_eq!(carets.len(), 1);
    assert_eq!(carets[0].display_row, first_row_of(&layout, 2));
}

/// Press at node-local `local_pos` (top-left origin) with Alt held.
fn alt_click(app: &mut App, entity: Entity, local_pos: Vec2) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::AltLeft);
    // The UI picking backend reports positions normalized to the node's
    // centre: (-0.5, -0.5) .. (0.5, 0.5).
    let norm = local_pos / NODE - Vec2::splat(0.5);
    let camera = app.world_mut().spawn_empty().id();
    let window = app.world_mut().spawn_empty().id();
    let target = bevy::window::WindowRef::Entity(window)
        .normalize(None)
        .unwrap();
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: local_pos,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(camera, 0.0, Some(norm.extend(0.0)), None),
        count: 1,
    });
}

#[test]
fn alt_click_on_a_line_after_a_wrapped_line_adds_a_cursor_there() {
    let mut app = app();
    app.add_observer(crate::input::mouse::on_alt_click);
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);

    // Middle of line 2's row ("y"), in the first cell.
    let row = layout.find_line(first_row_of(&layout, 2)).unwrap().clone();
    alt_click(
        &mut app,
        entity,
        Vec2::new(CELL_W * 0.25, row.y_top + LINE_H * 0.5),
    );

    let sel = app.world().get::<SelectionState>(entity).unwrap();
    let heads: Vec<usize> = sel.selections.iter().map(|s| s.head_offset().0).collect();
    let line_2_start = WRAPPED_THEN_INDENTED.find("y\n").unwrap();
    assert!(
        heads.contains(&line_2_start),
        "alt-click on line 2 should add a cursor at {line_2_start}, got {heads:?}",
    );
}

#[test]
fn fold_highlight_follows_the_folded_line_after_a_wrapped_line() {
    let text = "aaaa bbbb cccc dddd eeee ffff\nfn f() {\n    x\n}\nz\n";
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, text);
    {
        let world = app.world_mut();
        let mut e = world.entity_mut(entity);
        let mut fold = e.get_mut::<FoldState>().unwrap();
        fold.add_region(crate::types::fold::FoldRegion {
            start_line: 1,
            end_line: 3,
            is_folded: true,
            kind: crate::types::fold::FoldKind::Block,
            indent_level: 0,
        });
        e.get_mut::<crate::settings::Folding>().unwrap().highlight = true;
        let mut hidden = bevy::platform::collections::HashSet::default();
        hidden.insert(bevy_instanced_text::BufferLine(2));
        hidden.insert(bevy_instanced_text::BufferLine(3));
        e.insert(HiddenLines::new(hidden));
    }
    relayout(&mut app);
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);

    app.world_mut()
        .run_system_once(crate::plugin::ui_elements::update_fold_highlights)
        .unwrap();

    let rects = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Under, RowLayer::FoldBand);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].display_row, first_row_of(&layout, 1));
}

#[test]
fn the_current_line_band_is_drawn_behind_the_carets_row() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let layout = layout(&app, entity);

    let line_2_start = WRAPPED_THEN_INDENTED.find("y\n").unwrap();
    app.world_mut()
        .get_mut::<SelectionState>(entity)
        .unwrap()
        .selections
        .set_cursor(line_2_start);

    app.world_mut()
        .run_system_once(crate::plugin::cursor::update_cursor_line_highlight)
        .unwrap();

    let rows = app.world().get::<RowDecorations>(entity).unwrap();
    let band = rows.rects(RowPlacement::Under, RowLayer::CurrentLine);
    assert_eq!(band.len(), 1);
    assert_eq!(band[0].display_row, first_row_of(&layout, 2));
    assert_eq!(band[0].vertical, bevy_instanced_text::RowVertical::FullRow);
    let colors = app
        .world()
        .get::<crate::settings::EditorDecorationColors>(entity)
        .unwrap();
    let text = app.world().get::<bevy::text::TextColor>(entity).unwrap().0;
    let background = app.world().get::<BackgroundColor>(entity).unwrap().0;
    assert_eq!(
        band[0].color,
        colors.resolve(text, background).line_highlight
    );

    // A wrapped line is banded on every row it covers.
    app.world_mut()
        .get_mut::<SelectionState>(entity)
        .unwrap()
        .selections
        .set_cursor(2);
    app.world_mut()
        .run_system_once(crate::plugin::cursor::update_cursor_line_highlight)
        .unwrap();
    let rows = app.world().get::<RowDecorations>(entity).unwrap();
    let banded: Vec<DisplayRow> = rows
        .rects(RowPlacement::Under, RowLayer::CurrentLine)
        .iter()
        .map(|r| r.display_row)
        .collect();
    let line_0: Vec<DisplayRow> = layout
        .lines
        .iter()
        .filter(|r| r.buffer_row.0 == 0)
        .map(|r| r.display_row)
        .collect();
    assert!(line_0.len() > 1);
    assert_eq!(banded, line_0);

    // `RenderLineHighlight::None` takes it away.
    app.world_mut()
        .get_mut::<crate::settings::CursorLine>(entity)
        .unwrap()
        .render_line_highlight = crate::settings::RenderLineHighlight::None;
    app.world_mut()
        .run_system_once(crate::plugin::cursor::update_cursor_line_highlight)
        .unwrap();
    let rows = app.world().get::<RowDecorations>(entity).unwrap();
    assert!(rows
        .rects(RowPlacement::Under, RowLayer::CurrentLine)
        .is_empty());
}

#[test]
fn line_numbers_skip_the_rows_a_wrapped_line_continues_on() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);
    let continuations = layout.lines.iter().filter(|r| r.buffer_row.0 == 0).count() - 1;

    app.world_mut()
        .entity_mut(entity)
        .insert(bevy_instanced_text::MonoFontFaces::default());
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    app.world_mut().spawn((
        crate::gutter::LineNumbers::default(),
        crate::gutter::EditorPartOf(entity),
    ));
    app.world_mut()
        .run_system_once(crate::plugin::line_numbers::sync_line_numbers)
        .unwrap();

    let mut views = app
        .world_mut()
        .query::<(&crate::gutter::LineNumbers, &InstancedText<String>)>();
    let (_, text) = views.single(app.world()).unwrap();
    let mut expected = vec!["1"];
    expected.extend(std::iter::repeat_n("", continuations));
    expected.extend(["2", "3", "4"]);
    assert_eq!(text.split('\n').collect::<Vec<_>>(), expected);
}

/// `VisibleLines::scroll_y` is the scroll the rows were laid out at, even
/// when `ScrollPosition` moved after the layout.
#[test]
fn visible_lines_record_the_layouts_scroll() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .get_mut::<bevy::ui::ScrollPosition>(entity)
        .unwrap()
        .y = 30.0;
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let visible = app
        .world()
        .get::<crate::display_map::VisibleLines>(entity)
        .unwrap();
    assert_eq!(visible.scroll_y, 0.0);
    let first = visible.rows_at(30.0).next().unwrap();
    assert_eq!(first.y, visible.lines[0].y - 30.0);
}

/// A gutter spawned after the editor published its rows still gets them,
/// though nothing it watches changes afterwards.
#[test]
fn a_gutter_spawned_late_is_filled() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, "a\nb\n");
    app.world_mut()
        .entity_mut(entity)
        .insert(bevy_instanced_text::MonoFontFaces::default());
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    app.add_systems(Update, crate::plugin::line_numbers::sync_line_numbers);
    app.update();
    app.update();
    app.world_mut().spawn((
        crate::gutter::LineNumbers::default(),
        crate::gutter::EditorPartOf(entity),
    ));
    app.update();

    let mut views = app
        .world_mut()
        .query::<(&crate::gutter::LineNumbers, &InstancedText<String>)>();
    let (_, text) = views.single(app.world()).unwrap();
    assert_eq!(text.as_str(), "1\n2\n3");
}

/// Primary press on `entity` (a node `size` px) at node-local `local_pos`.
fn press(app: &mut App, entity: Entity, size: Vec2, local_pos: Vec2) {
    let norm = local_pos / size - Vec2::splat(0.5);
    let camera = app.world_mut().spawn_empty().id();
    // Pointer events bubble up `ChildOf` and then to the window, which
    // must be a `Window` (bubbling stops there).
    let window = app.world_mut().spawn(bevy::window::Window::default()).id();
    let target = bevy::window::WindowRef::Entity(window)
        .normalize(None)
        .unwrap();
    app.world_mut().trigger(PointerPress {
        entity,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: local_pos,
            },
        ),
        button: PointerButton::Primary,
        hit: HitData::new(camera, 0.0, Some(norm.extend(0.0)), None),
        count: 1,
    });
    app.world_mut().flush();
}

const PART: Vec2 = Vec2::new(20.0, NODE.y);

/// A gutter part of `entity`, laid out beside it.
fn spawn_part(app: &mut App, entity: Entity, part: impl Bundle) -> Entity {
    app.world_mut()
        .spawn((
            part,
            crate::gutter::EditorPartOf(entity),
            ComputedNode {
                size: PART,
                inverse_scale_factor: 1.0,
                ..default()
            },
        ))
        .id()
}

/// The row of `buffer_line`'s first row, `VisibleLines`-relative.
fn row_y(app: &App, entity: Entity, buffer_line: u32) -> f32 {
    app.world()
        .get::<crate::display_map::VisibleLines>(entity)
        .unwrap()
        .first_row_of(buffer_line, 0.0)
        .unwrap()
        .y
}

/// A press on the fold gutter beside a wrapped line's successor folds the
/// region starting there, not one the wrap shifted it onto.
#[test]
fn a_press_on_the_fold_gutter_toggles_the_fold_beside_it() {
    let mut app = app();
    app.add_observer(crate::gutter::on_fold_gutter_press);
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .get_mut::<FoldState>(entity)
        .unwrap()
        .add_region(crate::types::fold::FoldRegion::new(
            1,
            2,
            crate::types::fold::FoldKind::Block,
        ));
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let gutter = spawn_part(&mut app, entity, crate::gutter::FoldGutter);
    let y = row_y(&app, entity, 1) + LINE_H / 2.0;

    press(&mut app, gutter, PART, Vec2::new(5.0, y));
    assert!(app
        .world()
        .get::<FoldState>(entity)
        .unwrap()
        .is_folded_line(1));
    press(&mut app, gutter, PART, Vec2::new(5.0, y));
    assert!(!app
        .world()
        .get::<FoldState>(entity)
        .unwrap()
        .is_folded_line(1));
}

#[test]
fn a_press_on_the_glyph_margin_reports_the_line_beside_it() {
    #[derive(Resource, Default)]
    struct Clicks(Vec<(Entity, usize)>);
    let mut app = app();
    app.init_resource::<Clicks>()
        .add_observer(crate::gutter::on_glyph_margin_press)
        .add_observer(
            |click: On<crate::plugin::GlyphMarginClicked>, mut clicks: ResMut<Clicks>| {
                clicks.0.push((click.entity, click.line));
            },
        );
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let margin = spawn_part(&mut app, entity, crate::gutter::GlyphMargin::default());
    let y = row_y(&app, entity, 2) + LINE_H / 2.0;

    press(&mut app, margin, PART, Vec2::new(5.0, y));
    assert_eq!(app.world().resource::<Clicks>().0, [(entity, 2)]);
}

#[test]
fn parts_are_sized_from_their_editor() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let numbers = spawn_part(&mut app, entity, crate::gutter::LineNumbers::default());
    let margin = spawn_part(&mut app, entity, crate::gutter::GlyphMargin::default());
    let fold = spawn_part(&mut app, entity, crate::gutter::FoldGutter);
    let bars = spawn_part(&mut app, entity, crate::gutter::ChangeBars { width: 3.0 });
    app.world_mut()
        .get_mut::<Node>(numbers)
        .unwrap()
        .padding
        .left = Val::Px(2.0);
    app.world_mut()
        .run_system_once(crate::gutter::size_gutter_parts)
        .unwrap();
    let width = |part| app.world().get::<Node>(part).unwrap().width;
    // Four lines: one digit, padded to `min_chars` (2), plus the padding.
    assert_eq!(width(numbers), Val::Px(2.0 * CELL_W + 2.0));
    assert_eq!(width(margin), Val::Px(LINE_H));
    assert_eq!(width(fold), Val::Px(LINE_H));
    assert_eq!(width(bars), Val::Px(3.0));
    assert_eq!(
        app.world().get::<Node>(numbers).unwrap().overflow,
        Overflow::clip()
    );
}

#[test]
fn parts_take_their_editors_render_layers() {
    use bevy::camera::visibility::RenderLayers;
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, "a\n");
    app.world_mut()
        .entity_mut(entity)
        .insert(RenderLayers::layer(3));
    let part = spawn_part(&mut app, entity, crate::gutter::FoldGutter);
    app.world_mut()
        .run_system_once(crate::gutter::sync_part_render_layers)
        .unwrap();
    assert_eq!(
        app.world().get::<RenderLayers>(part),
        Some(&RenderLayers::layer(3))
    );
    app.world_mut().entity_mut(entity).remove::<RenderLayers>();
    app.world_mut()
        .run_system_once(crate::gutter::sync_part_render_layers)
        .unwrap();
    assert!(app.world().get::<RenderLayers>(part).is_none());
}

#[test]
fn spawn_code_editor_puts_the_parts_before_the_editor() {
    let mut app = app();
    let spawned = app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::gutter::spawn_code_editor(
                &mut commands,
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    width: Val::Px(300.0),
                    ..default()
                },
                CodeEditor,
            )
        })
        .unwrap();
    let world = app.world();
    let children: Vec<Entity> = world.get::<Children>(spawned.row).unwrap().iter().collect();
    assert_eq!(children.len(), 6);
    assert_eq!(children[5], spawned.editor);
    assert!(world
        .get::<crate::gutter::GlyphMargin>(children[0])
        .is_some());
    assert!(world
        .get::<crate::gutter::LineNumbers>(children[1])
        .is_some());
    assert!(world
        .get::<crate::gutter::FoldGutter>(children[2])
        .is_some());
    assert!(world
        .get::<crate::gutter::ChangeBars>(children[3])
        .is_some());
    assert!(world
        .get::<crate::gutter::GutterSeparator>(children[4])
        .is_some());
    let parts = world
        .get::<crate::gutter::EditorParts>(spawned.editor)
        .unwrap();
    assert_eq!(parts.parts(), &children[..5]);
    // The host's row `Node` keeps its size but is made a stretched row.
    let row_node = world.get::<Node>(spawned.row).unwrap();
    assert_eq!(row_node.width, Val::Px(300.0));
    assert_eq!(row_node.flex_direction, FlexDirection::Row);
    assert_eq!(row_node.align_items, AlignItems::Stretch);
    let editor_node = world.get::<Node>(spawned.editor).unwrap();
    assert_eq!(editor_node.flex_grow, 1.0);
}

/// `Node` requires a (transparent) `BackgroundColor`, so spawning the
/// editor's `Node` before `CodeEditor` used to leave the editor without its
/// required background: it showed whatever was behind it.
#[test]
fn spawn_code_editor_keeps_the_editor_background() {
    let red = Color::srgb(1.0, 0.0, 0.0);
    let mut app = app();
    let (plain, styled) = app
        .world_mut()
        .run_system_once(move |mut commands: Commands| {
            let plain = crate::gutter::spawn_code_editor(&mut commands, (), CodeEditor).editor;
            let styled = crate::gutter::spawn_code_editor(
                &mut commands,
                (),
                (CodeEditor, BackgroundColor(red)),
            )
            .editor;
            (plain, styled)
        })
        .unwrap();
    let world = app.world();
    assert_eq!(
        world.get::<BackgroundColor>(plain).unwrap().0,
        crate::settings::DEFAULT_BACKGROUND
    );
    assert_eq!(world.get::<BackgroundColor>(styled).unwrap().0, red);
}

/// The gutter reads as part of the editor: its parts take the editor's
/// background, not whatever is behind the row, and so does the separator
/// unless it's given a colour (no line, as in VS Code, Zed and CodeMirror).
#[test]
fn gutter_parts_take_the_editor_background() {
    let red = Color::srgb(1.0, 0.0, 0.0);
    let mut app = app();
    let spawned = app
        .world_mut()
        .run_system_once(move |mut commands: Commands| {
            crate::gutter::spawn_code_editor(&mut commands, (), (CodeEditor, BackgroundColor(red)))
        })
        .unwrap();
    app.world_mut()
        .run_system_once(crate::gutter::sync_part_colors)
        .unwrap();
    let world = app.world();
    let parts = world
        .get::<crate::gutter::EditorParts>(spawned.editor)
        .unwrap();
    for &part in parts.parts() {
        assert_eq!(world.get::<BackgroundColor>(part).unwrap().0, red);
    }

    let blue = Color::srgb(0.0, 0.0, 1.0);
    app.world_mut()
        .entity_mut(spawned.editor)
        .insert(crate::settings::EditorDecorationColors {
            separator: Some(blue),
            ..default()
        });
    app.world_mut()
        .run_system_once(crate::gutter::sync_part_colors)
        .unwrap();
    let world = app.world();
    for &part in world
        .get::<crate::gutter::EditorParts>(spawned.editor)
        .unwrap()
        .parts()
    {
        let separator = world.get::<crate::gutter::GutterSeparator>(part).is_some();
        let color = world.get::<BackgroundColor>(part).unwrap().0;
        assert_eq!(color, if separator { blue } else { red });
    }
}

/// Clicking the gutter keeps (or gives) the editor focus: Bevy's
/// click-to-focus request from a part, or from the row between two parts,
/// used to bubble to the window, which clears focus.
#[test]
fn a_focus_request_from_a_gutter_part_focuses_its_editor() {
    let mut app = app();
    app.add_observer(crate::gutter::focus_editor_from_part)
        .add_observer(crate::gutter::focus_editor_from_row);
    let spawned = app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            crate::gutter::spawn_code_editor(&mut commands, (), CodeEditor)
        })
        .unwrap();
    let window = app.world_mut().spawn(Window::default()).id();
    app.world_mut()
        .entity_mut(spawned.row)
        .insert(ChildOf(window));
    let parts = app
        .world()
        .get::<crate::gutter::EditorParts>(spawned.editor)
        .unwrap()
        .parts()
        .to_vec();
    // The row too: where two parts meet, neither's hit test takes the
    // pixel, and the press lands on the row.
    for part in parts.into_iter().chain([spawned.row]) {
        app.world_mut()
            .resource_mut::<bevy::input_focus::InputFocus>()
            .clear();
        app.world_mut().trigger(bevy::input_focus::AcquireFocus {
            focused_entity: part,
            window,
        });
        assert_eq!(
            app.world()
                .resource::<bevy::input_focus::InputFocus>()
                .get(),
            Some(spawned.editor)
        );
    }
}

/// A press on blank space in any other container holding an editor still
/// clears focus: only the gutter's row stands in for its editor.
#[test]
fn a_focus_request_from_a_plain_container_leaves_the_editor_alone() {
    let mut app = app();
    app.add_observer(crate::gutter::focus_editor_from_row)
        .add_observer(bevy::input_focus::on_window_acquire_focus_clear);
    let window = app.world_mut().spawn(Window::default()).id();
    let panel = app
        .world_mut()
        .spawn((Node::default(), ChildOf(window)))
        .id();
    let editor = app.world_mut().spawn((CodeEditor, ChildOf(panel))).id();
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(editor, bevy::input_focus::FocusCause::Pressed);
    app.world_mut().trigger(bevy::input_focus::AcquireFocus {
        focused_entity: panel,
        window,
    });
    assert_eq!(
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get(),
        None
    );
}

#[test]
fn a_press_on_a_line_number_puts_the_caret_on_that_line() {
    let mut app = app();
    app.add_observer(crate::gutter::on_line_numbers_press);
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let numbers = spawn_part(&mut app, entity, crate::gutter::LineNumbers::default());
    let y = row_y(&app, entity, 2) + LINE_H / 2.0;

    press(&mut app, numbers, PART, Vec2::new(5.0, y));
    let head = app
        .world()
        .get::<SelectionState>(entity)
        .unwrap()
        .selections
        .primary()
        .head_offset()
        .0;
    let line_2: usize = WRAPPED_THEN_INDENTED
        .split('\n')
        .take(2)
        .map(|l| l.len() + 1)
        .sum();
    assert_eq!(head, line_2);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(entity));
}

#[test]
fn a_wheel_over_a_part_scrolls_its_editor() {
    use bevy::picking::events::PointerScroll;
    #[derive(Resource, Default)]
    struct Scrolled(Vec<Entity>);
    let mut app = app();
    app.init_resource::<Scrolled>()
        .add_observer(crate::gutter::forward_part_scroll)
        .add_observer(|scroll: On<PointerScroll>, mut seen: ResMut<Scrolled>| {
            seen.0.push(scroll.entity);
        });
    let entity = spawn_wrapped_editor(&mut app, "a\n");
    let part = spawn_part(&mut app, entity, crate::gutter::LineNumbers::default());
    let camera = app.world_mut().spawn_empty().id();
    let window = app.world_mut().spawn_empty().id();
    let target = bevy::window::WindowRef::Entity(window)
        .normalize(None)
        .unwrap();
    app.world_mut().trigger(PointerScroll {
        entity: part,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: Vec2::ZERO,
            },
        ),
        unit: bevy::input::mouse::MouseScrollUnit::Line,
        x: 0.0,
        y: -1.0,
        phase: bevy::input::touch::TouchPhase::Moved,
        hit: HitData::new(camera, 0.0, None, None),
    });
    app.world_mut().flush();
    assert!(app.world().resource::<Scrolled>().0.contains(&entity));
}

#[test]
fn a_part_whose_editor_despawns_is_emptied() {
    let mut app = app();
    app.add_observer(crate::gutter::on_part_unlinked);
    let entity = spawn_wrapped_editor(&mut app, "a\nb\n");
    app.world_mut()
        .entity_mut(entity)
        .insert(bevy_instanced_text::MonoFontFaces::default());
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let numbers = spawn_part(&mut app, entity, crate::gutter::LineNumbers::default());
    let marker = app.world_mut().spawn(ChildOf(numbers)).id();
    app.world_mut()
        .run_system_once(crate::plugin::line_numbers::sync_line_numbers)
        .unwrap();
    assert!(!app
        .world()
        .get::<InstancedText<String>>(numbers)
        .unwrap()
        .is_empty());

    app.world_mut().despawn(entity);
    app.world_mut().flush();
    assert!(app
        .world()
        .get::<InstancedText<String>>(numbers)
        .unwrap()
        .is_empty());
    assert!(app.world().get_entity(marker).is_err());
    assert_eq!(
        app.world().get::<Node>(numbers).unwrap().width,
        Val::Px(0.0)
    );
}

/// An editor with a fold on line 1 and a `FoldGutter` whose toggles are
/// laid out (the toggle entity is returned).
fn editor_with_fold_toggle(app: &mut App) -> (Entity, Entity, Entity) {
    use crate::plugin::gutter_decorations::chevrons::sync_fold_chevron_icons;
    let entity = spawn_wrapped_editor(app, WRAPPED_THEN_INDENTED);
    app.world_mut()
        .get_mut::<crate::settings::Folding>(entity)
        .unwrap()
        .show_controls = crate::settings::ShowFoldingControls::Always;
    app.world_mut()
        .get_mut::<FoldState>(entity)
        .unwrap()
        .add_region(crate::types::fold::FoldRegion::new(
            1,
            2,
            crate::types::fold::FoldKind::Block,
        ));
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    let gutter = spawn_part(app, entity, crate::gutter::FoldGutter);
    app.world_mut()
        .run_system_once(sync_fold_chevron_icons)
        .unwrap();
    let toggle = app.world().get::<Children>(gutter).unwrap()[0];
    (entity, gutter, toggle)
}

/// Fold toggles are checkboxes: `Checked` while expanded, following
/// `FoldState`.
#[test]
fn a_fold_toggle_is_checked_while_its_region_is_expanded() {
    use crate::plugin::gutter_decorations::chevrons::sync_fold_chevron_icons;
    let mut app = app();
    let (entity, _, toggle) = editor_with_fold_toggle(&mut app);
    let toggle_ref = app.world().entity(toggle);
    assert!(toggle_ref.contains::<bevy::ui_widgets::Checkbox>());
    assert_eq!(
        toggle_ref
            .get::<crate::plugin::gutter_decorations::GutterFoldChevron>()
            .unwrap()
            .line,
        1
    );
    assert!(toggle_ref.contains::<bevy::ui::Checked>());
    // No visuals here (D21): bevscode draws the chevron.
    assert!(!toggle_ref.contains::<ImageNode>());

    app.world_mut()
        .get_mut::<FoldState>(entity)
        .unwrap()
        .toggle_fold_at_line(1);
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    app.world_mut()
        .run_system_once(sync_fold_chevron_icons)
        .unwrap();
    assert!(!app.world().entity(toggle).contains::<bevy::ui::Checked>());
}

/// Primary press then click on `toggle`, as Bevy's checkbox reports it:
/// the press is recorded, the click proposes `ValueChange(value)`.
fn click_toggle(app: &mut App, toggle: Entity, button: PointerButton, value: bool) {
    let camera = app.world_mut().spawn_empty().id();
    let window = app.world_mut().spawn(bevy::window::Window::default()).id();
    let target = bevy::window::WindowRef::Entity(window)
        .normalize(None)
        .unwrap();
    app.world_mut().trigger(PointerPress {
        entity: toggle,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: Vec2::ZERO,
            },
        ),
        button,
        hit: HitData::new(camera, 0.0, Some(Vec3::ZERO), None),
        count: 1,
    });
    app.world_mut().flush();
    app.world_mut().trigger(bevy::ui_widgets::ValueChange {
        source: toggle,
        value,
        is_final: true,
    });
    app.world_mut().flush();
}

/// The toggle proposes `ValueChange<bool>` (`true` = expanded); the editor
/// applies a primary click's.
#[test]
fn a_fold_toggles_value_change_folds_and_unfolds() {
    let mut app = app();
    app.add_observer(crate::gutter::on_fold_toggle_change)
        .add_observer(crate::gutter::on_fold_toggle_press);
    let (entity, _, toggle) = editor_with_fold_toggle(&mut app);
    let folded = |app: &App| {
        app.world()
            .get::<FoldState>(entity)
            .unwrap()
            .is_folded_line(1)
    };

    click_toggle(&mut app, toggle, PointerButton::Primary, false);
    assert!(folded(&app));
    // Already folded: proposing "collapsed" again changes nothing.
    click_toggle(&mut app, toggle, PointerButton::Primary, false);
    assert!(folded(&app));
    click_toggle(&mut app, toggle, PointerButton::Primary, true);
    assert!(!folded(&app));
    // Bevy's checkbox reports any button; only the primary one folds.
    click_toggle(&mut app, toggle, PointerButton::Secondary, false);
    click_toggle(&mut app, toggle, PointerButton::Middle, false);
    assert!(!folded(&app));
}

/// A pressed toggle (which Bevy's checkbox focuses) gives focus straight
/// back to the editor, click or not.
#[test]
fn a_pressed_fold_toggle_returns_focus_to_the_editor() {
    let mut app = app();
    let (entity, _, toggle) = editor_with_fold_toggle(&mut app);
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(toggle, FocusCause::Pressed);
    app.world_mut()
        .run_system_once(crate::gutter::return_focus_from_toggles)
        .unwrap();
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(entity));
}

/// Moving over a toggle hovers its line (the hit is in the toggle's own
/// coordinates, so it isn't hit-tested against the part).
#[test]
fn hovering_a_fold_toggle_hovers_its_line() {
    use bevy::picking::events::PointerMove;
    let mut app = app();
    app.add_observer(crate::gutter::on_part_hover);
    let (entity, _, toggle) = editor_with_fold_toggle(&mut app);
    let camera = app.world_mut().spawn_empty().id();
    let window = app.world_mut().spawn(bevy::window::Window::default()).id();
    let target = bevy::window::WindowRef::Entity(window)
        .normalize(None)
        .unwrap();
    app.world_mut().trigger(PointerMove {
        entity: toggle,
        pointer: Pointer::new(
            PointerId::Mouse,
            Location {
                target: bevy::camera::NormalizedRenderTarget::Window(target),
                position: Vec2::ZERO,
            },
        ),
        hit: HitData::new(camera, 0.0, Some(Vec3::new(-0.5, -0.5, 0.0)), None),
        delta: Vec2::ZERO,
    });
    app.world_mut().flush();
    assert_eq!(
        app.world()
            .get::<crate::types::HoveredGutterLine>(entity)
            .unwrap()
            .0,
        Some(1)
    );
}

/// Without Bevy's `CheckboxPlugin` a press on a toggle bubbles to the fold
/// gutter, which toggles the toggle's line (not the line at the press's y,
/// which is measured in the toggle).
#[test]
fn a_press_on_a_toggle_without_checkbox_plugin_toggles_its_line() {
    let mut app = app();
    app.add_observer(crate::gutter::on_fold_gutter_press);
    let (entity, _, toggle) = editor_with_fold_toggle(&mut app);
    press(&mut app, toggle, Vec2::splat(16.0), Vec2::new(1.0, 1.0));
    assert!(app
        .world()
        .get::<FoldState>(entity)
        .unwrap()
        .is_folded_line(1));
}

/// A `TextAnchor` sits at its character's left edge and its row's top, as
/// tall as the row, after a wrapped line.
/// Where a caret at `offset` is drawn: its row-relative x plus the row's
/// offset, and the row.
fn caret_x_and_row(
    app: &mut App,
    entity: Entity,
    offset: usize,
) -> (f32, bevy_instanced_text::LayoutRow) {
    app.world_mut()
        .run_system_once(crate::display_map::publish_visible_lines)
        .unwrap();
    {
        let world = app.world_mut();
        let mut e = world.entity_mut(entity);
        e.get_mut::<SelectionState>()
            .unwrap()
            .selections
            .set_cursor(offset);
        e.get_mut::<CursorState>().unwrap().position.0 = offset;
        e.insert(CursorSettings::default());
        world
            .resource_mut::<InputFocus>()
            .set(entity, FocusCause::Pressed);
    }
    app.world_mut()
        .run_system_once(crate::plugin::cursor::push_cursor_overlays)
        .unwrap();
    let caret = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Over, RowLayer::Carets)[0];
    let layout = layout(app, entity);
    let row = layout
        .lines
        .iter()
        .find(|r| r.display_row == caret.display_row)
        .unwrap()
        .clone();
    let caret_x = match caret.horizontal {
        bevy_instanced_text::RowSpanX::Range { start, .. }
        | bevy_instanced_text::RowSpanX::ToLineEnd { start } => start,
    };
    (caret_x + row.x_offset, row)
}

#[test]
fn a_text_anchor_sits_on_its_character() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    // `x` on line 1, after four spaces.
    let offset = WRAPPED_THEN_INDENTED.find('x').unwrap();
    let anchor = app
        .world_mut()
        .spawn((crate::popup::TextAnchor { offset }, ChildOf(entity)))
        .id();
    app.world_mut()
        .run_system_once(crate::popup::place_text_anchors)
        .unwrap();
    let (caret_x, _) = caret_x_and_row(&mut app, entity, offset);
    // This node has no inset and no scroll.
    let node = app.world().get::<Node>(anchor).unwrap();
    assert_eq!(node.display, Display::Flex);
    assert_eq!(node.left, Val::Px(caret_x));
    assert_eq!(node.top, Val::Px(row_y(&app, entity, 1)));
    assert_eq!(node.height, Val::Px(LINE_H));
    assert_eq!(node.width, Val::Px(0.0));
}

#[test]
fn a_text_anchor_allows_for_the_editors_border_and_moves_its_popup_now() {
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let border = Vec2::new(3.0, 2.0);
    let padding = Vec2::new(5.0, 7.0);
    {
        let mut computed = app.world_mut().get_mut::<ComputedNode>(entity).unwrap();
        computed.border.min_inset = border;
        computed.padding.min_inset = padding;
    }
    relayout(&mut app);
    // The editor was laid out with its border-box corner at (100, 50).
    let corner = Vec2::new(100.0, 50.0);
    app.world_mut()
        .entity_mut(entity)
        .insert(UiGlobalTransform::from_translation(corner + NODE * 0.5));
    let offset = WRAPPED_THEN_INDENTED.find('x').unwrap();
    // The anchor and its popup, still where the last layout put them.
    let anchor = app
        .world_mut()
        .spawn((
            crate::popup::TextAnchor { offset },
            ChildOf(entity),
            UiGlobalTransform::from_translation(Vec2::ZERO),
        ))
        .id();
    let popup = app
        .world_mut()
        .spawn((
            ChildOf(anchor),
            UiGlobalTransform::from_translation(Vec2::new(10.0, 20.0)),
        ))
        .id();
    app.world_mut()
        .run_system_once(crate::popup::place_text_anchors)
        .unwrap();
    let (caret_x, row) = caret_x_and_row(&mut app, entity, offset);
    // From the editor's border-box corner: the caret's x is from the text
    // area (inside border and padding); a row's `y_top` already is.
    let local = Vec2::new(border.x + padding.x + caret_x, row.y_top);
    let node = app.world().get::<Node>(anchor).unwrap();
    assert_eq!(
        node.left,
        Val::Px(local.x - border.x),
        "from inside the border"
    );
    assert_eq!(node.top, Val::Px(local.y - border.y));
    let at = |e| app.world().get::<UiGlobalTransform>(e).unwrap().translation;
    assert_eq!(at(anchor), corner + local, "moved this frame");
    assert_eq!(at(popup), Vec2::new(10.0, 20.0) + corner + local, "with it");
}

#[test]
fn a_text_anchor_outside_an_editor_is_hidden() {
    let mut app = app();
    let parent = app.world_mut().spawn(Node::default()).id();
    let anchor = app
        .world_mut()
        .spawn((crate::popup::TextAnchor { offset: 0 }, ChildOf(parent)))
        .id();
    app.world_mut()
        .run_system_once(crate::popup::place_text_anchors)
        .unwrap();
    assert_eq!(
        app.world().get::<Node>(anchor).unwrap().display,
        Display::None
    );
}

#[test]
fn a_range_highlight_is_a_band_under_its_text() {
    use crate::highlights::{HighlightKind, RangeHighlight, RangeHighlightColors, RangeHighlights};
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let x = WRAPPED_THEN_INDENTED.find('x').unwrap();
    app.world_mut()
        .entity_mut(entity)
        .insert(RangeHighlights(vec![RangeHighlight {
            range: x..x + 1,
            kind: HighlightKind::Write,
        }]));
    app.world_mut()
        .run_system_once(crate::highlights::draw_range_highlights)
        .unwrap();
    let rects = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Under, RowLayer::DocumentHighlights)
        .to_vec();
    let layout = layout(&app, entity);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].display_row, first_row_of(&layout, 1));
    assert_eq!(rects[0].color, RangeHighlightColors::default().write);
    // Over the `x`: from where its caret goes, one advance wide.
    let (caret_x, row) = caret_x_and_row(&mut app, entity, x);
    let bevy_instanced_text::RowSpanX::Range { start, end } = rects[0].horizontal else {
        panic!("a bounded band");
    };
    assert_eq!(start + row.x_offset, caret_x);
    assert!(end > start);
}

#[test]
fn a_range_highlight_covers_every_row_its_line_wraps_onto() {
    use crate::highlights::{HighlightKind, RangeHighlight, RangeHighlights};
    let mut app = app();
    let entity = spawn_wrapped_editor(&mut app, WRAPPED_THEN_INDENTED);
    let line_0_len = WRAPPED_THEN_INDENTED.find('\n').unwrap();
    app.world_mut()
        .entity_mut(entity)
        .insert(RangeHighlights(vec![RangeHighlight {
            range: 0..line_0_len,
            kind: HighlightKind::Read,
        }]));
    app.world_mut()
        .run_system_once(crate::highlights::draw_range_highlights)
        .unwrap();
    let layout = layout(&app, entity);
    assert_line_0_wraps(&layout);
    let rows_of_line_0: Vec<_> = layout
        .lines
        .iter()
        .filter(|r| r.buffer_row.0 == 0)
        .map(|r| r.display_row)
        .collect();
    let banded: Vec<_> = app
        .world()
        .get::<RowDecorations>(entity)
        .unwrap()
        .rects(RowPlacement::Under, RowLayer::DocumentHighlights)
        .iter()
        .map(|r| r.display_row)
        .collect();
    assert_eq!(banded, rows_of_line_0);
}

/// Review of #78: each display row of a wrapped line ends at its own text,
/// not at the source line's end.
#[test]
fn the_pointer_is_past_each_wrapped_rows_own_text() {
    let mut app = app();
    let editor = spawn_wrapped_editor(&mut app, "aaaa bbbb cccc\nx");
    let layout = layout(&app, editor);
    let rows: Vec<_> = layout
        .lines
        .iter()
        .filter(|r| r.buffer_row.0 == 0)
        .collect();
    assert_eq!(
        rows.len(),
        2,
        "line 0 wraps once: {:?}",
        rows.iter().map(|r| &r.text).collect::<Vec<_>>()
    );
    let mid = |r: &bevy_instanced_text::LayoutRow| r.y_top + LINE_H / 2.0;
    let past = |x: f32, y: f32| crate::text_view::is_past_text(&layout, Vec2::new(x, y), 0.0, 0.0);
    assert!(!past(CELL_W * 3.5, mid(rows[0])), "on the first row's `a`");
    assert!(past(CELL_W * 12.0, mid(rows[0])), "right of the first row");
    let continuation = rows[1];
    let end = continuation.x_offset + CELL_W * continuation.text.trim_end().len() as f32;
    assert!(
        !past(end - CELL_W * 0.5, mid(continuation)),
        "on `cccc`'s last c"
    );
    assert!(
        past(end + CELL_W * 2.0, mid(continuation)),
        "right of `cccc`"
    );
}

/// Past a row's text, or below the last row, nothing is under the pointer
/// (hover used to answer for the line's last char there).
#[test]
fn the_pointer_is_past_the_text_right_of_a_row_or_below_the_last() {
    let mut app = app();
    let editor = spawn_wrapped_editor(&mut app, "ab\ncd");
    let layout = layout(&app, editor);
    let row = |line: u32| {
        layout
            .lines
            .iter()
            .find(|r| r.buffer_row.0 == line)
            .unwrap()
            .y_top
            + LINE_H / 2.0
    };
    let past = |x: f32, y: f32| crate::text_view::is_past_text(&layout, Vec2::new(x, y), 0.0, 0.0);
    assert!(!past(CELL_W * 0.5, row(0)), "on `a`");
    assert!(!past(CELL_W * 1.5, row(1)), "on `d`");
    assert!(past(CELL_W * 6.0, row(0)), "right of `ab`");
    assert!(past(CELL_W * 0.5, row(1) + LINE_H * 3.0), "below the text");
    // Scrolled right, the same point is further along the row.
    assert!(!crate::text_view::is_past_text(
        &layout,
        Vec2::new(CELL_W * 6.0, row(0)),
        CELL_W * 5.0,
        0.0
    ));
}
