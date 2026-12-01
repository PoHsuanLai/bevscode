//! Popup dismiss timers: tick each feature's grace timer and reset on expiry.

use std::ops::DerefMut;

use bevy::ecs::component::Mutable;
use bevy::prelude::*;

use crate::types::CodeEditor;

use super::super::completion::LspCompletionPopup;
use super::super::state::{
    LspCodeActionsPopup, LspHoverPopup, LspRenamePopup, LspSignatureHelpPopup, PopupLifecycleData,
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

macro_rules! impl_dismissible_popup {
    ($($ty:ty),* $(,)?) => {
        $(
            impl DismissiblePopup for $ty {
                fn dismiss(&mut self) {
                    <$ty>::dismiss(self);
                }
            }
        )*
    };
}

impl_dismissible_popup!(
    LspHoverPopup,
    LspCompletionPopup,
    LspSignatureHelpPopup,
    LspCodeActionsPopup,
);

impl DismissiblePopup for LspRenamePopup {
    fn dismiss(&mut self) {
        LspRenamePopup::dismiss(self);
    }
}

/// Ticks a popup's dismiss-grace timer and calls [`DismissiblePopup::dismiss`]
/// when the grace period expires while the pointer is outside the popup.
pub fn tick_popup_dismiss<L, P>(time: Res<Time>, mut q: Query<(&mut L, &mut P), With<CodeEditor>>)
where
    L: DerefMut<Target = PopupLifecycleData> + Component<Mutability = Mutable>,
    P: DismissiblePopup,
{
    for (mut lc, mut state) in q.iter_mut() {
        if tick_dismiss_grace(&mut lc, time.delta()) {
            state.dismiss();
        }
    }
}
