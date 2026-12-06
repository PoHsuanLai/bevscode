//! [`VisibleLines`]: the rows an editor has laid out, published for the
//! parts drawn beside its text (line numbers, fold toggles, glyph margin,
//! change bars). Each row carries its buffer line, where it is, whether it
//! continues a wrapped line, and whether a fold starts there, so a part
//! stays aligned through wrapping, folding and scrolling without reading
//! the editor's layout.

use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy_instanced_text::DisplayLayout;

use crate::types::{CodeEditor, FoldState};

/// One laid-out row.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct VisibleLine {
    /// The buffer line the row shows.
    pub buffer_line: u32,
    /// Top edge in px from the editor node's top edge, at
    /// [`VisibleLines::scroll_y`].
    pub y: f32,
    /// Row height in px.
    pub height: f32,
    /// A later row of a wrapped line (no line number or markers).
    pub continuation: bool,
    /// A fold region starts on this line.
    pub foldable: bool,
    /// That region is folded.
    pub folded: bool,
}

/// The rows an editor has laid out, top to bottom. Includes a few rows
/// above and below the node (the layout's overscan), so a part can follow
/// a scroll that happened after the layout without a gap: see
/// [`VisibleLines::rows_at`].
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct VisibleLines {
    /// The editor's vertical scroll the rows were laid out at.
    pub scroll_y: f32,
    pub lines: Vec<VisibleLine>,
}

impl VisibleLines {
    /// The rows with `y` moved to vertical scroll `scroll_y` (the editor's
    /// current `ScrollPosition`), which may be newer than the layout.
    pub fn rows_at(&self, scroll_y: f32) -> impl Iterator<Item = VisibleLine> + '_ {
        let dy = self.scroll_y - scroll_y;
        self.lines.iter().map(move |line| VisibleLine {
            y: line.y + dy,
            ..*line
        })
    }

    /// The first row of `buffer_line`, at scroll `scroll_y`.
    pub fn first_row_of(&self, buffer_line: u32, scroll_y: f32) -> Option<VisibleLine> {
        self.rows_at(scroll_y)
            .find(|row| row.buffer_line == buffer_line && !row.continuation)
    }

    /// The buffer line of the row at `y` (px from the editor node's top),
    /// at scroll `scroll_y`.
    pub fn line_at_y(&self, y: f32, scroll_y: f32) -> Option<u32> {
        self.rows_at(scroll_y)
            .find(|row| y >= row.y && y < row.y + row.height)
            .map(|row| row.buffer_line)
    }
}

type PublishQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, DisplayLayout>,
        Ref<'static, FoldState>,
        &'static ScrollPosition,
        &'static mut VisibleLines,
    ),
    With<CodeEditor>,
>;

/// Publish each editor's [`VisibleLines`] after its layout, when the layout
/// or the folds changed.
pub fn publish_visible_lines(mut editors: PublishQuery) {
    for (layout, folds, scroll, mut visible) in &mut editors {
        if !layout.is_changed() && !folds.is_changed() {
            continue;
        }
        let next = VisibleLines {
            scroll_y: scroll.y,
            lines: layout
                .lines
                .iter()
                .map(|row| {
                    let line = row.buffer_row.as_usize();
                    let foldable = !row.is_wrap_continuation && folds.is_foldable_line(line);
                    VisibleLine {
                        buffer_line: row.buffer_row.0,
                        y: row.y_top,
                        height: row.line_height.unwrap_or(layout.line_height),
                        continuation: row.is_wrap_continuation,
                        foldable,
                        folded: foldable && folds.is_folded_line(line),
                    }
                })
                .collect(),
        };
        if *visible != next {
            *visible = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(buffer_line: u32, y: f32, continuation: bool) -> VisibleLine {
        VisibleLine {
            buffer_line,
            y,
            height: 20.0,
            continuation,
            foldable: false,
            folded: false,
        }
    }

    #[test]
    fn rows_follow_a_scroll_newer_than_the_layout() {
        let visible = VisibleLines {
            scroll_y: 40.0,
            lines: vec![
                line(2, 0.0, false),
                line(2, 20.0, true),
                line(3, 40.0, false),
            ],
        };
        // Scrolled 10 px further since the layout: every row moves up 10.
        let ys: Vec<f32> = visible.rows_at(50.0).map(|r| r.y).collect();
        assert_eq!(ys, [-10.0, 10.0, 30.0]);
        assert_eq!(visible.first_row_of(3, 50.0).map(|r| r.y), Some(30.0));
        assert_eq!(visible.line_at_y(15.0, 50.0), Some(2));
        assert_eq!(visible.line_at_y(35.0, 50.0), Some(3));
        assert_eq!(visible.line_at_y(55.0, 50.0), None);
    }
}
