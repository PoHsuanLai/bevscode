//! Shared popup chrome — tempera-token-styled background, border, radius,
//! padding — plus position resolution via [`PopupAnchor`].
//!
//! Every popup renderer in this module calls [`apply_chrome`] to set its
//! own `Node`'s position and chrome, then fills in its own children. The
//! palette and metrics come from tempera's `ColorPalette`, `Spacing`,
//! and `MenuTokens` resources via [`PopupChrome`], so changing the
//! palette in the app re-tints every popup the same frame.

use std::marker::PhantomData;
use std::ops::DerefMut;

use bevy::ecs::component::Mutable;
use bevy::picking::events::{Out, Over};
use bevy::prelude::*;

use crate::lsp_ui::lifecycle::PopupLifecycleData;

use crate::ui_kit::PopupChrome;

use super::anchor::{PopupAnchor, PopupPlacement, PopupRect};

/// Marker inserted on a popup chrome entity once its `Pointer<Over>` /
/// `Pointer<Out>` observers have been attached, so renderers can re-spawn
/// the chrome data Component every frame without re-attaching observers
/// (which would multiply per-frame and never deregister).
#[derive(Component, Debug)]
pub struct PopupObserversAttached;

/// Reverse handle inserted on a popup chrome entity so the chrome's
/// `Pointer<Over>` / `Pointer<Out>` observers can locate the editor whose
/// lifecycle `L` to mutate.
#[derive(Component, Debug)]
pub struct PopupBackref<L> {
    pub editor: Entity,
    _marker: PhantomData<fn() -> L>,
}

impl<L> PopupBackref<L> {
    pub fn from_editor(editor: Entity) -> Self {
        Self {
            editor,
            _marker: PhantomData,
        }
    }
}

/// Standard query shape every popup renderer in this module uses to
/// fetch its tracked popup entities. Parameterized by the popup-data
/// Component so each renderer instantiates it with its own data type.
pub type PopupUpdateQuery<'w, 's, T> = Query<
    'w,
    's,
    (
        Entity,
        &'static T,
        &'static mut Node,
        Option<&'static Children>,
        Has<PopupObserversAttached>,
    ),
    Changed<T>,
>;

/// Position + tempera-styled chrome for a popup `Node`.
///
/// - Sets `position_type = Absolute`, the requested size, column layout,
///   clipping overflow, a 1px border, and tempera's corner radius +
///   interior padding.
/// - Applies `BackgroundColor` from `palette.popover` and `BorderColor`
///   from `palette.border`.
/// - Hides the popup (`display = None`) when the anchor isn't resolvable
///   yet (e.g. layout not produced this frame). The renderer should then
///   skip rebuilding children.
///
/// Returns the resolved [`PopupRect`] when placement succeeded, or
/// `None` when the popup is hidden this frame.
pub struct PopupTarget {
    pub editor: Entity,
    pub line: u32,
    pub character: u32,
    pub size: Vec2,
    pub placement: PopupPlacement,
}

pub fn apply_chrome(
    commands: &mut Commands,
    entity: Entity,
    node: &mut Node,
    anchor: &PopupAnchor,
    chrome: &PopupChrome,
    target: &PopupTarget,
) -> Option<PopupRect> {
    node.position_type = PositionType::Absolute;
    node.width = Val::Px(target.size.x);
    node.height = Val::Px(target.size.y);
    node.flex_direction = FlexDirection::Column;
    node.overflow = Overflow::clip();
    node.padding = UiRect::all(Val::Px(chrome.spacing.xs));
    node.border = UiRect::all(Val::Px(chrome.menu.border_width));
    node.border_radius = BorderRadius::all(Val::Px(chrome.spacing.corner_radius_small));

    let rect = anchor.place(
        target.editor,
        target.line,
        target.character,
        target.size,
        target.placement,
    );
    match rect {
        Some(r) => {
            node.left = r.left;
            node.top = r.top;
            node.display = Display::Flex;
        }
        None => {
            node.display = Display::None;
        }
    }

    commands.entity(entity).insert((
        BackgroundColor(chrome.palette.popover),
        BorderColor::all(chrome.palette.border),
    ));

    rect
}

/// Despawn every child of `entity`. Convenience for the "tear down old
/// children, rebuild list" loop every popup uses.
pub fn clear_children(commands: &mut Commands, children: Option<&Children>) {
    let Some(children) = children else { return };
    for child in children.iter() {
        commands.entity(child).despawn();
    }
}

/// Attach `Pointer<Over>` / `Pointer<Out>` observers to a popup chrome entity
/// for the lifecycle component `L`.
///
/// Idempotent via [`PopupObserversAttached`] — the first call inserts
/// the marker and callers skip re-attaching on later frames.
///
/// `Over` cancels any pending dismiss-grace timer in addition to
/// flipping `pointer_in_popup`, which is what keeps the popup visible
/// when the cursor crosses from the editor onto the chrome.
pub fn attach_popup_observers<L>(commands: &mut Commands, popup: Entity, editor: Entity)
where
    L: DerefMut<Target = PopupLifecycleData> + Component<Mutability = Mutable>,
{
    commands
        .entity(popup)
        .insert((
            PopupObserversAttached,
            PopupBackref::<L>::from_editor(editor),
        ))
        .observe(
            |trigger: On<Pointer<Over>>,
             backrefs: Query<&PopupBackref<L>>,
             mut lifecycles: Query<&mut L>| {
                let Ok(backref) = backrefs.get(trigger.entity) else {
                    return;
                };
                if let Ok(mut lifecycle) = lifecycles.get_mut(backref.editor) {
                    lifecycle.pointer_in_popup = true;
                    lifecycle.dismiss_after = None;
                }
            },
        )
        .observe(
            |trigger: On<Pointer<Out>>,
             backrefs: Query<&PopupBackref<L>>,
             mut lifecycles: Query<&mut L>| {
                let Ok(backref) = backrefs.get(trigger.entity) else {
                    return;
                };
                if let Ok(mut lifecycle) = lifecycles.get_mut(backref.editor) {
                    lifecycle.pointer_in_popup = false;
                }
            },
        );
}
