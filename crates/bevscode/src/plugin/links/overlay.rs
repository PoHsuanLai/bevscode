//! Scans the visible window for URLs: the hit-test ranges the input
//! observers read ([`LinkRanges`]) and the hovered link's underline, a span
//! in the editor's [`DecorationLayer::Links`] layer.

use bevy::prelude::*;
use bevy_instanced_text::{visible_buffer_range, HiddenLines, TextWrap};

use crate::display_map::{
    set_layer_spans, DecorationLayer, DecorationSpan, LineDecorations, SpanStyle,
};
use crate::settings::*;
use crate::types::*;

use super::detection::find_urls;
use super::{HoveredLink, LinkRange, LinkRanges};

/// Scan the visible window for URLs.
///
/// Two visual states, after Monaco's:
/// - **Hover, no Ctrl/Cmd**: a dim underline under the hovered link.
/// - **Hover + Ctrl/Cmd**: a full-colour underline (the clickable state).
///
/// `LinkRanges` is filled regardless of hover so the hover and click
/// observers have hit-test data.
///
/// It runs in `DecorationSystems`, after UI layout (so the scroll position
/// and node size are this frame's) but before `RenderingSet` measures the
/// font: after a font change the window is a frame stale, the same as the
/// syntax highlighter's, and the cell-width change reruns it next frame.
#[derive(bevy::ecs::query::QueryData)]
#[query_data(mutable)]
pub(crate) struct LinkOverlayRow {
    rv: EditorRenderView,
    hidden: Option<&'static HiddenLines>,
    bounds: Option<&'static TextWrap>,
    colors: crate::settings::EditorColors,
    misc: &'static Misc,
    hovered: &'static HoveredLink,
    decorations: &'static mut LineDecorations,
    link_ranges: &'static mut LinkRanges,
    inputs: LinkScanInputs,
}

/// Change ticks of what the link scan reads, so it runs only when one moved.
#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct LinkScanInputs {
    text: Ref<'static, crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>,
    scroll: Ref<'static, bevy::ui::ScrollPosition>,
    computed: Ref<'static, bevy::ui::ComputedNode>,
    hidden: Option<Ref<'static, HiddenLines>>,
    decorations: Ref<'static, crate::settings::EditorDecorationColors>,
    misc: Ref<'static, Misc>,
    hovered: Ref<'static, HoveredLink>,
    cell: Option<Ref<'static, bevy_instanced_text::MonoCellWidth>>,
    font: Option<Ref<'static, bevy::text::TextFont>>,
    line_height: Option<Ref<'static, bevy::text::LineHeight>>,
    wrap: Option<Ref<'static, TextWrap>>,
    folds: Option<Ref<'static, crate::types::FoldState>>,
}

impl LinkScanInputsItem<'_, '_> {
    fn changed(&self) -> bool {
        self.text.is_changed()
            || self.scroll.is_changed()
            || self.computed.is_changed()
            || self.hidden.as_ref().is_some_and(Ref::is_changed)
            || self.decorations.is_changed()
            || self.misc.is_changed()
            || self.hovered.is_changed()
            || self.cell.as_ref().is_some_and(Ref::is_changed)
            || self.font.as_ref().is_some_and(Ref::is_changed)
            || self.line_height.as_ref().is_some_and(Ref::is_changed)
            || self.wrap.as_ref().is_some_and(Ref::is_changed)
            || self.folds.as_ref().is_some_and(Ref::is_changed)
    }
}

pub(crate) fn update_link_overlays(
    mut editor_query: Query<LinkOverlayRow, With<CodeEditor>>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut last_ctrl: Local<bool>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    let ctrl_held = keyboard.pressed(KeyCode::ControlLeft)
        || keyboard.pressed(KeyCode::ControlRight)
        || keyboard.pressed(KeyCode::SuperLeft)
        || keyboard.pressed(KeyCode::SuperRight);

    // Ctrl/Cmd switches the hovered link's underline from dim to full colour.
    let ctrl_changed = std::mem::replace(&mut *last_ctrl, ctrl_held) != ctrl_held;

    for mut row in editor_query.iter_mut() {
        // Rescanning the visible lines every frame is the cost; the writes
        // below already compare first.
        if !ctrl_changed && !row.inputs.changed() {
            continue;
        }
        if !row.misc.links {
            set_layer_spans(&mut row.decorations, DecorationLayer::Links, Vec::new());
            if !row.link_ranges.0.is_empty() {
                row.link_ranges.0.clear();
            }
            continue;
        }

        let m = row.rv.metrics();
        let link_color = row.colors.palette().link;
        let underline = if ctrl_held {
            link_color
        } else {
            with_alpha(link_color, 0.45)
        };
        let hovered = row.hovered.0;
        let wrap_cfg = row.bounds.copied().unwrap_or_default();
        let visible = visible_buffer_range(
            &**row.rv.buffer,
            bevy_instanced_text::ViewportScroll {
                scroll_y: row.rv.scroll.y,
                viewport_height: m.viewport_height,
                text_area_top: m.text_area_top,
                line_height: m.line_height,
                char_width: m.char_width,
            },
            wrap_cfg,
            row.hidden,
        );

        let mut spans: Vec<DecorationSpan> = Vec::new();
        let mut new_ranges: Vec<LinkRange> = Vec::new();
        for buffer_line in visible.start..visible.end {
            let line = row.rv.buffer.line(buffer_line);
            let line_text = line.to_string();
            for (start_char, end_char) in find_urls(&line_text) {
                let url: String = line_text
                    .chars()
                    .skip(start_char)
                    .take(end_char - start_char)
                    .collect();
                if hovered == Some(new_ranges.len()) {
                    let start = line.slice(..start_char).len_bytes();
                    let end = line.slice(..end_char).len_bytes();
                    spans.push(DecorationSpan {
                        line: buffer_line as u32,
                        bytes: start..end,
                        style: SpanStyle {
                            link: Some(url.as_str().into()),
                            ..SpanStyle::underline(underline)
                        },
                    });
                }
                new_ranges.push(LinkRange {
                    buffer_line,
                    start_char,
                    end_char,
                    url,
                });
            }
        }

        set_layer_spans(&mut row.decorations, DecorationLayer::Links, spans);
        if !range_lists_equal(&row.link_ranges.0, &new_ranges) {
            row.link_ranges.0 = new_ranges;
        }
    }
}

fn with_alpha(c: Color, a: f32) -> Color {
    let s = c.to_srgba();
    Color::srgba(s.red, s.green, s.blue, a)
}

fn range_lists_equal(a: &[LinkRange], b: &[LinkRange]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.buffer_line == y.buffer_line
                && x.start_char == y.start_char
                && x.end_char == y.end_char
                && x.url == y.url
        })
}
