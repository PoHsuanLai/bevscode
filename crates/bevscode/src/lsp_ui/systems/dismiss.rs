//! Popup dismiss timers: tick each feature's grace timer and reset on expiry.

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::completion::LspCompletionPopup;
use super::super::state::{
    LspCodeActionsPopup, LspHoverPopup, LspRenamePopup, LspSignatureHelpPopup, PopupLifecycle,
    PopupLifecycleData,
};

/// Returns `true` when the lifecycle's `dismiss_after` timer expired
/// this frame *and* the pointer is not inside the popup chrome — the
/// caller should then run its feature-specific dismiss. The lifecycle
/// `dismiss()` is called here so the timer can't fire twice.
fn tick_dismiss_grace(lc: &mut PopupLifecycleData, dt: std::time::Duration) -> bool {
    let Some(timer) = lc.dismiss_after.as_mut() else {
        return false;
    };
    timer.tick(dt);
    if !timer.just_finished() {
        return false;
    }
    if lc.pointer_in_popup {
        // Pointer arrived after we armed the grace — leave the popup
        // up, drop the timer; the next out-event will re-arm.
        lc.dismiss_after = None;
        return false;
    }
    lc.dismiss();
    true
}

/// Popup state components that can be dismissed by [`tick_popup_dismiss`].
pub trait DismissiblePopup: Component<Mutability = Mutable> {
    fn dismiss(&mut self);
}

impl DismissiblePopup for LspHoverPopup {
    fn dismiss(&mut self) {
        LspHoverPopup::dismiss(self);
    }
}

impl DismissiblePopup for LspCompletionPopup {
    fn dismiss(&mut self) {
        LspCompletionPopup::dismiss(self);
    }
}

impl DismissiblePopup for LspSignatureHelpPopup {
    fn dismiss(&mut self) {
        LspSignatureHelpPopup::dismiss(self);
    }
}

impl DismissiblePopup for LspCodeActionsPopup {
    fn dismiss(&mut self) {
        LspCodeActionsPopup::dismiss(self);
    }
}

impl DismissiblePopup for LspRenamePopup {
    fn dismiss(&mut self) {
        LspRenamePopup::dismiss(self);
    }
}

/// Ticks a popup's dismiss-grace timer and calls [`DismissiblePopup::dismiss`]
/// when the grace period expires while the pointer is outside the popup.
pub fn tick_popup_dismiss<P: DismissiblePopup>(
    time: Res<Time>,
    mut q: Query<(&mut PopupLifecycle<P>, &mut P), With<CodeEditor>>,
) {
    for (mut lc, mut state) in q.iter_mut() {
        if tick_dismiss_grace(&mut lc, time.delta()) {
            state.dismiss();
        }
    }
}
