//! Links: the URL scanner, one provider of an editor's [`LinkRanges`] (on
//! while `Misc::links`), and the view underlining the hovered one, a span in
//! the editor's [`DecorationLayer::Links`] layer, whoever filled them.

use bevy::prelude::*;
use bevy_instanced_text::{visible_buffer_range, HiddenLines, TextWrap};

use crate::display_map::{
    set_layer_spans, DecorationLayer, DecorationSpan, LineDecorations, SpanStyle,
};
use crate::settings::*;
use crate::types::*;

use super::detection::find_urls;
use super::{HoveredLink, LinkRange, LinkRanges};

/// The URL scanner's view of an editor: fill [`LinkRanges`] with the URLs
/// in the visible window while `Misc::links` is on.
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
    entity: Entity,
    misc: &'static Misc,
    link_ranges: &'static mut LinkRanges,
    scanned: Option<&'static ScannedUrls>,
    inputs: LinkScanInputs,
}

/// Change ticks of what the link scan reads, so it runs only when one moved.
#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct LinkScanInputs {
    text: Ref<'static, crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>,
    scroll: Ref<'static, bevy::ui::ScrollPosition>,
    computed: Ref<'static, bevy::ui::ComputedNode>,
    hidden: Option<Ref<'static, HiddenLines>>,
    misc: Ref<'static, Misc>,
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
            || self.misc.is_changed()
            || self.cell.as_ref().is_some_and(Ref::is_changed)
            || self.font.as_ref().is_some_and(Ref::is_changed)
            || self.line_height.as_ref().is_some_and(Ref::is_changed)
            || self.wrap.as_ref().is_some_and(Ref::is_changed)
            || self.folds.as_ref().is_some_and(Ref::is_changed)
    }
}

/// On an editor whose [`LinkRanges`] the scanner wrote, with what it wrote:
/// turning the scanner off clears the ranges only while they're still its.
#[derive(Component)]
pub(crate) struct ScannedUrls(Vec<LinkRange>);

pub(crate) fn scan_visible_urls(
    mut editor_query: Query<LinkOverlayRow, With<CodeEditor>>,
    mut commands: Commands,
) {
    for mut row in editor_query.iter_mut() {
        // Rescanning the visible lines is the cost; the write below
        // compares first.
        if !row.inputs.changed() {
            continue;
        }
        if !row.misc.links {
            // Turned off: drop what the scanner found, and leave the ranges
            // to whoever else fills them.
            if let Some(scanned) = row.scanned {
                if range_lists_equal(&row.link_ranges.0, &scanned.0) {
                    row.link_ranges.0.clear();
                }
                commands.entity(row.entity).remove::<ScannedUrls>();
            }
            continue;
        }

        let m = row.rv.metrics();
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

        let mut new_ranges: Vec<LinkRange> = Vec::new();
        for buffer_line in visible.start..visible.end {
            let line_text = row.rv.buffer.line(buffer_line).to_string();
            for (start_char, end_char) in find_urls(&line_text) {
                let url: String = line_text
                    .chars()
                    .skip(start_char)
                    .take(end_char - start_char)
                    .collect();
                new_ranges.push(LinkRange {
                    buffer_line,
                    start_char,
                    end_char,
                    url,
                });
            }
        }
        if !range_lists_equal(&row.link_ranges.0, &new_ranges) {
            row.link_ranges.0 = new_ranges.clone();
        }
        if row
            .scanned
            .is_none_or(|s| !range_lists_equal(&s.0, &new_ranges))
        {
            commands.entity(row.entity).insert(ScannedUrls(new_ranges));
        }
    }
}

/// What the hovered-link underline reads.
#[derive(bevy::ecs::query::QueryData)]
#[query_data(mutable)]
pub(crate) struct HoveredLinkRow {
    text: Ref<'static, crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>>,
    colors: crate::settings::EditorColors,
    decorations_changed: Ref<'static, crate::settings::EditorDecorationColors>,
    ranges: Ref<'static, LinkRanges>,
    hovered: Ref<'static, HoveredLink>,
    decorations: &'static mut LineDecorations,
}

/// Underline the hovered link of an editor's [`LinkRanges`], whoever
/// filled them. Two states, after Monaco's:
/// - **Hover, no Ctrl/Cmd**: a dim underline.
/// - **Hover + Ctrl/Cmd**: a full-colour underline (the clickable state).
pub(crate) fn underline_hovered_link(
    mut editors: Query<HoveredLinkRow, With<CodeEditor>>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut last_ctrl: Local<bool>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    let ctrl_held = keyboard.pressed(KeyCode::ControlLeft)
        || keyboard.pressed(KeyCode::ControlRight)
        || keyboard.pressed(KeyCode::SuperLeft)
        || keyboard.pressed(KeyCode::SuperRight);
    let ctrl_changed = std::mem::replace(&mut *last_ctrl, ctrl_held) != ctrl_held;

    for mut row in &mut editors {
        if !ctrl_changed
            && !row.ranges.is_changed()
            && !row.hovered.is_changed()
            && !row.text.is_changed()
            && !row.decorations_changed.is_changed()
        {
            continue;
        }
        let link_color = row.colors.palette().link;
        let underline = if ctrl_held {
            link_color
        } else {
            with_alpha(link_color, 0.45)
        };
        let rope = row.text.rope();
        let spans: Vec<DecorationSpan> = row
            .hovered
            .0
            .and_then(|i| row.ranges.0.get(i))
            .filter(|link| link.buffer_line < rope.len_lines())
            .map(|link| {
                let line = rope.line(link.buffer_line);
                let end_char = link.end_char.min(line.len_chars());
                let start_char = link.start_char.min(end_char);
                DecorationSpan {
                    line: link.buffer_line as u32,
                    bytes: line.char_to_byte(start_char)..line.char_to_byte(end_char),
                    style: SpanStyle {
                        link: Some(link.url.as_str().into()),
                        ..SpanStyle::underline(underline)
                    },
                }
            })
            .into_iter()
            .collect();
        set_layer_spans(&mut row.decorations, DecorationLayer::Links, spans);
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn turning_the_scanner_off_clears_what_it_found() {
        let mut app = App::new();
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                crate::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                    bevy_instanced_text_editor::RopeBuffer::new("see https://example.com\n"),
                ),
                bevy::ui::ComputedNode {
                    size: Vec2::new(400.0, 400.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
            ))
            .id();
        app.world_mut().run_system_once(scan_visible_urls).unwrap();
        assert_eq!(app.world().get::<LinkRanges>(editor).unwrap().0.len(), 1);
        app.world_mut().get_mut::<Misc>(editor).unwrap().links = false;
        app.world_mut().run_system_once(scan_visible_urls).unwrap();
        assert!(app.world().get::<LinkRanges>(editor).unwrap().0.is_empty());
    }

    #[test]
    fn links_a_host_replaced_survive_turning_the_scanner_off() {
        let mut app = App::new();
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                crate::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                    bevy_instanced_text_editor::RopeBuffer::new("see https://example.com\n"),
                ),
                bevy::ui::ComputedNode {
                    size: Vec2::new(400.0, 400.0),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
            ))
            .id();
        app.world_mut().run_system_once(scan_visible_urls).unwrap();
        let host = vec![LinkRange {
            buffer_line: 0,
            start_char: 0,
            end_char: 3,
            url: "docs://see".into(),
        }];
        app.world_mut().get_mut::<LinkRanges>(editor).unwrap().0 = host;
        app.world_mut().get_mut::<Misc>(editor).unwrap().links = false;
        app.world_mut().run_system_once(scan_visible_urls).unwrap();
        assert_eq!(app.world().get::<LinkRanges>(editor).unwrap().0.len(), 1);
    }

    #[test]
    fn a_hosts_links_are_kept_and_underlined_with_the_scanner_off() {
        let mut app = App::new();
        let host = LinkRanges(vec![LinkRange {
            buffer_line: 1,
            start_char: 2,
            end_char: 5,
            url: "docs://item".into(),
        }]);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                crate::text_view::InstancedText::<bevy_instanced_text_editor::RopeBuffer>::new(
                    bevy_instanced_text_editor::RopeBuffer::new("first\nsé item\n"),
                ),
                Misc {
                    links: false,
                    ..default()
                },
                host.clone(),
                HoveredLink(Some(0)),
            ))
            .id();
        app.world_mut().run_system_once(scan_visible_urls).unwrap();
        app.world_mut()
            .run_system_once(underline_hovered_link)
            .unwrap();
        let ranges = app.world().get::<LinkRanges>(editor).unwrap();
        assert_eq!(ranges.0.len(), 1, "the scanner left them alone");
        let decorations = app.world().get::<LineDecorations>(editor).unwrap();
        let spans = decorations.spans(DecorationLayer::Links);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].line, 1);
        // Chars 2..5 of `sé item` (`é` is two bytes) are bytes 3..6.
        assert_eq!(spans[0].bytes, 3..6);
    }
}
