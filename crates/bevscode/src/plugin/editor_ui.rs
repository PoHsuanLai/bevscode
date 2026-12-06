//! Editor UI plugin for rendering editor visual elements

use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::{MonoCellWidth, TextOverlays, TextUnderlays};

use crate::settings::*;
use crate::types::{
    BracketMatchRects, CaretRects, CodeEditor, CursorLineRects, FoldHighlightRects,
    IndentGuideRects, RulerRects, SelectionRects, Separator, WhitespaceRects,
};

use super::gutter_decorations::{
    drive_chevron_rotation, setup_icon_atlas, sync_fold_chevron_icons, sync_gutter_decoration_bars,
    sync_gutter_icons, update_glyph_margin_overlays, update_line_decoration_overlays,
    GlyphMarginRects, LineDecorationRects,
};
use super::links::{update_link_overlays, LinkRects};
use super::{
    setup_gutter_text_view, sync_gutter_container, sync_gutter_text_font, sync_gutter_text_view,
    update_cursor_line_highlight, update_fold_highlights, update_indent_guides, update_rulers,
    update_selection_highlight, update_whitespace_markers,
};
use bevy_instanced_text::GlyphAtlas;

type RopeText = bevy_instanced_text::InstancedText<bevy_instanced_text_editor::RopeBuffer>;

type IndentationDetectQuery<'w, 's> = Query<
    'w,
    's,
    (&'static RopeText, &'static mut crate::settings::Indentation),
    (With<CodeEditor>, Without<DetectIndentationDone>),
>;

#[cfg(not(feature = "lsp"))]
type OverlayChangedFilter = (
    With<CodeEditor>,
    Or<(
        Changed<SelectionRects>,
        Changed<IndentGuideRects>,
        Changed<RulerRects>,
        Changed<FoldHighlightRects>,
        Changed<CursorLineRects>,
        Changed<CaretRects>,
        Changed<BracketMatchRects>,
        Changed<LinkRects>,
        Changed<WhitespaceRects>,
        Changed<GlyphMarginRects>,
        Changed<LineDecorationRects>,
    )>,
);

#[cfg(feature = "lsp")]
type OverlayChangedFilterLsp = (
    With<CodeEditor>,
    Or<(
        Changed<SelectionRects>,
        Changed<IndentGuideRects>,
        Changed<RulerRects>,
        Changed<FoldHighlightRects>,
        Changed<CursorLineRects>,
        Changed<CaretRects>,
        Changed<BracketMatchRects>,
        Changed<LinkRects>,
        Changed<WhitespaceRects>,
        Changed<GlyphMarginRects>,
        Changed<LineDecorationRects>,
        Changed<super::diagnostic_underlines::DiagnosticUnderlineRects>,
        Changed<super::diagnostic_underlines::DocumentHighlightRects>,
    )>,
);

type ThemedEditorQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static EditorTheme), (With<CodeEditor>, Changed<EditorTheme>)>;

type GutterLayoutQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut GutterConfig,
        &'static MonoCellWidth,
        &'static TextFont,
        &'static bevy::text::LineHeight,
        &'static EditorUi,
        &'static crate::settings::Folding,
        &'static RopeText,
    ),
    With<CodeEditor>,
>;

type EditorPaddingQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static GutterConfig,
        &'static crate::settings::Padding,
    ),
    (
        With<CodeEditor>,
        Or<(Changed<GutterConfig>, Changed<crate::settings::Padding>)>,
    ),
>;

type SeparatorEditorQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GutterConfig,
        &'static EditorTheme,
        &'static EditorUi,
        Option<&'static Children>,
        Option<&'static bevy::camera::visibility::RenderLayers>,
    ),
    With<CodeEditor>,
>;

type CursorEditorQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut bevy::picking::cursor::EntityCursor,
        &'static crate::settings::Misc,
        &'static crate::types::HoveredInGutter,
        &'static crate::plugin::HoveredLink,
    ),
    With<CodeEditor>,
>;

#[derive(Default)]
/// Owns the overlay render pipeline: it wires the producer systems into
/// `RenderingSet` and runs `merge_overlay_components` after them to fold
/// every `*Rects` component into the engine's draw lists. The producer
/// systems themselves are implemented in `ui_elements` (selection, indent
/// guides, rulers, fold highlights, whitespace), `links`, and
/// `gutter_decorations`; this plugin only schedules them. Bracket systems
/// own their scheduling in `BracketPlugin`.
pub struct EditorUiPlugin;

impl Plugin for EditorUiPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<crate::types::GutterTextView>()
            .register_type::<crate::types::GutterContainer>()
            .register_type::<crate::types::LineNumbers>()
            .register_type::<crate::types::Separator>()
            .register_type::<crate::settings::GutterConfig>()
            .register_type::<crate::settings::EditorUi>();
        // The gutter icons need images: a headless app without `ImagePlugin`
        // gets the editor without them.
        let has_images = resource_exists::<Assets<Image>>;
        app.add_systems(PreStartup, setup_icon_atlas.run_if(has_images));
        app.add_systems(
            Update,
            (
                sync_gutter_icons,
                sync_gutter_decoration_bars,
                sync_fold_chevron_icons,
                drive_chevron_rotation.after(sync_fold_chevron_icons),
            )
                .after(setup_gutter_text_view)
                .run_if(has_images),
        );
        app.add_systems(Update, setup_gutter_text_view);

        app.add_systems(Update, sync_background_from_theme);

        app.add_observer(sync_indent_config_on_change);

        app.add_observer(detect_indentation_on_buffer_insert);
        app.add_observer(detect_indentation_on_first_edit);
        app.add_systems(Update, sync_entity_cursor);

        app.add_systems(
            PostUpdate,
            (
                resolve_gutter_layout,
                apply_editor_padding.after(resolve_gutter_layout),
                sync_separators.after(resolve_gutter_layout),
                sync_gutter_container.after(resolve_gutter_layout),
                sync_gutter_text_font.after(resolve_gutter_layout),
                sync_gutter_text_view.after(sync_gutter_text_font),
            )
                .before(bevy_instanced_text::TextLayoutSystems),
        );

        app.add_systems(PostUpdate, update_font_metrics.in_set(super::RenderingSet));

        app.add_systems(
            PostUpdate,
            (update_selection_highlight, update_cursor_line_highlight).in_set(super::RenderingSet),
        );

        app.add_systems(
            PostUpdate,
            (
                update_indent_guides,
                update_rulers,
                update_fold_highlights,
                update_link_overlays,
                update_whitespace_markers,
                update_glyph_margin_overlays,
                update_line_decoration_overlays,
            )
                .in_set(super::RenderingSet),
        );

        #[cfg(feature = "lsp")]
        app.add_systems(
            Update,
            super::gutter_decorations::sync_lsp_glyph_markers.in_set(super::ApplyStateSet),
        );

        #[cfg(feature = "lsp")]
        app.add_systems(
            PostUpdate,
            super::diagnostic_underlines::update_diagnostic_underlines.in_set(super::RenderingSet),
        );

        app.add_systems(
            PostUpdate,
            merge_overlay_components
                .after(super::RenderingSet)
                .before(bevy_instanced_text::TextViewRenderSystems),
        );
    }

    fn finish(&self, app: &mut App) {
        // tempera's widgets and the gutter icons are SVGs.
        if app.is_plugin_added::<bevy::image::ImagePlugin>() {
            crate::plugin::require_plugin::<bevy_resvg::plugin::SvgPlugin>(
                app,
                "EditorUiPlugin (with `ImagePlugin`)",
                "`bevscode::deps::bevy_resvg::plugin::SvgPlugin`",
            );
        }
        // The editor's `EntityCursor` only reaches the window through Bevy's
        // `CursorIconPlugin` (Feathers adds it; `DefaultPlugins` does not).
        // Optional, so a warning rather than a panic.
        let has_window = app
            .world_mut()
            .query::<&bevy::window::Window>()
            .iter(app.world())
            .next()
            .is_some();
        if has_window && !app.is_plugin_added::<bevy::picking::cursor::CursorIconPlugin>() {
            warn!(
                "bevscode: the editor's cursor icon needs `bevy::picking::cursor::CursorIconPlugin`; \
                 without it the pointer stays an arrow over the text."
            );
        }
    }
}

use bevy::ecs::query::QueryData;

#[derive(QueryData)]
struct OverlaySourcesView {
    sel: &'static SelectionRects,
    guides: &'static IndentGuideRects,
    rulers: &'static RulerRects,
    fold_hl: &'static FoldHighlightRects,
    cursor_line: &'static CursorLineRects,
    carets: &'static CaretRects,
    brackets: &'static BracketMatchRects,
    links: &'static LinkRects,
    whitespace: &'static WhitespaceRects,
    glyph_margin: &'static GlyphMarginRects,
    line_dec: &'static LineDecorationRects,
}

fn assemble_overlays(
    src: &OverlaySourcesViewItem<'_, '_>,
    underlays: &mut TextUnderlays,
    overlays: &mut TextOverlays,
) {
    underlays.0.clear();
    underlays.0.extend_from_slice(&src.guides.0);
    underlays.0.extend_from_slice(&src.rulers.0);
    underlays.0.extend_from_slice(&src.fold_hl.0);
    underlays.0.extend_from_slice(&src.sel.0);
    underlays.0.extend_from_slice(&src.line_dec.0);

    overlays.0.clear();
    overlays.0.extend_from_slice(&src.cursor_line.0);
    overlays.0.extend_from_slice(&src.carets.0);
    overlays.0.extend_from_slice(&src.brackets.0);
    overlays.0.extend_from_slice(&src.links.0);
    overlays.0.extend_from_slice(&src.whitespace.0);
    overlays.0.extend_from_slice(&src.glyph_margin.0);
}

#[cfg(not(feature = "lsp"))]
fn merge_overlay_components(
    mut query: Query<
        (OverlaySourcesView, &mut TextUnderlays, &mut TextOverlays),
        OverlayChangedFilter,
    >,
) {
    for (src, mut underlays, mut overlays) in &mut query {
        assemble_overlays(&src, &mut underlays, &mut overlays);
    }
}

#[cfg(feature = "lsp")]
fn merge_overlay_components(
    mut query: Query<
        (
            OverlaySourcesView,
            &super::diagnostic_underlines::DiagnosticUnderlineRects,
            Option<&super::diagnostic_underlines::DocumentHighlightRects>,
            &mut TextUnderlays,
            &mut TextOverlays,
        ),
        OverlayChangedFilterLsp,
    >,
) {
    for (src, diag_underlines, highlights, mut underlays, mut overlays) in &mut query {
        assemble_overlays(&src, &mut underlays, &mut overlays);
        if let Some(highlights) = highlights {
            underlays.0.extend_from_slice(&highlights.0);
        }
        overlays.0.extend_from_slice(&diag_underlines.0);
    }
}

/// Paint `EditorTheme::background` onto the editor's own UI node.
///
/// Without this the field is inert: it has one writer
/// (`ui_kit::sync_palette_into_editor_theme`) and its only other reader is
/// `copy_highlight`, which serialises it to hex for clipboard HTML. Nothing
/// put it on screen, so whatever showed behind the glyphs was the window's
/// `ClearColor` — which is not the editor's to set, and is wrong the moment an
/// editor is one pane among several rather than the whole window.
///
/// The failure was quiet in the worst way. A host switching to a light palette
/// got light *syntax* colours (those are per-glyph and did work) on the default
/// dark ground: legible by accident, and only obviously wrong once someone
/// looked. `EditorTheme`'s own docs promise
/// `(CodeEditor, EditorTheme { background: .., ..default() })` works at spawn
/// time, so this closes the gap between that promise and what rendered.
///
/// The editor entity is already a UI node — `InstancedText<T>` registers
/// `Node` as required (`bevy_instanced_text::view::plugin`) — so this adds a
/// `BackgroundColor` to a node that exists rather than introducing a surface.
/// Bevy UI draws a node's background beneath its content, so the glyphs, the
/// selection band and every overlay rect keep painting on top; no ordering
/// against `RenderingSet` is needed.
///
/// `Update` rather than a spawn-time insert: `EditorTheme` is a mutable
/// per-entity component, so a host may recolour a live editor and expect the
/// surface to follow. `Changed<EditorTheme>` is what keeps an idle frame from
/// rewriting `BackgroundColor` — which Bevy UI's extraction reads, so a
/// per-frame rewrite would mark it changed forever and defeat change detection
/// downstream.
///
/// `Changed` is the *only* guard, deliberately. An `if current == new { return }`
/// equality check alongside it reads like belt-and-braces and is dead code:
/// mutation testing showed each mechanism alone passes every test in
/// `background_tests`, and only removing *both* fails
/// `an_unchanged_theme_does_not_touch_the_node`. Two mechanisms for one
/// property means one of them is never exercised, so the redundant one is gone
/// rather than left to rot untested.
fn sync_background_from_theme(mut commands: Commands, editors: ThemedEditorQuery) {
    for (entity, theme) in editors.iter() {
        commands
            .entity(entity)
            .insert(BackgroundColor(theme.background));
    }
}

type PolicyChanged = (
    With<CodeEditor>,
    Or<(
        Changed<crate::settings::AutoEdit>,
        Changed<crate::settings::Misc>,
    )>,
);

/// Map `AutoEdit` onto the editor's typing aids, `Misc::read_only` onto
/// Bevy's `TextReadWriteMode`, which the editor's apply loop honours, and
/// `Misc::tab_focus_mode` onto `TabMovesFocus`, which leaves Tab to focus
/// navigation.
pub(crate) fn sync_editing_policy(
    mut commands: Commands,
    editors: Query<
        (
            Entity,
            Ref<crate::settings::AutoEdit>,
            Ref<crate::settings::Misc>,
        ),
        PolicyChanged,
    >,
) {
    for (entity, auto_edit, misc) in &editors {
        let mut e = commands.entity(entity);
        if auto_edit.is_changed() {
            e.insert(auto_edit.to_auto_edits());
        }
        if misc.is_changed() {
            e.insert(if misc.read_only {
                bevy::text::TextReadWriteMode::ReadOnly
            } else {
                bevy::text::TextReadWriteMode::Editable
            });
            // `Misc::tab_focus_mode` is the switch on a `CodeEditor`; a
            // `TabMovesFocus` spawned with the editor is left alone.
            if misc.tab_focus_mode {
                e.insert(bevy_instanced_text_editor::TabMovesFocus);
            } else if !misc.is_added() {
                e.remove::<bevy_instanced_text_editor::TabMovesFocus>();
            }
        }
    }
}

fn sync_indent_config_on_change(
    trigger: On<bevy::ecs::lifecycle::Insert<crate::settings::Indentation>>,
    mut editors: Query<
        (
            &crate::settings::Indentation,
            &mut bevy_instanced_text_editor::IndentConfig,
        ),
        With<CodeEditor>,
    >,
) {
    let Ok((indent, mut cfg)) = editors.get_mut(trigger.event().entity) else {
        return;
    };
    let next_tab = indent.indent_size.resolve(indent.tab_size);
    if cfg.tab_width != next_tab {
        cfg.tab_width = next_tab;
    }
    if cfg.use_spaces != indent.insert_spaces {
        cfg.use_spaces = indent.insert_spaces;
    }
    if cfg.use_tab_stops != indent.use_tab_stops {
        cfg.use_tab_stops = indent.use_tab_stops;
    }
    if cfg.sticky_tab_stops != indent.sticky_tab_stops {
        cfg.sticky_tab_stops = indent.sticky_tab_stops;
    }
    if cfg.trim_whitespace_on_delete != indent.trim_whitespace_on_delete {
        cfg.trim_whitespace_on_delete = indent.trim_whitespace_on_delete;
    }
}

#[derive(Component, Default)]
struct DetectIndentationDone;

fn detect_indentation_on_buffer_insert(
    trigger: On<
        bevy::ecs::lifecycle::Insert<
            bevy_instanced_text::InstancedText<bevy_instanced_text_editor::RopeBuffer>,
        >,
    >,
    commands: Commands,
    editors: IndentationDetectQuery,
) {
    run_detect_indentation(trigger.event().entity, commands, editors);
}

fn detect_indentation_on_first_edit(
    trigger: On<bevy_instanced_text_editor::OnEdit>,
    commands: Commands,
    editors: IndentationDetectQuery,
) {
    run_detect_indentation(trigger.event().entity, commands, editors);
}

fn run_detect_indentation(
    entity: Entity,
    mut commands: Commands,
    mut editors: IndentationDetectQuery,
) {
    let Ok((buffer, mut indent)) = editors.get_mut(entity) else {
        return;
    };
    if buffer.len_chars() == 0 {
        return;
    }
    commands.entity(entity).insert(DetectIndentationDone);
    if !indent.detect_indentation {
        return;
    }

    let mut tab_count = 0usize;
    let mut space_widths: std::collections::HashMap<u32, usize> = Default::default();
    let line_count = buffer.len_lines().min(100);
    for line_idx in 0..line_count {
        let line = buffer.line(line_idx);
        let mut spaces = 0u32;
        let mut starts_with_tab = false;
        for c in line.chars() {
            match c {
                '\t' => {
                    starts_with_tab = true;
                    break;
                }
                ' ' => spaces += 1,
                _ => break,
            }
        }
        if starts_with_tab {
            tab_count += 1;
        } else if spaces > 0 {
            *space_widths.entry(spaces).or_insert(0) += 1;
        }
    }

    let total_space_runs: usize = space_widths.values().copied().sum();
    if tab_count > total_space_runs {
        indent.insert_spaces = false;
    } else if total_space_runs > 0 {
        indent.insert_spaces = true;
        let common = [2u32, 4, 8]
            .into_iter()
            .max_by_key(|w| {
                space_widths
                    .iter()
                    .filter(|(s, _)| *s % w == 0)
                    .map(|(_, c)| *c)
                    .sum::<usize>()
            })
            .unwrap_or(4);
        indent.tab_size = common;
    }
}

/// Keep the editor's own `EntityCursor` in step with what the pointer is
/// over: an arrow over the gutter, a hand over a link while Ctrl/Cmd is held,
/// otherwise `Misc::mouse_style`. The host's `CursorIconPlugin` (or Feathers)
/// copies the hovered entity's `EntityCursor` to the window; the editor never
/// touches a window.
fn sync_entity_cursor(mut editors: CursorEditorQuery, keyboard: Option<Res<ButtonInput<KeyCode>>>) {
    use bevy::window::SystemCursorIcon;
    let ctrl_held = keyboard.is_some_and(|keyboard| {
        keyboard.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ])
    });
    for (mut cursor, misc, in_gutter, hovered_link) in editors.iter_mut() {
        let target = if in_gutter.0 {
            SystemCursorIcon::Default
        } else if misc.links && hovered_link.0.is_some() && ctrl_held {
            SystemCursorIcon::Pointer
        } else {
            match misc.mouse_style {
                crate::settings::MouseStyle::Text => SystemCursorIcon::Text,
                crate::settings::MouseStyle::Default => SystemCursorIcon::Default,
                crate::settings::MouseStyle::Copy => SystemCursorIcon::Copy,
            }
        };
        let next = bevy::picking::cursor::EntityCursor::System(target);
        if *cursor != next {
            *cursor = next;
        }
    }
}

/// Resolve gutter column widths and left-edges in one left-to-right pass.
/// Layout: `[ pad_l | glyph | numbers | decorations(chevron|bar) | pad_r ]`.
fn resolve_gutter_layout(mut editors: GutterLayoutQuery) {
    for (mut cfg, mono, font, line_height, ui, folding, buffer) in editors.iter_mut() {
        let show_numbers = !matches!(ui.line_numbers, crate::settings::LineNumbers::Off);
        let folding_enabled = matches!(
            folding.show_controls,
            crate::settings::ShowFoldingControls::Always
                | crate::settings::ShowFoldingControls::Mouseover
        );
        let line_count = buffer.len_lines().max(1) as u32;
        let digit_count = digit_count_for(line_count);
        let min_chars = digit_count.max(ui.line_numbers_min_chars).max(1) as f32;
        let line_height_px = crate::text_view::line_height_px(*line_height, font.font_size);

        // 1) Widths — each band independent, then a chevron-bearing
        //    decorations band combining the chevron sub-column and the
        //    user-configured bar width.
        let glyph_w = if ui.glyph_margin {
            // Monaco sizes the glyph margin to line-height; `ui.glyph_margin_width`
            // is a floor so small text never squashes icons below readability.
            line_height_px.max(ui.glyph_margin_width)
        } else {
            0.0
        };
        let numbers_w = if show_numbers {
            mono.px() * min_chars
        } else {
            0.0
        };
        // Chevron column scales with line-height (Monaco does the same)
        // with a 16 px floor for tiny font sizes.
        let chevron_w = if folding_enabled {
            line_height_px.max(16.0)
        } else {
            0.0
        };
        let bar_w = ui.line_decorations_width.max(0.0);
        let decorations_w = chevron_w + bar_w;
        let bands_w = glyph_w + numbers_w + decorations_w;
        let gutter_width = if bands_w > 0.0 {
            ui.gutter_padding_left + ui.gutter_padding_right + bands_w
        } else {
            0.0
        };

        // 2) Left chain — single pass, every band starts where the
        //    previous ended.
        let mut x = ui.gutter_padding_left;
        let glyph = GutterBand {
            left: x,
            width: glyph_w,
        };
        x += glyph_w;
        let numbers = GutterBand {
            left: x,
            width: numbers_w,
        };
        x += numbers_w;
        let decorations = GutterBand {
            left: x,
            width: decorations_w,
        };
        let chevron = GutterBand {
            left: x,
            width: chevron_w,
        };
        x += chevron_w;
        let bar = GutterBand {
            left: x,
            width: bar_w,
        };

        let next = GutterConfig {
            gutter_width,
            editor_padding_left: gutter_width + ui.code_margin_left,
            line_height_px,
            glyph,
            numbers,
            decorations,
            chevron,
            bar,
        };
        // PartialEq is exact, but every input is rounded or clamped
        // before arriving here (font-size px, mono.px() which is itself
        // measured + dirty-thresholded). Avoids the change-detection
        // flicker of the old per-field epsilon comparison.
        if *cfg != next {
            *cfg = next;
        }
    }
}

fn apply_editor_padding(mut editors: EditorPaddingQuery) {
    for (mut node, cfg, padding) in editors.iter_mut() {
        let l = Val::Px(cfg.editor_padding_left);
        let t = Val::Px(padding.top);
        let b = Val::Px(padding.bottom);
        if node.padding.left != l {
            node.padding.left = l;
        }
        if node.padding.top != t {
            node.padding.top = t;
        }
        if node.padding.bottom != b {
            node.padding.bottom = b;
        }
    }
}

/// One 1 px `Separator` child per editor at its gutter's right edge, in the
/// editor's own UI tree, so it moves, clips and sizes with the node the host
/// laid out. `EditorUi::show_separator` adds or removes it.
fn sync_separators(
    mut commands: Commands,
    editors: SeparatorEditorQuery,
    mut separators: Query<(&mut Node, &mut BackgroundColor), With<Separator>>,
) {
    for (editor, gutter, theme, ui, children, render_layers) in editors.iter() {
        let existing = children
            .into_iter()
            .flatten()
            .copied()
            .find(|child| separators.contains(*child));
        let left = Val::Px(gutter.gutter_width);
        match (ui.show_separator, existing) {
            (true, Some(separator)) => {
                let Ok((mut node, mut color)) = separators.get_mut(separator) else {
                    continue;
                };
                if node.left != left {
                    node.left = left;
                }
                if color.0 != theme.separator {
                    color.0 = theme.separator;
                }
            }
            (true, None) => {
                let mut cmds = commands.spawn((
                    Separator,
                    Node {
                        position_type: PositionType::Absolute,
                        left,
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        width: Val::Px(1.0),
                        ..default()
                    },
                    BackgroundColor(theme.separator),
                    bevy::picking::Pickable::IGNORE,
                    Name::new("Separator"),
                    ChildOf(editor),
                ));
                if let Some(layers) = render_layers {
                    cmds.insert(layers.clone());
                }
            }
            (false, Some(separator)) => {
                commands.entity(separator).despawn();
            }
            (false, None) => {}
        }
    }
}

/// Measure the font's digit advance into `MonoCellWidth::Px`.
fn update_font_metrics(
    mut editors: Query<
        (
            &TextFont,
            &mut MonoCellWidth,
            Option<&bevy::ui::ComputedUiRenderTargetInfo>,
        ),
        With<CodeEditor>,
    >,
    mut atlas: ResMut<GlyphAtlas>,
    mut text: bevy_instanced_text::BevyTextParams,
) {
    for (font, mut mono, target) in editors.iter_mut() {
        let viewport = target.map_or(bevy_instanced_text::FALLBACK_VIEWPORT, |t| t.logical_size());
        let font_size =
            bevy_instanced_text::font_size_px_with(font.font_size, viewport, *text.rem_size);
        let width = atlas
            .shape_line_with_source(
                "0",
                font_size,
                &font.font,
                bevy_instanced_text::FontStyleFlags::default(),
                &bevy_instanced_text::ShapeSettings::default(),
                &mut text.borrow_env(),
            )
            .width;
        let measured = matches!(*mono, MonoCellWidth::Px(px) if (px - width).abs() <= 0.01);
        if width > 0.0 && !measured {
            info!(
                "Updating char_width from {:.3} to {:.3} (measured)",
                mono.px(),
                width
            );
            *mono = MonoCellWidth::Px(width);
        }
    }
}

fn digit_count_for(n: u32) -> u32 {
    let mut digits = 1;
    let mut v = n;
    while v >= 10 {
        v /= 10;
        digits += 1;
    }
    digits
}

#[cfg(test)]
mod background_tests {
    use super::*;

    /// A world with the one system under test and nothing else.
    ///
    /// Deliberately not `CodeEditorPlugins`: that group builds the GPU stack,
    /// and `InstancedTextRenderPlugin::build` calls `sub_app_mut(RenderApp)`
    /// unconditionally, which is a panic in a headless test rather than a
    /// degraded render. The system under test reads two components and writes
    /// one, so the world is all it needs.
    fn app() -> App {
        let mut app = App::new();
        app.add_systems(Update, sync_background_from_theme);
        app
    }

    /// The editor entity is spawned bare rather than via `CodeEditor`'s
    /// `#[require]` cascade — the cascade pulls 47 components, several of which
    /// want plugins this harness does not build. `CodeEditor` + `EditorTheme`
    /// is exactly what the query asks for.
    fn spawn_editor(app: &mut App, background: Color) -> Entity {
        app.world_mut()
            .spawn((
                CodeEditor,
                EditorTheme {
                    background,
                    ..Default::default()
                },
            ))
            .id()
    }

    fn background_of(app: &App, entity: Entity) -> Option<Color> {
        app.world().get::<BackgroundColor>(entity).map(|bg| bg.0)
    }

    #[test]
    fn the_theme_background_reaches_the_node() {
        let mut app = app();
        let editor = spawn_editor(&mut app, Color::srgb(1.0, 0.0, 0.0));
        app.update();
        assert_eq!(
            background_of(&app, editor),
            Some(Color::srgb(1.0, 0.0, 0.0)),
            "EditorTheme::background must be painted onto the editor's node; \
             before this system it was inert and the window ClearColor showed through"
        );
    }

    /// The regression this fixes: a host switching palettes at runtime.
    ///
    /// The original bug was visible precisely here — syntax colours followed
    /// the palette (they are per-glyph) while the surface did not.
    #[test]
    fn recolouring_a_live_editor_repaints_the_surface() {
        let mut app = app();
        let editor = spawn_editor(&mut app, Color::BLACK);
        app.update();
        assert_eq!(background_of(&app, editor), Some(Color::BLACK));

        app.world_mut()
            .get_mut::<EditorTheme>(editor)
            .expect("editor has a theme")
            .background = Color::WHITE;
        app.update();

        assert_eq!(
            background_of(&app, editor),
            Some(Color::WHITE),
            "a theme change on a live editor must repaint the surface"
        );
    }

    /// Two editors, two themes — the reason `EditorTheme` is per-entity rather
    /// than a resource, per its own module docs.
    #[test]
    fn two_editors_keep_their_own_backgrounds() {
        let mut app = app();
        let dark = spawn_editor(&mut app, Color::BLACK);
        let light = spawn_editor(&mut app, Color::WHITE);
        app.update();
        assert_eq!(background_of(&app, dark), Some(Color::BLACK));
        assert_eq!(background_of(&app, light), Some(Color::WHITE));
    }

    /// An unchanged theme must not rewrite the component.
    ///
    /// `BackgroundColor` is read by Bevy UI's extraction; rewriting it every
    /// frame would mark it changed every frame. The guard is the `Changed`
    /// filter plus the equality check, and this pins the pair.
    #[test]
    fn an_unchanged_theme_does_not_touch_the_node() {
        let mut app = app();
        let editor = spawn_editor(&mut app, Color::BLACK);
        app.update();

        let before = app
            .world()
            .entity(editor)
            .get_ref::<BackgroundColor>()
            .expect("painted on the first update")
            .last_changed();

        app.update();
        app.update();

        let after = app
            .world()
            .entity(editor)
            .get_ref::<BackgroundColor>()
            .expect("still painted")
            .last_changed();

        assert_eq!(
            before, after,
            "an idle frame must not rewrite BackgroundColor — that would mark it \
             changed every frame and defeat UI change detection"
        );
    }

    /// A non-editor entity carrying a theme is not painted.
    ///
    /// `With<CodeEditor>` is what scopes this; without it any entity that
    /// happened to hold an `EditorTheme` would acquire a background.
    #[test]
    fn a_theme_without_the_editor_marker_is_ignored() {
        let mut app = app();
        let stray = app
            .world_mut()
            .spawn(EditorTheme {
                background: Color::WHITE,
                ..Default::default()
            })
            .id();
        app.update();
        assert_eq!(background_of(&app, stray), None);
    }
}

#[cfg(test)]
mod window_decoupling_tests {
    //! The editor is a node the host lays out: no window queries, a cursor
    //! the host's `CursorIconPlugin` resolves by hover, and a separator that
    //! is a UI child of each editor.
    use super::*;
    use bevy::picking::cursor::EntityCursor;
    use bevy::window::SystemCursorIcon;

    fn spawn_editor(app: &mut App, gutter_width: f32) -> Entity {
        app.world_mut()
            .spawn((
                CodeEditor,
                GutterConfig {
                    gutter_width,
                    ..Default::default()
                },
            ))
            .id()
    }

    fn separators_of(app: &mut App, editor: Entity) -> Vec<Entity> {
        let mut q = app
            .world_mut()
            .query_filtered::<(Entity, &ChildOf), With<Separator>>();
        q.iter(app.world())
            .filter(|(_, parent)| parent.parent() == editor)
            .map(|(e, _)| e)
            .collect()
    }

    fn cursor_of(app: &App, editor: Entity) -> EntityCursor {
        app.world().get::<EntityCursor>(editor).cloned().unwrap()
    }

    #[test]
    fn the_editor_asks_for_a_text_cursor() {
        let mut app = App::new();
        let editor = spawn_editor(&mut app, 0.0);
        assert_eq!(
            cursor_of(&app, editor),
            EntityCursor::System(SystemCursorIcon::Text)
        );
    }

    #[test]
    fn the_cursor_follows_what_the_pointer_is_over() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.add_systems(Update, sync_entity_cursor);
        let editor = spawn_editor(&mut app, 0.0);

        app.world_mut()
            .get_mut::<crate::types::HoveredInGutter>(editor)
            .unwrap()
            .0 = true;
        app.update();
        assert_eq!(
            cursor_of(&app, editor),
            EntityCursor::System(SystemCursorIcon::Default),
            "the gutter shows an arrow"
        );

        app.world_mut()
            .get_mut::<crate::types::HoveredInGutter>(editor)
            .unwrap()
            .0 = false;
        app.update();
        assert_eq!(
            cursor_of(&app, editor),
            EntityCursor::System(SystemCursorIcon::Text)
        );

        app.world_mut()
            .get_mut::<crate::plugin::HoveredLink>(editor)
            .unwrap()
            .0 = Some(0);
        app.update();
        assert_eq!(
            cursor_of(&app, editor),
            EntityCursor::System(SystemCursorIcon::Text),
            "a link without Ctrl/Cmd is text"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        app.update();
        assert_eq!(
            cursor_of(&app, editor),
            EntityCursor::System(SystemCursorIcon::Pointer),
            "Ctrl over a link shows a hand"
        );
    }

    #[test]
    fn every_editor_gets_its_own_separator_at_its_gutter_edge() {
        let mut app = App::new();
        app.add_systems(Update, sync_separators);
        let a = spawn_editor(&mut app, 40.0);
        let b = spawn_editor(&mut app, 60.0);
        app.update();

        for (editor, left) in [(a, 40.0), (b, 60.0)] {
            let seps = separators_of(&mut app, editor);
            assert_eq!(seps.len(), 1, "one separator per editor");
            let node = app.world().get::<Node>(seps[0]).unwrap();
            assert_eq!(node.left, Val::Px(left));
            assert_eq!(node.position_type, PositionType::Absolute);
        }

        app.world_mut()
            .get_mut::<GutterConfig>(a)
            .unwrap()
            .gutter_width = 50.0;
        app.update();
        let sep = separators_of(&mut app, a)[0];
        assert_eq!(
            app.world().get::<Node>(sep).unwrap().left,
            Val::Px(50.0),
            "the separator follows the gutter"
        );
        assert_eq!(separators_of(&mut app, a).len(), 1, "and is not respawned");

        app.world_mut()
            .get_mut::<EditorUi>(b)
            .unwrap()
            .show_separator = false;
        app.update();
        assert!(separators_of(&mut app, b).is_empty(), "hidden on request");
    }
}
