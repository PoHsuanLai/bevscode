//! Editor-specific mouse interactions, observer-driven via `bevy_picking`.
//!
//! Plain-click cursor placement, drag-extend selection and the scroll wheel
//! are `bevy_instanced_text`'s pointer observers (for every `SelectableText`
//! view). The editor adds **modifier-click** behaviour on top: alt-click adds
//! a secondary cursor, ctrl-click triggers LSP goto-definition, and the
//! fold-gutter strip toggles fold regions.
//!
//! Each behaviour lives in its own observer; there's no monolithic mouse
//! handler. Selection state is `SelectionState.selections`; drag tracking is
//! upstream's `PointerDragState`.
//!
//! LSP hover is similarly an observer on `PointerMove`: when the cursor
//! lingers on a position long enough, a hover request is sent. Mouse-leave
//! resets the timer.
//!
//! Screen-to-char hit-testing goes through upstream's
//! `local_pos_to_char_offset` (`EditorRenderViewItem::char_at`), and
//! screen-to-row through `text_view::row_at_y`: both read the
//! `DisplayLayout`, so folds, soft wrap and per-row heights are accounted for.

use crate::settings::{EditorRenderView, GutterConfig};
use crate::text_view::InstancedText;
use crate::types::*;
use bevy::picking::events::PointerMove;
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui::ComputedNode;
use bevy::ui::ScrollPosition;
use bevy_instanced_text::DisplayLayout;
use bevy_instanced_text_editor::RopeBuffer;

type AltClickQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut CursorState,
        EditorRenderView,
    ),
    With<CodeEditor>,
>;

#[cfg(feature = "lsp")]
type CtrlClickQuery<'w, 's> =
    Query<'w, 's, (EditorRenderView, &'static crate::plugin::links::LinkRanges), With<CodeEditor>>;

#[cfg(feature = "lsp")]
type HoverMoveQuery<'w, 's> =
    Query<'w, 's, (EditorRenderView, &'static crate::settings::LspConfig), With<CodeEditor>>;

type ClickPastEolQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        &'static ComputedNode,
        &'static ScrollPosition,
        &'static mut FoldState,
        &'static DisplayLayout,
        &'static crate::settings::Folding,
    ),
    With<CodeEditor>,
>;

#[cfg(feature = "lsp")]
type HoverTimerStateQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
        &'static mut crate::lsp_ui::state::LspHoverPopup,
        &'static mut crate::lsp_ui::state::HoverLifecycle,
        Option<&'static bevy_lsp::LspDocumentOf>,
    ),
    With<CodeEditor>,
>;

#[cfg(feature = "lsp")]
use bevy_lsp::{CharOffset, LspOutbound, LspRequest, LspRequestId};

/// Convert a Bevy picking [`HitData`] position to viewport-local pixel
/// coordinates. The UI picking backend reports `hit.position` as a
/// `(-0.5, -0.5)..(0.5, 0.5)` Vec3 normalized to the node's center;
/// editor observers want top-left-origin logical pixels. Returns `None`
/// when the hit didn't carry a position (touch begin without coords, etc.).
///
/// Mirrors [`bevy_instanced_text::RowMetrics::pick_row_from_hit`]'s
/// normalization step so every observer in this module agrees on the
/// coordinate space before hit-testing.
pub(crate) fn hit_to_local_px(
    hit: &bevy::picking::backend::HitData,
    computed: &ComputedNode,
) -> Option<Vec2> {
    let norm = hit.position?;
    let inv = computed.inverse_scale_factor();
    let size = computed.size() * inv;
    Some(Vec2::new((norm.x + 0.5) * size.x, (norm.y + 0.5) * size.y))
}

/// Fold-gutter click observer: toggle fold regions when the click lands in
/// the narrow strip just before the gutter separator.
pub fn on_fold_gutter_press(
    trigger: On<PointerPress>,
    mut editor_query: Query<
        (
            &ComputedNode,
            &GutterConfig,
            &mut FoldState,
            &bevy_instanced_text::DisplayLayout,
            &crate::settings::Folding,
        ),
        With<CodeEditor>,
    >,
) {
    if trigger.event().button != PointerButton::Primary {
        return;
    }
    let entity = trigger.event().entity;
    let Ok((computed, gutter, mut fold_state, layout, folding)) = editor_query.get_mut(entity)
    else {
        return;
    };
    if !folding.enabled {
        return;
    }
    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, computed) else {
        return;
    };

    let chevron_active = matches!(
        folding.show_controls,
        crate::settings::ShowFoldingControls::Always
            | crate::settings::ShowFoldingControls::Mouseover
    );
    let strip_start = if chevron_active {
        gutter.chevron.left
    } else {
        gutter.glyph.left
    };
    let strip_end = gutter.gutter_width + 5.0;
    if local_pos.x < strip_start || local_pos.x >= strip_end {
        return;
    }

    let Some(buffer_line) =
        crate::plugin::gutter_decorations::buffer_line_at_y(layout, local_pos.y)
    else {
        return;
    };

    if fold_state.is_foldable_line(buffer_line) {
        fold_state.toggle_fold_at_line(buffer_line);
    }
}

/// Click-past-EOL observer: when `Folding::unfold_on_click_after_eol` is set,
/// a click whose x lands past the end of a folded line unfolds the region.
pub fn on_click_past_eol_unfold(
    trigger: On<PointerPress>,
    mut editor_query: ClickPastEolQuery,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    if trigger.event().button != PointerButton::Primary {
        return;
    }
    if keyboard.pressed(KeyCode::AltLeft)
        || keyboard.pressed(KeyCode::AltRight)
        || keyboard.pressed(KeyCode::ControlLeft)
        || keyboard.pressed(KeyCode::ControlRight)
        || keyboard.pressed(KeyCode::SuperLeft)
        || keyboard.pressed(KeyCode::SuperRight)
    {
        return;
    }
    let entity = trigger.event().entity;
    let Ok((buffer, computed, scroll, mut fold_state, layout, folding)) =
        editor_query.get_mut(entity)
    else {
        return;
    };
    if !folding.unfold_on_click_after_eol {
        return;
    }
    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, computed) else {
        return;
    };
    let Some(row) = crate::text_view::row_at_y(layout, local_pos.y) else {
        return;
    };
    let buffer_line = row.buffer_row.as_usize();
    if buffer_line >= buffer.rope().len_lines() || !fold_state.is_foldable_line(buffer_line) {
        return;
    }
    // Only the line's last display row reaches its end of line.
    let line_bytes = buffer.line(buffer_line).len_bytes();
    let Some((last_row, byte_in_row)) =
        crate::text_view::locate_in_layout(layout, buffer_line, line_bytes)
    else {
        return;
    };
    if last_row != row.display_row {
        return;
    }
    let Some(last_x) = layout.x_at_byte(last_row, byte_in_row) else {
        return;
    };
    let text_area_left = computed.content_inset().min_inset.x * computed.inverse_scale_factor();
    let relative_x = local_pos.x - text_area_left + scroll.x - row.x_offset;
    if relative_x > last_x + layout.char_width {
        if let Some(region) = fold_state
            .regions
            .iter_mut()
            .find(|r| r.start_line == buffer_line && r.is_folded)
        {
            region.is_folded = false;
        }
    }
}

/// Alt+click observer: add a secondary cursor at the clicked character.
///
/// Upstream's `on_pointer_press` also handles this press: with Alt held
/// (`TextInteractionBindings::block_select`) it starts a block selection at
/// the clicked character.
pub fn on_alt_click(
    trigger: On<PointerPress>,
    mut editor_query: AltClickQuery,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    #[cfg(feature = "lsp")] mut lsp_query: Query<
        (
            &mut crate::lsp_ui::state::LspHoverPopup,
            &mut crate::lsp_ui::state::HoverLifecycle,
        ),
        With<CodeEditor>,
    >,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    if trigger.event().button != PointerButton::Primary {
        return;
    }
    if !(keyboard.pressed(KeyCode::AltLeft) || keyboard.pressed(KeyCode::AltRight)) {
        return;
    }
    let entity = trigger.event().entity;
    let Ok((mut sel, mut cursor, view)) = editor_query.get_mut(entity) else {
        return;
    };
    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, view.computed) else {
        return;
    };
    let char_pos = view.char_at(local_pos);

    sel.add_selection_cursor_at(&**view.buffer, char_pos);
    sel.refresh_primary_cursor(&mut cursor);

    #[cfg(feature = "lsp")]
    {
        if let Ok((mut hover_state, mut hover_lifecycle)) = lsp_query.get_mut(entity) {
            hover_state.dismiss();
            hover_lifecycle.dismiss();
        }
    }
}

#[cfg(feature = "lsp")]
type CtrlClickLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspDocumentOf>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
    ),
    With<CodeEditor>,
>;

/// Ctrl+click observer: trigger an LSP `goto-definition` at the clicked
/// character. Editor crate only; under `feature = "lsp"`.
#[cfg(feature = "lsp")]
pub fn on_ctrl_click_goto_definition(
    trigger: On<PointerPress>,
    editor_query: CtrlClickQuery,
    lsp_query: CtrlClickLspQuery,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    if trigger.event().button != PointerButton::Primary {
        return;
    }
    if !(keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::ControlRight)) {
        return;
    }
    let entity = trigger.event().entity;
    let Ok((view, link_ranges)) = editor_query.get(entity) else {
        return;
    };
    let buffer = view.buffer;
    let Ok((lsp_document, document_of, capabilities)) = lsp_query.get(entity) else {
        return;
    };
    let Some(doc) = lsp_document else {
        return;
    };
    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, view.computed) else {
        return;
    };

    let char_pos = view.char_at(local_pos);

    let click_line = buffer.rope().char_to_line(char_pos);
    let click_col = char_pos - buffer.rope().line_to_char(click_line);
    if link_ranges
        .0
        .iter()
        .any(|r| r.buffer_line == click_line && click_col >= r.start_char && click_col < r.end_char)
    {
        return;
    }

    let encoding = capabilities
        .map(bevy_lsp::LspServerCapabilities::position_encoding)
        .unwrap_or(bevy_lsp::PositionEncoding::Utf16);
    let lsp_position =
        bevy_lsp::rope_char_to_lsp_position(buffer.rope(), CharOffset(char_pos), encoding);
    lsp_requests.write(LspRequest::routed(
        entity,
        document_of,
        LspOutbound::GotoDefinition {
            uri: doc.uri.clone(),
            position: lsp_position,
            id: LspRequestId::next(),
        },
    ));
}

/// LSP hover-trigger observer: arms a delay timer when the pointer moves to
/// a new character, then fires a `Hover` request when the timer elapses.
/// Editor crate only; under `feature = "lsp"`.
///
/// The timer-tick lives in a separate system (`tick_lsp_hover_timer`) since
/// observers don't see `Time`. The observer writes the new char position +
/// resets the timer; the system advances it.
#[cfg(feature = "lsp")]
pub fn on_pointer_move_for_hover(
    trigger: On<PointerMove>,
    editor_query: HoverMoveQuery,
    mut hover_query: Query<
        (
            &mut crate::lsp_ui::state::LspHoverPopup,
            &mut crate::lsp_ui::state::HoverLifecycle,
            Option<&bevy_lsp::LspServerCapabilities>,
        ),
        With<CodeEditor>,
    >,
) {
    let entity = trigger.event().entity;
    let Ok((view, hover_settings)) = editor_query.get(entity) else {
        return;
    };
    let (buffer, computed, mono) = (view.buffer, view.computed, view.mono);
    if !hover_settings.hover.enabled {
        return;
    }
    let Ok((mut hover_state, mut hover_lifecycle, capabilities)) = hover_query.get_mut(entity)
    else {
        return;
    };

    // PointerMove on a popup child auto-propagates up to the editor
    // (popups are reparented under the editor for camera/render-layer
    // inheritance). If the pointer is currently inside the popup
    // chrome, the editor's hit-test would compute a nonsense char
    // position from pixels *behind* the popup, then re-arm a request
    // and clear `visible` — which causes `sync_hover_popup` to
    // despawn the popup mid-interaction. Skip the trigger pipeline
    // when the popup owns the pointer; the popup's own observers run
    // the lifecycle bookkeeping.
    if hover_lifecycle.pointer_in_popup {
        return;
    }

    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, computed) else {
        return;
    };

    // Re-entering the editor (or moving inside it) always cancels a
    // pending dismiss. The popup's own `PointerOver` observer cancels
    // it when the cursor reaches the popup chrome; this branch covers
    // the reverse — moving back into the text.
    if hover_lifecycle.dismiss_after.is_some() {
        hover_lifecycle.dismiss_after = None;
    }

    // Bail out before the rope/layout hit-test if the pointer has barely moved
    // in screen space since the last trigger — saves the per-event work on
    // sub-pixel jitter and at-rest cursors. Threshold is one char width.
    if let Some(last) = hover_state.last_pointer_pos {
        if (last - local_pos).length_squared() < (mono.px() * mono.px()) {
            return;
        }
    }
    hover_state.last_pointer_pos = Some(local_pos);

    let char_pos = view.char_at(local_pos);

    // Sticky hover: while a popup is up and the cursor is still inside
    // the LSP range the response describes, do nothing. Re-arming the
    // timer or clearing `visible` would make the popup churn while the
    // user moves between two characters of the same identifier.
    if hover_lifecycle.popup_entity.is_some() {
        let encoding = capabilities
            .map(bevy_lsp::LspServerCapabilities::position_encoding)
            .unwrap_or(bevy_lsp::PositionEncoding::Utf16);
        let lsp_position = bevy_lsp::rope_char_to_lsp_position(
            buffer.rope(),
            CharOffset(char_pos.min(buffer.len_chars())),
            encoding,
        );
        if hover_lifecycle.hot_zone_contains(lsp_position) {
            return;
        }
    }

    let char_offset = CharOffset(char_pos);
    if hover_state.trigger_char_index != char_offset {
        hover_state.trigger_char_index = char_offset;
        hover_state.timer = Some(Timer::new(
            std::time::Duration::from_millis(hover_settings.hover.delay_ms),
            TimerMode::Once,
        ));
        hover_state.hide();
    }
}

/// LSP hover-out observer: arms the dismiss-grace timer when the pointer
/// leaves the editor entity. The popup is allowed to "catch" the pointer
/// during the grace window via its own `PointerOver` observer, which
/// flips `pointer_in_popup` and the grace tick skips dismissal.
///
/// Previously this called `reset()` immediately, which made the popup
/// disappear the moment the cursor stepped onto its own chrome.
#[cfg(feature = "lsp")]
pub fn on_pointer_out_for_hover(
    trigger: On<bevy::picking::events::PointerOut>,
    mut hover_query: Query<&mut crate::lsp_ui::state::HoverLifecycle, With<CodeEditor>>,
    hover_settings_query: Query<&crate::settings::LspConfig, With<CodeEditor>>,
) {
    let entity = trigger.event().entity;
    let Ok(mut hover_lifecycle) = hover_query.get_mut(entity) else {
        return;
    };
    let ms = hover_settings_query
        .get(entity)
        .map(|cfg| cfg.hover.hiding_delay_ms)
        .unwrap_or(300);
    hover_lifecycle.arm_dismiss(ms);
}

/// Tick the per-editor LSP hover delay timer. When the timer elapses on an
/// armed entity (one with `trigger_char_index` set by the move observer),
/// fire a `Hover` request to the LSP server.
///
/// Editor crate only; under `feature = "lsp"`.
#[cfg(feature = "lsp")]
pub fn tick_lsp_hover_timer(
    editor_query: Query<&InstancedText<RopeBuffer>, With<CodeEditor>>,
    mut state_query: HoverTimerStateQuery,
    time: Res<Time>,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
) {
    for (entity, lsp_document, capabilities, mut hover_state, mut hover_lifecycle, document_of) in
        state_query.iter_mut()
    {
        let Ok(buffer) = editor_query.get(entity) else {
            continue;
        };
        let Some(timer) = hover_state.timer.as_mut() else {
            continue;
        };
        timer.tick(time.delta());
        if !timer.just_finished() {
            continue;
        }
        // One-shot: clear so the next trigger re-arms.
        hover_state.timer = None;
        let Some(doc) = lsp_document else { continue };

        // Clamp to last char of line (exclude newline).
        let current_char_pos = hover_state.trigger_char_index.get().min(buffer.len_chars());
        let line_index = buffer.char_to_line(current_char_pos);
        let line_start = buffer.line_to_char(line_index);
        let line_len = buffer.line(line_index).len_chars();
        let clamped = line_start + (current_char_pos - line_start).min(line_len.saturating_sub(1));
        let encoding = capabilities
            .map(bevy_lsp::LspServerCapabilities::position_encoding)
            .unwrap_or(bevy_lsp::PositionEncoding::Utf16);
        let lsp_position =
            bevy_lsp::rope_char_to_lsp_position(buffer.rope(), CharOffset(clamped), encoding);

        let id = hover_lifecycle.new_request();
        lsp_requests.write(LspRequest::routed(
            entity,
            document_of,
            LspOutbound::Hover {
                uri: doc.uri.clone(),
                position: lsp_position,
                id,
            },
        ));
    }
}

/// Track the buffer line currently under the pointer and whether the pointer
/// sits over the gutter strip. Drives gutter chevron rendering for
/// `Folding::show_controls::Mouseover` and the editor's `EntityCursor`
/// (`sync_entity_cursor`).
pub fn on_pointer_move_for_gutter_hover(
    trigger: On<PointerMove>,
    mut editor_query: Query<
        (
            &ComputedNode,
            &GutterConfig,
            &DisplayLayout,
            &mut HoveredGutterLine,
            &mut HoveredInGutter,
        ),
        With<CodeEditor>,
    >,
) {
    let entity = trigger.event().entity;
    let Ok((computed, gutter, layout, mut hovered, mut in_gutter)) = editor_query.get_mut(entity)
    else {
        return;
    };
    let Some(local_pos) = hit_to_local_px(&trigger.event().hit, computed) else {
        if hovered.0.is_some() {
            hovered.0 = None;
        }
        if in_gutter.0 {
            in_gutter.0 = false;
        }
        return;
    };

    let over_gutter = local_pos.x < gutter.gutter_width;
    if in_gutter.0 != over_gutter {
        in_gutter.0 = over_gutter;
    }

    let next = crate::plugin::gutter_decorations::buffer_line_at_y(layout, local_pos.y);
    if hovered.0 != next {
        hovered.0 = next;
    }
}

type HoverResetQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut HoveredGutterLine,
        &'static mut HoveredInGutter,
        &'static mut crate::plugin::HoveredLink,
    ),
    With<CodeEditor>,
>;

/// Clear the gutter and link hover state when the pointer leaves the editor
/// (and every part of it), so chevrons, the link underline and the cursor
/// don't stay as they were at the edge.
pub fn on_pointer_leave_reset_hover(
    trigger: On<bevy::picking::events::PointerLeave>,
    mut editors: HoverResetQuery,
) {
    let Ok((mut line, mut in_gutter, mut link)) = editors.get_mut(trigger.event().entity) else {
        return;
    };
    if line.0.is_some() {
        line.0 = None;
    }
    if in_gutter.0 {
        in_gutter.0 = false;
    }
    if link.0.is_some() {
        link.0 = None;
    }
}

#[cfg(test)]
mod hover_reset_tests {
    //! B12: hover state outlived the pointer leaving the editor.
    use super::*;
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::backend::HitData;
    use bevy::picking::events::{Pointer, PointerLeave};
    use bevy::picking::pointer::{Location, PointerId};

    #[test]
    fn leaving_the_editor_clears_gutter_and_link_hover() {
        let mut app = App::new();
        app.add_observer(on_pointer_leave_reset_hover);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                HoveredGutterLine(Some(3)),
                HoveredInGutter(true),
                crate::plugin::HoveredLink(Some(0)),
            ))
            .id();

        app.world_mut().trigger(PointerLeave {
            entity: editor,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 1,
                        height: 1,
                    },
                    position: Vec2::ZERO,
                },
            ),
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            was_in_bounds: true,
        });

        let world = app.world();
        assert_eq!(world.get::<HoveredGutterLine>(editor).unwrap().0, None);
        assert!(!world.get::<HoveredInGutter>(editor).unwrap().0);
        assert_eq!(
            world.get::<crate::plugin::HoveredLink>(editor).unwrap().0,
            None
        );
    }
}
