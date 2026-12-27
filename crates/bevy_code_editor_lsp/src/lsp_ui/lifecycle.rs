use std::marker::PhantomData;

use bevy::prelude::*;
use bevy_lsp::LspRequestId;
use lsp_types::*;

/// Dismiss-side and request-tracking lifecycle state shared by LSP popups.
///
/// Not a `Component` itself: [`PopupLifecycle`] holds one per popup kind.
#[derive(Default, Debug)]
pub struct PopupLifecycleData {
    /// Most recently issued request ID, cleared on [`Self::dismiss`].
    pub latest_request: Option<LspRequestId>,
    /// Highest request ID whose response was accepted or superseded by dismiss.
    /// Any response with `id <= last_accepted` (including late responses for
    /// pre-dismiss requests) is dropped as stale.
    pub last_accepted: Option<LspRequestId>,
    /// The pointer is over the drawn popup: whoever draws it sets this, so
    /// the dismiss timer leaves it open.
    pub pointer_in_popup: bool,
    /// Something in the drawn popup has input focus (its text is being
    /// selected): it stays open wherever the pointer goes.
    pub focused: bool,
    pub dismiss_after: Option<Timer>,
    pub hot_zone: Option<Range>,
}

impl PopupLifecycleData {
    /// Allocate and record the next request ID.
    pub fn new_request(&mut self) -> LspRequestId {
        let id = LspRequestId::next();
        self.latest_request = Some(id);
        id
    }

    /// Whether the latest request is still waiting for its answer.
    pub fn in_flight(&self) -> bool {
        self.latest_request
            .is_some_and(|latest| self.last_accepted.is_none_or(|accepted| accepted < latest))
    }

    /// Invalidate any pending pre-dismiss requests, clear the hot zone, and
    /// cancel any pending dismiss timer.
    pub fn dismiss(&mut self) {
        self.last_accepted = match (self.last_accepted, self.latest_request) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        self.latest_request = None;
        self.hot_zone = None;
        self.dismiss_after = None;
        self.pointer_in_popup = false;
        self.focused = false;
    }

    /// The popup is in use, under the pointer or with focus in it, so
    /// neither the pointer's moves nor the dismiss timer close it.
    pub fn held(&self) -> bool {
        self.pointer_in_popup || self.focused
    }

    /// Returns `true` when a response with `id` should supersede whatever is
    /// currently displayed: an in-flight request (`id <= latest_request`) that
    /// is strictly newer than anything already shown or dismissed.
    pub fn accept_response(&mut self, id: LspRequestId) -> bool {
        let Some(latest) = self.latest_request else {
            return false;
        };
        if id > latest {
            return false;
        }
        if self.last_accepted.is_some_and(|accepted| id <= accepted) {
            return false;
        }
        self.last_accepted = Some(id);
        true
    }

    /// Marks `id` as failed. Dismisses and returns `true` only when `id` matches
    /// the latest issued request so stale failures do not hide a newer popup.
    pub fn fail_request(&mut self, id: LspRequestId) -> bool {
        if self.latest_request == Some(id) {
            self.dismiss();
            true
        } else {
            false
        }
    }

    /// Schedule dismissal after `ms` milliseconds. Cancelled by setting
    /// `dismiss_after = None` (e.g. when the pointer re-enters the popup or hot zone).
    pub fn arm_dismiss(&mut self, ms: u32) {
        self.dismiss_after = Some(Timer::new(
            std::time::Duration::from_millis(ms as u64),
            TimerMode::Once,
        ));
    }

    /// True when the LSP `hot_zone` covers `position`.
    pub fn hot_zone_contains(&self, position: Position) -> bool {
        let Some(range) = self.hot_zone else {
            return false;
        };
        let after_start =
            (position.line, position.character) >= (range.start.line, range.start.character);
        let before_end =
            (position.line, position.character) <= (range.end.line, range.end.character);
        after_start && before_end
    }
}

/// The [`PopupLifecycleData`] of the popup `P` on an editor. Keyed by the
/// popup's state component, so each popup kind gets its own component and a
/// `Query<&mut HoverLifecycle>` doesn't conflict with
/// `Query<&mut CompletionLifecycle>`.
#[derive(Component, Deref, DerefMut)]
pub struct PopupLifecycle<P: 'static> {
    #[deref]
    pub data: PopupLifecycleData,
    popup: PhantomData<fn() -> P>,
}

impl<P: 'static> PopupLifecycle<P> {
    /// The lifecycle of popup `P`, starting from `data`.
    pub fn new(data: PopupLifecycleData) -> Self {
        Self {
            data,
            popup: PhantomData,
        }
    }
}

impl<P: 'static> Default for PopupLifecycle<P> {
    fn default() -> Self {
        Self::new(PopupLifecycleData::default())
    }
}

impl<P: 'static> std::fmt::Debug for PopupLifecycle<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PopupLifecycle").field(&self.data).finish()
    }
}

pub type HoverLifecycle = PopupLifecycle<super::state::LspHoverPopup>;
pub type CompletionLifecycle = PopupLifecycle<bevy_code_editor::completion::CompletionMenu>;
pub type SignatureLifecycle = PopupLifecycle<super::state::LspSignatureHelpPopup>;
pub type CodeActionsLifecycle = PopupLifecycle<super::state::LspCodeActionsPopup>;
pub type RenameLifecycle = PopupLifecycle<super::state::LspRenamePopup>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_request_returns_strictly_increasing_ids() {
        let mut lc = PopupLifecycleData::default();
        let a = lc.new_request();
        let b = lc.new_request();
        let c = lc.new_request();
        assert!(a < b && b < c);
        assert_eq!(lc.latest_request, Some(c));
    }

    #[test]
    fn dismiss_invalidates_pending_and_clears_state() {
        let mut lc = PopupLifecycleData::default();
        let id_before = lc.new_request();
        lc.hot_zone = Some(Range::new(Position::new(0, 0), Position::new(0, 5)));
        lc.arm_dismiss(200);
        lc.pointer_in_popup = true;

        lc.dismiss();

        assert!(lc.latest_request.is_none());
        assert_eq!(lc.last_accepted, Some(id_before));
        assert!(!lc.accept_response(id_before));
        assert!(lc.hot_zone.is_none());
        assert!(lc.dismiss_after.is_none());
        assert!(!lc.pointer_in_popup);

        // Even after starting a new request, pre-dismiss replies remain rejected.
        let id_after = lc.new_request();
        assert!(!lc.accept_response(id_before));
        assert!(lc.accept_response(id_after));
    }

    #[test]
    fn arm_dismiss_sets_timer_of_requested_duration() {
        let mut lc = PopupLifecycleData::default();
        lc.arm_dismiss(250);
        let t = lc.dismiss_after.expect("timer armed");
        assert_eq!(t.duration(), std::time::Duration::from_millis(250));
    }

    #[test]
    fn hot_zone_contains_inclusive_at_boundaries() {
        let lc = PopupLifecycleData {
            hot_zone: Some(Range::new(Position::new(2, 4), Position::new(2, 10))),
            ..Default::default()
        };
        assert!(lc.hot_zone_contains(Position::new(2, 4)));
        assert!(lc.hot_zone_contains(Position::new(2, 7)));
        assert!(lc.hot_zone_contains(Position::new(2, 10)));
        assert!(!lc.hot_zone_contains(Position::new(2, 3)));
        assert!(!lc.hot_zone_contains(Position::new(2, 11)));
        assert!(!lc.hot_zone_contains(Position::new(1, 4)));
    }

    #[test]
    fn hot_zone_contains_false_when_unset() {
        let lc = PopupLifecycleData::default();
        assert!(!lc.hot_zone_contains(Position::new(0, 0)));
    }

    #[test]
    fn accept_response_drops_unseen_future_ids() {
        let mut lc = PopupLifecycleData::default();
        let first = lc.new_request();
        let future = LspRequestId::next();
        assert!(future > first);
        assert!(!lc.accept_response(future));
        assert!(lc.last_accepted.is_none());
    }

    #[test]
    fn accept_response_drops_already_superseded() {
        let mut lc = PopupLifecycleData::default();
        let id1 = lc.new_request();
        let id2 = lc.new_request();
        assert!(lc.accept_response(id2));
        assert_eq!(lc.last_accepted, Some(id2));
        assert!(!lc.accept_response(id1));
    }

    #[test]
    fn accept_response_accepts_older_inflight_when_no_newer_seen() {
        let mut lc = PopupLifecycleData::default();
        let id1 = lc.new_request();
        let id2 = lc.new_request();
        let id3 = lc.new_request();
        assert!(lc.accept_response(id2));
        assert!(!lc.accept_response(id1));
        assert!(lc.accept_response(id3));
    }
}
