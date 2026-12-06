//! Gutter line-number rendering via a child `TextView` entity.
//!
//! Each `CodeEditor` gets a [`GutterContainer`] child Node sized to the
//! computed `gutter_width`, spanning the editor's height, and the
//! line-number `TextView` plus every decoration child (icons, bars,
//! chevrons) live underneath that container. Taffy clips the container so
//! children can never spill into the code area.
//!
//! Vertical alignment: everything is placed from the editor's
//! [`VisibleLines`](crate::display_map::VisibleLines), whose rows are in px
//! from the editor's top edge, which is the container's too. The number
//! text has one row per visible row, so wrapped and folded lines line up.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy::text::{Justify, TextLayout};
use bevy::ui::ScrollPosition;
use bevy_instanced_text::{
    BufferLine, FormattedSpan, HiddenLines, InstancedText, LineStyles, MonoFontFaces, TextStyle,
};
use bevy_instanced_text_editor::RopeBuffer;

use crate::settings::*;
use crate::types::*;

type SetupGutterEditorsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static TextFont,
        &'static MonoFontFaces,
        crate::settings::EditorColors,
        &'static bevy::text::LineHeight,
        Option<&'static bevy::camera::visibility::RenderLayers>,
    ),
    With<CodeEditor>,
>;

type SyncGutterEditorQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, SelectionState>,
        &'static InstancedText<RopeBuffer>,
        &'static ScrollPosition,
        &'static GutterConfig,
        Ref<'static, crate::display_map::VisibleLines>,
        crate::settings::EditorColors,
        Ref<'static, EditorUi>,
        Ref<'static, crate::settings::RenderSettings>,
    ),
    (With<CodeEditor>, Without<GutterTextView>),
>;

type SyncGutterTextQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GutterTextView,
        &'static mut InstancedText<String>,
        &'static mut ScrollPosition,
        &'static LineStyles,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut bevy_instanced_text::TextColor,
    ),
    Without<CodeEditor>,
>;

/// Spawn a [`GutterContainer`] (and its child `GutterTextView`) for
/// each new `CodeEditor`. Idempotent — re-running on an editor that
/// already has a container is a no-op.
pub(crate) fn setup_gutter_text_view(
    mut commands: Commands,
    editors: SetupGutterEditorsQuery,
    existing_containers: Query<&GutterContainer>,
) {
    for (editor_entity, font, faces, theme, line_height, render_layers) in editors.iter() {
        let theme = theme.palette();
        if existing_containers
            .iter()
            .any(|g| g.editor == editor_entity)
        {
            continue;
        }

        let mut container_cmds = commands.spawn((
            GutterContainer {
                editor: editor_entity,
            },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            bevy::picking::Pickable::IGNORE,
            Name::new("GutterContainer"),
        ));
        if let Some(layers) = render_layers {
            container_cmds.insert(layers.clone());
        }
        let container_id = container_cmds.id();
        commands.entity(editor_entity).add_child(container_id);

        let mut gutter_cmds = commands.spawn((
            GutterTextView {
                editor: editor_entity,
            },
            InstancedText::<String>::default(),
            // Optional upstream; `sync_gutter_text_view` replaces both.
            LineStyles::default(),
            HiddenLines::default(),
            font.clone(),
            faces.clone(),
            *line_height,
            TextLayout::no_wrap().with_justify(Justify::Right),
            bevy_instanced_text::TextColor(theme.line_numbers),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                overflow: Overflow::clip(),
                ..default()
            },
            bevy::picking::Pickable::IGNORE,
            Name::new("GutterTextView"),
        ));
        if let Some(layers) = render_layers {
            gutter_cmds.insert(layers.clone());
        }
        let gutter_id = gutter_cmds.id();
        commands.entity(container_id).add_child(gutter_id);
    }
}

/// Keeps each gutter `TextView` in sync with its editor: one text row per
/// row of the editor's [`VisibleLines`](crate::display_map::VisibleLines)
/// (blank for a wrapped line's later rows), offset so each lands beside its
/// editor row at the editor's current scroll.
///
/// The number text has one line height, the editor's: rows whose layout
/// overrides their height would put the numbers below them out of step
/// (the editor's layout doesn't override any today).
///
/// Runs in PostUpdate before `TextLayoutSystems`.
pub(crate) fn sync_gutter_text_view(
    mut commands: Commands,
    editor_query: SyncGutterEditorQuery,
    mut gutter_query: SyncGutterTextQuery,
) {
    use crate::settings::LineNumbers as LineNumbersMode;
    use crate::settings::RenderFinalNewline;
    for (editor_entity, sel, buffer, editor_scroll, gutter, visible, theme, ui, render) in
        editor_query.iter()
    {
        let colors_changed = theme.changed();
        let theme = theme.palette();
        let Some((
            gutter_entity,
            _,
            mut g_buffer,
            mut g_scroll,
            g_styles,
            mut g_node,
            mut g_vis,
            mut g_color,
        )) = gutter_query
            .iter_mut()
            .find(|(_, g, ..)| g.editor == editor_entity)
        else {
            continue;
        };

        let show_numbers = !matches!(ui.line_numbers, LineNumbersMode::Off);
        let target_vis = if show_numbers {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *g_vis != target_vis {
            *g_vis = target_vis;
        }
        if !show_numbers {
            continue;
        }

        // Row 0 of the gutter text sits beside the editor's first laid-out
        // row: below the gutter's top by padding, or above it by scroll.
        let offset = visible
            .rows_at(editor_scroll.y)
            .next()
            .map_or(0.0, |row| row.y);
        let (top, scroll) = if offset >= 0.0 {
            (offset, 0.0)
        } else {
            (0.0, -offset)
        };
        let target_top = Val::Px(top);
        if g_node.padding.top != target_top {
            g_node.padding.top = target_top;
        }
        if (g_scroll.y - scroll).abs() > 1e-4 {
            g_scroll.y = scroll;
        }
        let target_left = Val::Px(gutter.numbers.left);
        if g_node.padding.left != target_left {
            g_node.padding.left = target_left;
        }
        let target_right = Val::Px(gutter.gutter_width - gutter.numbers.right());
        if g_node.padding.right != target_right {
            g_node.padding.right = target_right;
        }
        if g_color.0 != theme.line_numbers {
            g_color.0 = theme.line_numbers;
        }

        // A gutter spawned after the rows were published starts empty.
        let fresh = g_buffer.is_added() || (g_buffer.is_empty() && !visible.lines.is_empty());
        if !fresh
            && !visible.is_changed()
            && !ui.is_changed()
            && !render.is_changed()
            && !colors_changed
            && !sel.is_changed()
        {
            continue;
        }

        // `RenderFinalNewline::Off` leaves the empty line after a final
        // newline unnumbered.
        let line_count = buffer.len_lines();
        let unnumbered_last = line_count > 1
            && matches!(render.render_final_newline, RenderFinalNewline::Off)
            && bevy_instanced_text::TextContent::line(&**buffer, line_count - 1)
                .trim()
                .is_empty();
        let caret_line = |offset: usize| buffer.char_to_line(offset.min(buffer.len_chars()));
        let primary_line = caret_line(sel.selections.primary().head_offset().0);
        let caret_lines: HashSet<usize> = sel
            .selections
            .iter()
            .map(|s| caret_line(s.head_offset().0))
            .collect();

        let mut text = String::new();
        let mut by_line: bevy::platform::collections::HashMap<BufferLine, Vec<FormattedSpan>> =
            Default::default();
        for (row, line) in visible.lines.iter().enumerate() {
            if row > 0 {
                text.push('\n');
            }
            let i = line.buffer_line as usize;
            if line.continuation || (unnumbered_last && i == line_count - 1) {
                continue;
            }
            let label = match ui.line_numbers {
                LineNumbersMode::Relative if i != primary_line => {
                    i.abs_diff(primary_line).to_string()
                }
                LineNumbersMode::Interval if !(i + 1).is_multiple_of(10) && i != primary_line => {
                    String::new()
                }
                _ => (i + 1).to_string(),
            };
            if caret_lines.contains(&i) && !label.is_empty() {
                by_line.insert(
                    BufferLine(row as u32),
                    vec![FormattedSpan::new(
                        label.clone(),
                        TextStyle::fg(theme.line_numbers_active),
                    )],
                );
            }
            text.push_str(&label);
        }
        if **g_buffer != text {
            **g_buffer = text;
        }
        if *g_styles.by_line != by_line {
            commands
                .entity(gutter_entity)
                .insert(LineStyles::new(by_line));
        }
    }
}

/// Mirror the editor's [`bevy::text::LineHeight`] / [`TextFont`] onto
/// the [`GutterTextView`]. Without this, the gutter inherits the
/// renderer's default `LineHeight` and digits drift relative to
/// chevrons / decorations — those decoration systems read the
/// editor's `LineHeight` directly, so a mismatch causes a per-row
/// stride divergence that compounds with line number.
pub(crate) fn sync_gutter_text_font(
    editors: Query<(&TextFont, &bevy::text::LineHeight), With<CodeEditor>>,
    mut gutter: Query<
        (&GutterTextView, &mut TextFont, &mut bevy::text::LineHeight),
        Without<CodeEditor>,
    >,
) {
    for (view, mut g_font, mut g_lh) in gutter.iter_mut() {
        let Ok((font, lh)) = editors.get(view.editor) else {
            continue;
        };
        if g_font.font_size != font.font_size || g_font.font != font.font {
            *g_font = font.clone();
        }
        if *g_lh != *lh {
            *g_lh = *lh;
        }
    }
}

/// Track the [`GutterContainer`]'s `Node::width` to the resolved
/// `GutterConfig::gutter_width` for its editor. The container spans the
/// editor's full height (top and bottom 0): rows come from `VisibleLines`
/// in px from the editor's top, padding included. Runs each frame in
/// PostUpdate before line-number layout.
pub(crate) fn sync_gutter_container(
    editors: Query<&GutterConfig, With<CodeEditor>>,
    mut containers: Query<(&GutterContainer, &mut Node)>,
) {
    for (container, mut node) in containers.iter_mut() {
        let Ok(gutter) = editors.get(container.editor) else {
            continue;
        };
        let target_w = Val::Px(gutter.gutter_width);
        if node.width != target_w {
            node.width = target_w;
        }
    }
}

#[cfg(test)]
mod tests {
    //! Regression tests for the gutter / editor `LineHeight` mirror.
    //!
    //! Without the mirror, the `GutterTextView` falls back to the
    //! renderer's default `LineHeight` (typically
    //! `RelativeToFont(1.2)`), while the chevrons / decorations read
    //! the editor's `LineHeight` directly. The two diverge per-row,
    //! producing a compounding offset that looks like ~2 line-heights
    //! of drift around buffer line 13 for 14 px fonts.
    use super::*;
    use bevy::text::LineHeight;

    fn spawn_minimal_editor(app: &mut App, line_height: LineHeight) -> Entity {
        // Spawn only the Components `setup_gutter_text_view` reads —
        // the test does not exercise the full editor cascade.
        app.world_mut()
            .spawn((
                CodeEditor,
                TextFont::from_font_size(14.0),
                MonoFontFaces::default(),
                line_height,
            ))
            .id()
    }

    fn find_gutter_view(app: &mut App, editor: Entity) -> Entity {
        let mut q = app.world_mut().query::<(Entity, &GutterTextView)>();
        q.iter(app.world())
            .find(|(_, gv)| gv.editor == editor)
            .map(|(e, _)| e)
            .expect("GutterTextView spawned")
    }

    #[test]
    fn setup_clones_editor_line_height_onto_gutter_view() {
        let mut app = App::new();
        app.add_systems(Update, setup_gutter_text_view);

        let editor = spawn_minimal_editor(&mut app, LineHeight::Px(21.0));
        app.update();

        let view = find_gutter_view(&mut app, editor);
        let lh = *app
            .world()
            .entity(view)
            .get::<LineHeight>()
            .expect("GutterTextView should carry LineHeight cloned from the editor");
        assert_eq!(
            lh,
            LineHeight::Px(21.0),
            "GutterTextView LineHeight must match editor (21.0); got {lh:?}",
        );
    }

    #[test]
    fn sync_propagates_editor_line_height_changes() {
        let mut app = App::new();
        app.add_systems(
            Update,
            (setup_gutter_text_view, sync_gutter_text_font).chain(),
        );

        let editor = spawn_minimal_editor(&mut app, LineHeight::Px(21.0));
        app.update();

        // Host mutates the editor's LineHeight after spawn — common
        // pattern when settings change at runtime.
        let mut e = app.world_mut().entity_mut(editor);
        *e.get_mut::<LineHeight>().unwrap() = LineHeight::Px(28.0);
        app.update();

        let view = find_gutter_view(&mut app, editor);
        let lh = *app.world().entity(view).get::<LineHeight>().unwrap();
        assert_eq!(
            lh,
            LineHeight::Px(28.0),
            "sync_gutter_text_font should propagate editor LineHeight changes",
        );
    }
}
