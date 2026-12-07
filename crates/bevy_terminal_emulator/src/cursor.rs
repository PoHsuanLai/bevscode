//! Push the terminal caret into the engine's `TextOverlays`.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::{caret_overlay, CursorBlink, CursorSettings, TextCursorColor};
use bevy_instanced_text::{RowRect, TextOverlays};

use crate::text::TerminalGridSnapshot;

#[derive(Component, Default, Reflect)]
#[reflect(Component, Default)]
pub struct TerminalCursorCell {
    pub last_row: u32,
    pub last_col: u16,
}

pub fn track_cursor_blink(
    time: Res<Time>,
    mut q: Query<(
        &TerminalGridSnapshot,
        &mut TerminalCursorCell,
        &mut CursorBlink,
        &CursorSettings,
    )>,
) {
    for (snapshot, mut cell, mut blink, settings) in q.iter_mut() {
        if snapshot.cursor_row != cell.last_row || snapshot.cursor_col != cell.last_col {
            blink.reset_on_move(settings);
            cell.last_row = snapshot.cursor_row;
            cell.last_col = snapshot.cursor_col;
        } else {
            blink.tick(time.delta(), settings);
        }
    }
}

pub fn push_terminal_caret(
    input_focus: Res<InputFocus>,
    rem_size: Option<Res<bevy::text::RemSize>>,
    mut q: Query<(
        Entity,
        &TerminalGridSnapshot,
        &CursorBlink,
        crate::metrics::CellMetrics,
        &TextCursorColor,
        &CursorSettings,
        &mut TextOverlays,
    )>,
) {
    let rem = crate::metrics::rem(&rem_size);
    for (entity, snapshot, blink, cell, theme, cursor_settings, mut overlays) in q.iter_mut() {
        let focused = input_focus.get() == Some(entity);
        let visible = focused && !snapshot.cursor_hidden && blink.is_visible();

        let new_rect: Option<RowRect> = if visible {
            let x_left = snapshot.cursor_col as f32 * cell.resolve(rem).0;
            Some(caret_overlay(
                snapshot.cursor_row,
                x_left,
                cursor_settings,
                **theme,
            ))
        } else {
            None
        };

        let current: Option<&RowRect> = overlays.0.first();
        let same = match (&new_rect, current) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        if !same {
            overlays.0.clear();
            if let Some(rect) = new_rect {
                overlays.0.push(rect);
            }
        }
    }
}
