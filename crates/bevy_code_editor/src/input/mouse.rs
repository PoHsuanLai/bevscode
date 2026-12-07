//! Editor-specific mouse interactions, observer-driven via `bevy_picking`.
//!
//! Plain-click cursor placement, drag-extend selection and the scroll wheel
//! are `bevy_instanced_text`'s pointer observers (for every `SelectableText`
//! view). The editor adds **modifier-click** behaviour on top: alt-click adds
//! a secondary cursor, and the fold-gutter strip toggles fold regions. The
//! LSP layer's pointer observers (Ctrl+click, hover) are in
//! `bevy_code_editor_lsp::lsp_ui::pointer`.
//!
//! Each behaviour lives in its own observer; there's no monolithic mouse
//! handler. Selection state is `SelectionState.selections`; drag tracking is
//! upstream's `PointerDragState`.
//!
//! Screen-to-char hit-testing goes through upstream's
//! `local_pos_to_char_offset` (`EditorRenderViewItem::char_at`), and
//! screen-to-row through `text_view::row_at_y`: both read the
//! `DisplayLayout`, so folds, soft wrap and per-row heights are accounted for.

use crate::settings::EditorRenderView;
use crate::text_view::InstancedText;
use crate::types::*;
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

/// Convert a Bevy picking [`HitData`](bevy::picking::backend::HitData) position to viewport-local pixel
/// coordinates. The UI picking backend reports `hit.position` as a
/// `(-0.5, -0.5)..(0.5, 0.5)` Vec3 normalized to the node's center;
/// editor observers want top-left-origin logical pixels. Returns `None`
/// when the hit didn't carry a position (touch begin without coords, etc.).
///
/// Mirrors `bevy_instanced_text::RowMetrics::pick_row_from_hit`'s
/// normalization step so every observer in this module agrees on the
/// coordinate space before hit-testing.
pub fn hit_to_local_px(
    hit: &bevy::picking::backend::HitData,
    computed: &ComputedNode,
) -> Option<Vec2> {
    let norm = hit.position?;
    let inv = computed.inverse_scale_factor();
    let size = computed.size() * inv;
    Some(Vec2::new((norm.x + 0.5) * size.x, (norm.y + 0.5) * size.y))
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
}

type HoverResetQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut HoveredGutterLine,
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
    let Ok((mut line, mut link)) = editors.get_mut(trigger.event().entity) else {
        return;
    };
    if line.0.is_some() {
        line.0 = None;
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
        assert_eq!(
            world.get::<crate::plugin::HoveredLink>(editor).unwrap().0,
            None
        );
    }
}
