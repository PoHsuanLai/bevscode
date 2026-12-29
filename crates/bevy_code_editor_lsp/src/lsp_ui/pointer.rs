//! Pointer input for the LSP layer: Ctrl+click goes to the definition,
//! resting the pointer asks for hover, leaving the editor arms the hover
//! popup's dismiss.

use bevy::ecs::query::QueryData;
use bevy::picking::events::{PointerMove, PointerPress};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy_lsp::CharOffset;

use bevy_code_editor::context_menu::EditorContextMenu;
use bevy_code_editor::input::mouse::hit_to_local_px;
use bevy_code_editor::settings::EditorRenderView;
use bevy_code_editor::text_view::CellPx;
use bevy_code_editor::types::CodeEditor;

type CtrlClickQuery<'w, 's> = Query<
    'w,
    's,
    (
        EditorRenderView,
        &'static bevy_code_editor::plugin::links::LinkRanges,
    ),
    With<CodeEditor>,
>;

type HoverMoveQuery<'w, 's> = Query<
    'w,
    's,
    (
        EditorRenderView,
        &'static crate::settings::LspConfig,
        Option<&'static EditorContextMenu>,
    ),
    With<CodeEditor>,
>;

/// Ctrl+click observer: trigger [`GotoDefinition`](crate::commands::GotoDefinition)
/// at the clicked character.
pub fn on_ctrl_click_goto_definition(
    trigger: On<PointerPress>,
    editor_query: CtrlClickQuery,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut commands: Commands,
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

    commands.trigger(crate::commands::GotoDefinition {
        entity,
        char_index: Some(char_pos),
    });
}

type HoverPointerItem = (
    &'static mut crate::lsp_ui::state::LspHoverPopup,
    &'static mut crate::lsp_ui::state::HoverLifecycle,
    Option<&'static bevy_lsp::LspServerCapabilities>,
    Option<&'static mut crate::lsp_ui::state::LspDebounceTimers>,
);

/// LSP hover-trigger observer: when the pointer moves to a new character,
/// hide the popup and trigger [`RequestHover`](crate::commands::RequestHover)
/// there, the same command a "show hover" key uses.
pub fn on_pointer_move_for_hover(
    trigger: On<PointerMove>,
    editor_query: HoverMoveQuery,
    mut hover_query: Query<HoverPointerItem, With<CodeEditor>>,
    mut commands: Commands,
) {
    let entity = trigger.event().entity;
    let Ok((view, hover_settings, menu)) = editor_query.get(entity) else {
        return;
    };
    let (buffer, computed, mono) = (view.buffer, view.computed, view.mono);
    // Nothing hovers beside an open context menu.
    if !hover_settings.hover.enabled || menu.is_some_and(EditorContextMenu::is_open) {
        return;
    }
    let Ok((mut hover_state, mut hover_lifecycle, capabilities, debounce)) =
        hover_query.get_mut(entity)
    else {
        return;
    };

    // PointerMove on a popup child auto-propagates up to the editor
    // (popups are reparented under the editor for camera/render-layer
    // inheritance). If the pointer is currently inside the popup
    // chrome, the editor's hit-test would compute a nonsense char
    // position from pixels *behind* the popup, then re-arm a request
    // and clear `visible` — which despawns the card mid-interaction. Skip the trigger pipeline
    // when the popup owns the pointer; the popup's own observers run
    // the lifecycle bookkeeping. Likewise while its text has focus: a
    // selection dragged past the card's edge moves over the editor.
    if hover_lifecycle.held() {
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

    // Past a line's end, or below the text, there's nothing to hover: as
    // when the pointer leaves the editor, a waiting request is dropped and
    // a shown card goes after its hiding delay. (It used to hover the
    // line's last char.)
    if view.is_past_text(local_pos) {
        if let Some(mut debounce) = debounce {
            debounce.hover = None;
        }
        hover_lifecycle.arm_dismiss(hover_settings.hover.hiding_delay_ms);
        hover_state.trigger_char_index = CharOffset(usize::MAX);
        return;
    }

    let char_pos = view.char_at(local_pos);

    // Sticky hover: while the hover is shown and the cursor is still
    // inside the LSP range the response describes, do nothing. Re-arming
    // the timer or clearing `visible` would make the popup churn while the
    // user moves between two characters of the same identifier.
    if hover_state.is_visible() {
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
        hover_state.hide();
        commands.trigger(crate::commands::RequestHover {
            entity,
            char_index: char_pos,
        });
    }
}

/// LSP hover-out observer: arms the dismiss-grace timer when the pointer
/// leaves the editor entity. The popup is allowed to "catch" the pointer
/// during the grace window via its own `PointerOver` observer, which
/// flips `pointer_in_popup` and the grace tick skips dismissal.
///
/// Previously this called `reset()` immediately, which made the popup
/// disappear the moment the cursor stepped onto its own chrome.
pub fn on_pointer_out_for_hover(
    trigger: On<bevy::picking::events::PointerOut>,
    mut hover_query: Query<
        (
            &mut crate::lsp_ui::state::HoverLifecycle,
            Option<&mut crate::lsp_ui::state::LspDebounceTimers>,
        ),
        With<CodeEditor>,
    >,
    hover_settings_query: Query<&crate::settings::LspConfig, With<CodeEditor>>,
) {
    let entity = trigger.event().entity;
    let Ok((mut hover_lifecycle, debounce)) = hover_query.get_mut(entity) else {
        return;
    };
    // A hover still waiting out its delay is for a char the pointer left.
    if let Some(mut debounce) = debounce {
        debounce.hover = None;
    }
    let ms = hover_settings_query
        .get(entity)
        .map(|cfg| cfg.hover.hiding_delay_ms)
        .unwrap_or(300);
    hover_lifecycle.arm_dismiss(ms);
}

type HoverParts = (
    &'static mut crate::lsp_ui::state::LspHoverPopup,
    &'static mut crate::lsp_ui::state::HoverLifecycle,
    Option<&'static mut crate::lsp_ui::state::LspDebounceTimers>,
);

/// Close the hover, and drop one still waiting out its delay or for the
/// server's answer.
fn close_hover((mut hover, mut lifecycle, debounce): <HoverParts as QueryData>::Item<'_, '_>) {
    if let Some(mut debounce) = debounce {
        if debounce.hover.is_some() {
            debounce.hover = None;
        }
    }
    if hover.is_visible() || lifecycle.latest_request.is_some() {
        hover.dismiss();
        lifecycle.dismiss();
    }
}

/// A press on the text (a click, Alt+click, Ctrl+click, the right-click
/// that opens the context menu) closes the hover popup, shown or on its
/// way; a press on the popup itself doesn't.
pub fn dismiss_hover_on_press(
    trigger: On<PointerPress>,
    mut editors: Query<HoverParts, With<CodeEditor>>,
) {
    if let Ok(parts) = editors.get_mut(trigger.event().entity) {
        if !parts.1.pointer_in_popup {
            close_hover(parts);
        }
    }
}

/// An opening context menu closes the hover, however it was opened (a key
/// presses nothing).
pub fn close_hover_for_context_menu(
    mut editors: Query<(&EditorContextMenu, HoverParts), Changed<EditorContextMenu>>,
) {
    for (menu, parts) in &mut editors {
        if menu.is_open() {
            close_hover(parts);
        }
    }
}
