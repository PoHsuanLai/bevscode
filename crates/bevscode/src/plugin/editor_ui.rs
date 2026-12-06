//! Editor UI plugin for rendering editor visual elements

use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;

use crate::types::CodeEditor;

use super::gutter_decorations::{
    drive_chevron_rotation, setup_icon_atlas, sync_fold_chevron_icons, sync_gutter_decoration_bars,
    sync_gutter_icons,
};
use super::links::update_link_overlays;
use super::{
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

type CursorEditorQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut bevy::picking::cursor::EntityCursor,
        &'static crate::settings::Misc,
        &'static crate::plugin::HoveredLink,
    ),
    With<CodeEditor>,
>;

#[derive(Default)]
/// Owns the overlay render pipeline: it wires the producer systems into
/// `RenderingSet`, each writing its layer of the editor's `RowDecorations`,
/// and runs `compose_row_decorations` after them to fill the engine's draw
/// lists. The producers it schedules are in `ui_elements` (selection,
/// indent guides, rulers, fold band, whitespace) and `cursor` (the current
/// line); the caret, bracket and document-highlight producers are
/// scheduled by their own plugins.
pub struct EditorUiPlugin;

impl Plugin for EditorUiPlugin {
    fn build(&self, app: &mut App) {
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
                .run_if(has_images),
        );

        app.add_observer(sync_indent_config_on_change);

        app.add_observer(detect_indentation_on_buffer_insert);
        app.add_observer(detect_indentation_on_first_edit);
        app.add_systems(Update, sync_entity_cursor);

        app.add_systems(PostUpdate, update_font_metrics.in_set(super::RenderingSet));
        app.add_systems(
            PostUpdate,
            update_link_overlays.in_set(crate::display_map::DecorationSystems),
        );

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
                update_whitespace_markers,
            )
                .in_set(super::RenderingSet),
        );

        app.add_systems(
            PostUpdate,
            crate::display_map::compose_row_decorations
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
/// otherwise the text cursor. The host's `CursorIconPlugin` (or Feathers)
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
    for (mut cursor, misc, hovered_link) in editors.iter_mut() {
        let target = if misc.links && hovered_link.0.is_some() && ctrl_held {
            SystemCursorIcon::Pointer
        } else {
            SystemCursorIcon::Text
        };
        let next = bevy::picking::cursor::EntityCursor::System(target);
        if *cursor != next {
            *cursor = next;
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
            debug!(
                "Updating char_width from {:.3} to {:.3} (measured)",
                mono.px(),
                width
            );
            *mono = MonoCellWidth::Px(width);
        }
    }
}

#[cfg(test)]
mod background_tests {
    //! The editor's surface is Bevy's `BackgroundColor` on its node.
    use super::*;

    #[test]
    fn an_editor_has_a_background_and_keeps_the_hosts() {
        let mut world = World::new();
        let plain = world.spawn(CodeEditor).id();
        let red = Color::srgb(1.0, 0.0, 0.0);
        let styled = world.spawn((CodeEditor, BackgroundColor(red))).id();
        assert_eq!(
            world.get::<BackgroundColor>(plain).map(|bg| bg.0),
            Some(crate::settings::DEFAULT_BACKGROUND)
        );
        assert_eq!(
            world.get::<BackgroundColor>(styled).map(|bg| bg.0),
            Some(red)
        );
    }
}

#[cfg(test)]
mod window_decoupling_tests {
    //! The editor is a node the host lays out: no window queries, and a
    //! cursor the host's `CursorIconPlugin` resolves by hover.
    use super::*;
    use bevy::picking::cursor::EntityCursor;
    use bevy::window::SystemCursorIcon;

    fn spawn_editor(app: &mut App) -> Entity {
        app.world_mut().spawn(CodeEditor).id()
    }

    fn cursor_of(app: &App, editor: Entity) -> EntityCursor {
        app.world().get::<EntityCursor>(editor).cloned().unwrap()
    }

    #[test]
    fn the_editor_asks_for_a_text_cursor() {
        let mut app = App::new();
        let editor = spawn_editor(&mut app);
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
        let editor = spawn_editor(&mut app);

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
}
