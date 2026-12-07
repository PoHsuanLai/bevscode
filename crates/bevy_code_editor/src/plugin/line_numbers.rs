//! The [`LineNumbers`](crate::gutter::LineNumbers) part: its own entity is
//! an instanced-text view with one row per row of its editor's
//! [`VisibleLines`](crate::display_map::VisibleLines) (blank where a wrapped
//! line continues), offset so each lands beside its editor row, with the
//! editor's font and line height.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy_instanced_text::{BufferLine, FormattedSpan, InstancedText, LineStyles, TextStyle};
use bevy_instanced_text_editor::RopeBuffer;

use crate::gutter::{EditorPartOf, LineNumbers, LineNumbersMode};
use crate::types::{CodeEditor, SelectionState};

type NumberEditors<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, SelectionState>,
        &'static InstancedText<RopeBuffer>,
        &'static ScrollPosition,
        Ref<'static, crate::display_map::VisibleLines>,
        crate::settings::EditorColors,
        Ref<'static, crate::settings::RenderSettings>,
        &'static TextFont,
        &'static bevy::text::LineHeight,
        Option<&'static bevy_instanced_text::MonoFontFaces>,
    ),
    With<CodeEditor>,
>;

type NumberViews<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LineNumbers>,
        &'static EditorPartOf,
        &'static mut InstancedText<String>,
        &'static mut ScrollPosition,
        &'static LineStyles,
        &'static mut Node,
        &'static mut bevy_instanced_text::TextColor,
        Option<&'static mut TextFont>,
        Option<&'static mut bevy::text::LineHeight>,
        Option<&'static bevy_instanced_text::MonoFontFaces>,
    ),
    Without<CodeEditor>,
>;

/// Keep each [`LineNumbers`] view in step with its editor.
///
/// The number text has one line height, the editor's: rows whose layout
/// overrides their height would put the numbers below them out of step
/// (the editor's layout doesn't override any).
///
/// Runs in PostUpdate before `TextLayoutSystems`.
pub(crate) fn sync_line_numbers(
    mut commands: Commands,
    editors: NumberEditors,
    mut views: NumberViews,
) {
    use crate::settings::RenderFinalNewline;
    for (
        view,
        config,
        part_of,
        mut text,
        mut view_scroll,
        styles,
        mut node,
        mut color,
        font,
        line_height,
        faces,
    ) in &mut views
    {
        let Ok((
            sel,
            buffer,
            editor_scroll,
            visible,
            theme,
            render,
            editor_font,
            editor_line_height,
            editor_faces,
        )) = editors.get(part_of.0)
        else {
            continue;
        };

        // The editor's font, so rows have the editor's height.
        match font {
            Some(mut font) if *font != *editor_font => *font = editor_font.clone(),
            Some(_) => {}
            None => {
                commands.entity(view).insert(editor_font.clone());
            }
        }
        match line_height {
            Some(mut lh) if *lh != *editor_line_height => *lh = *editor_line_height,
            Some(_) => {}
            None => {
                commands.entity(view).insert(*editor_line_height);
            }
        }
        if let Some(editor_faces) = editor_faces {
            if faces != Some(editor_faces) {
                commands.entity(view).insert(editor_faces.clone());
            }
        }

        // Row 0 of the number text sits beside the editor's first laid-out
        // row: below the view's top by padding, or above it by scroll.
        let offset = visible
            .rows_at(editor_scroll.y)
            .next()
            .map_or(0.0, |row| row.y);
        let (top, scroll) = if offset >= 0.0 {
            (offset, 0.0)
        } else {
            (0.0, -offset)
        };
        let top = Val::Px(top);
        if node.padding.top != top {
            node.padding.top = top;
        }
        if (view_scroll.y - scroll).abs() > 1e-4 {
            view_scroll.y = scroll;
        }

        let colors_changed = theme.changed();
        let palette = theme.palette();
        if color.0 != palette.line_numbers {
            color.0 = palette.line_numbers;
        }

        // A view spawned after the rows were published starts empty.
        let fresh = text.is_added() || (text.is_empty() && !visible.lines.is_empty());
        if !fresh
            && !visible.is_changed()
            && !config.is_changed()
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

        let mut next = String::new();
        let mut by_line: bevy::platform::collections::HashMap<BufferLine, Vec<FormattedSpan>> =
            Default::default();
        for (row, line) in visible.lines.iter().enumerate() {
            if row > 0 {
                next.push('\n');
            }
            let i = line.buffer_line as usize;
            if line.continuation || (unnumbered_last && i == line_count - 1) {
                continue;
            }
            let label = match config.mode {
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
                        TextStyle::fg(palette.line_numbers_active),
                    )],
                );
            }
            next.push_str(&label);
        }
        if **text != next {
            **text = next;
        }
        if *styles.by_line != by_line {
            commands.entity(view).insert(LineStyles::new(by_line));
        }
    }
}
