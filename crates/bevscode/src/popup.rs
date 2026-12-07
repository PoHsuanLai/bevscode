//! Popup behaviours with no visuals (design D13, D21): what a completion
//! menu, hover card or signature help needs beyond Bevy's widgets, for any
//! provider (LSP, buffer words, AI, a custom language) and any look.
//!
//! - [`TextAnchor`]: a zero-size node kept at a buffer position in its
//!   parent editor. A popup is its child, placed with Bevy's `Popover`.
//! - [`HoverIntent`]: show after a delay, hide after a delay, stay open while
//!   the pointer is over the popup (Bevy's `Hovered`).
//! - [`ListController`]: the focused editor drives a Bevy `ListBox` it
//!   doesn't give focus to (a `ListBox` only navigates while it has focus
//!   itself), by moving its `ActiveDescendant`; accepting activates the
//!   active row with Bevy's `Activate`.
//! - [`Dismiss`]: Escape, a press outside the popup or focus leaving it and
//!   its owner trigger Bevy's `RequestClose` on the popup, which propagates
//!   to the owner; the owner decides whether to close it.
//!
//! These are public so a host's own popups (or bevscode's styled layer) can
//! use them; the editor's LSP popups move onto them with their views.

use std::time::Duration;

use bevy::input_focus::InputFocus;
use bevy::picking::events::PointerPress;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy::ui_widgets::{Activate, ActiveDescendant, ListBox, ListItem, RequestClose};
use bevy_instanced_text::DisplayLayout;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

/// A zero-size node kept at character offset `offset` of its parent
/// editor's buffer: its top-left at the character's left edge and the top
/// of its row, its height the row's. Spawn it as a child of the editor and
/// put the popup under it (a `Popover` placed below or above the anchor
/// lands below or above the line). Hidden (`Display::None`) while the
/// character isn't laid out (scrolled away or folded).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
#[require(Node = Node { position_type: PositionType::Absolute, ..default() })]
pub struct TextAnchor {
    pub offset: usize,
}

type AnchorEditors<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        &'static DisplayLayout,
        &'static ScrollPosition,
        &'static ComputedNode,
    ),
    With<CodeEditor>,
>;

/// Where `offset` is in the editor node, and its row's height.
fn anchor_rect(
    buffer: &InstancedText<RopeBuffer>,
    layout: &DisplayLayout,
    scroll: &ScrollPosition,
    computed: &ComputedNode,
    offset: usize,
) -> Option<(Vec2, f32)> {
    let offset = offset.min(buffer.len_chars());
    let line = buffer.char_to_line(offset);
    let byte_in_line = buffer.char_to_byte(offset) - buffer.line_to_byte(line);
    let (display_row, byte) = crate::text_view::locate_in_layout(layout, line, byte_in_line)?;
    let row = layout.lines.iter().find(|r| r.display_row == display_row)?;
    let x_in_row = layout.x_at_byte(display_row, byte)?;
    let text_area_left = computed.content_inset().min_inset.x * computed.inverse_scale_factor();
    let x = text_area_left - scroll.x + row.x_offset + x_in_row;
    Some((
        Vec2::new(x, row.y_top),
        row.line_height.unwrap_or(layout.line_height),
    ))
}

/// Keep each [`TextAnchor`] at its character. Runs in PostUpdate in
/// [`crate::plugin::RenderingSet`], after the text is laid out, which is
/// after UI layout: the anchor's `Node` is set for the next layout, and the
/// anchor and everything under it (its popup) are moved to the new place
/// now, so a popup follows an edit or a scroll in the same frame as the
/// text. An anchor whose parent isn't a laid-out editor is hidden.
#[allow(clippy::type_complexity)]
pub fn place_text_anchors(
    editors: AnchorEditors,
    mut anchors: Query<(Entity, &TextAnchor, &ChildOf, &mut Node, &ComputedNode)>,
    children: Query<&Children>,
    mut transforms: Query<&mut UiGlobalTransform>,
) {
    for (entity, anchor, child_of, mut node, anchor_computed) in &mut anchors {
        let editor = editors.get(child_of.parent()).ok();
        let placed = editor.and_then(|(buffer, layout, scroll, computed)| {
            anchor_rect(buffer, layout, scroll, computed, anchor.offset)
                .map(|rect| (rect, computed))
        });
        let Some(((local, height), editor_computed)) = placed else {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        // `local` is from the editor's border-box corner; an absolute
        // node's `left`/`top` are from inside its border.
        let inv = editor_computed.inverse_scale_factor();
        let from_padding_box = local - editor_computed.border.min_inset * inv;
        let was_laid_out = node.display != Display::None;
        let next = Node {
            display: Display::Flex,
            left: Val::Px(from_padding_box.x),
            top: Val::Px(from_padding_box.y),
            height: Val::Px(height),
            width: Val::Px(0.0),
            ..node.clone()
        };
        node.set_if_neq(next);

        // This frame: move the anchor's laid-out box (and its popup) by
        // how far the character moved since the layout. A hidden anchor
        // has no box yet; it appears with the next layout.
        if !was_laid_out {
            continue;
        }
        let Ok(editor_transform) = transforms.get(child_of.parent()).copied() else {
            continue;
        };
        let Ok(anchor_transform) = transforms.get(entity).copied() else {
            continue;
        };
        let editor_corner = editor_transform.translation - editor_computed.size * 0.5;
        let wanted = editor_corner + local / inv;
        let current = anchor_transform.translation - anchor_computed.size * 0.5;
        let delta = wanted - current;
        if delta.length_squared() > 1e-6 {
            translate_subtree(entity, delta, &children, &mut transforms);
        }
    }
}

/// Move `entity` and its descendants' laid-out boxes by `delta`
/// (physical pixels).
fn translate_subtree(
    entity: Entity,
    delta: Vec2,
    children: &Query<&Children>,
    transforms: &mut Query<&mut UiGlobalTransform>,
) {
    if let Ok(mut transform) = transforms.get_mut(entity) {
        let mut affine = **transform;
        affine.translation += delta;
        *transform = affine.into();
    }
    for child in children.iter_descendants(entity) {
        if let Ok(mut transform) = transforms.get_mut(child) {
            let mut affine = **transform;
            affine.translation += delta;
            *transform = affine.into();
        }
    }
}

/// Delayed show and hide, for a popup that follows the pointer (hover
/// cards, VS Code's `hover.delay` / `hover.hidingDelay`). The owner calls
/// [`HoverIntent::want`] with whether the pointer rests on something worth
/// showing; [`HoverIntent::is_open`] turns true `show_delay` after it starts
/// wanting and false `hide_delay` after it stops, but never while the popup
/// itself is `Hovered` (the pointer moved onto it). Ticked by
/// [`tick_hover_intent`]; [`HoverIntentChanged`] reports each flip.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(Hovered)]
pub struct HoverIntent {
    pub show_delay: Duration,
    pub hide_delay: Duration,
    wanted: bool,
    open: bool,
    elapsed: Duration,
}

impl Default for HoverIntent {
    fn default() -> Self {
        Self::new(Duration::from_millis(300), Duration::from_millis(300))
    }
}

impl HoverIntent {
    pub fn new(show_delay: Duration, hide_delay: Duration) -> Self {
        Self {
            show_delay,
            hide_delay,
            wanted: false,
            open: false,
            elapsed: Duration::ZERO,
        }
    }

    /// Whether the owner wants the popup shown now. Changing it restarts
    /// the delay.
    pub fn want(&mut self, wanted: bool) {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.elapsed = Duration::ZERO;
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

/// A [`HoverIntent`] opened or closed.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Event)]
pub struct HoverIntentChanged {
    pub entity: Entity,
    pub open: bool,
}

/// Advance every [`HoverIntent`]. Runs in Update.
pub fn tick_hover_intent(
    time: Res<Time>,
    mut intents: Query<(Entity, &mut HoverIntent, &Hovered)>,
    mut commands: Commands,
) {
    for (entity, mut intent, hovered) in &mut intents {
        let target = intent.wanted || (intent.open && hovered.get());
        if target == intent.open {
            intent.elapsed = Duration::ZERO;
            continue;
        }
        intent.elapsed += time.delta();
        let delay = if target {
            intent.show_delay
        } else {
            intent.hide_delay
        };
        if intent.elapsed >= delay {
            intent.open = target;
            intent.elapsed = Duration::ZERO;
            commands.trigger(HoverIntentChanged {
                entity,
                open: target,
            });
        }
    }
}

/// On a popup's owner (the focused editor): the Bevy `ListBox` it drives.
/// The list doesn't take focus, so the owner forwards navigation as
/// [`ListMove`] and acceptance as [`ListAccept`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, PartialEq)]
pub struct ListController {
    pub list: Entity,
}

/// Where a [`ListMove`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum ListStep {
    Previous,
    Next,
    First,
    Last,
}

/// Move a controlled list's active row (wrapping at the ends for
/// `Previous`/`Next`, skipping disabled rows).
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Event)]
pub struct ListMove {
    /// The [`ListController`].
    pub entity: Entity,
    pub step: ListStep,
}

/// Activate a controlled list's active row: Bevy's `Activate` on the row.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Event)]
pub struct ListAccept {
    /// The [`ListController`].
    pub entity: Entity,
}

/// The enabled `ListItem` rows under `list`, in order.
fn list_rows(world: &mut World, list: Entity) -> Vec<Entity> {
    let mut rows = Vec::new();
    let mut stack = vec![list];
    while let Some(entity) = stack.pop() {
        if entity != list
            && world.get::<ListItem>(entity).is_some()
            && world.get::<bevy::ui::InteractionDisabled>(entity).is_none()
        {
            rows.push(entity);
        }
        // Depth-first, in child order.
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter().rev());
        }
    }
    rows
}

/// Apply a [`ListMove`] to the controlled list's `ActiveDescendant`. The
/// move is a command reading the list as it applies, so several moves in
/// one frame add up.
pub fn on_list_move(
    step: On<ListMove>,
    controllers: Query<&ListController>,
    mut commands: Commands,
) {
    let Ok(controller) = controllers.get(step.entity) else {
        return;
    };
    let list = controller.list;
    let step = step.step;
    commands.queue(move |world: &mut World| {
        let Some(active) = world
            .get::<ActiveDescendant>(list)
            .filter(|_| world.get::<ListBox>(list).is_some())
            .map(|a| a.0)
        else {
            return;
        };
        let rows = list_rows(world, list);
        if rows.is_empty() {
            return;
        }
        let current = active.and_then(|row| rows.iter().position(|r| *r == row));
        let last = rows.len() - 1;
        let next = match (step, current) {
            (ListStep::First, _) | (ListStep::Next, None) => 0,
            (ListStep::Last, _) | (ListStep::Previous, None) => last,
            (ListStep::Next, Some(i)) => (i + 1) % rows.len(),
            (ListStep::Previous, Some(i)) => i.checked_sub(1).unwrap_or(last),
        };
        world
            .entity_mut(list)
            .insert(ActiveDescendant(Some(rows[next])));
    });
}

/// Apply a [`ListAccept`]: Bevy's `Activate` on the active row.
pub fn on_list_accept(
    accept: On<ListAccept>,
    controllers: Query<&ListController>,
    lists: Query<&ActiveDescendant, With<ListBox>>,
    rows: Query<Has<bevy::ui::InteractionDisabled>, With<ListItem>>,
    mut commands: Commands,
) {
    let Ok(controller) = controllers.get(accept.entity) else {
        return;
    };
    let Some(row) = lists.get(controller.list).ok().and_then(|a| a.0) else {
        return;
    };
    // The active row may have been disabled since it was chosen.
    if rows.get(row).is_ok_and(|disabled| !disabled) {
        commands.trigger(Activate { entity: row });
    }
}

/// On a popup root: Escape (while focus is in the popup or its owner), a
/// pointer press outside it, or focus moving outside both trigger Bevy's
/// `RequestClose` on it, which propagates up to the owner. The owner is the
/// popup's nearest [`CodeEditor`] ancestor.
///
/// Only shown popups are asked: one with `Display::None` or
/// `Visibility::Hidden` on its root is left alone, so a popup kept spawned
/// while closed needn't drop `Dismiss`. Escape goes to what has focus, so a
/// hover card over an editor that isn't focused doesn't close on Escape; it
/// closes when its [`HoverIntent`] stops wanting it, or when focus moves.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct Dismiss;

type ShownPopups<'w, 's> =
    Query<'w, 's, (Entity, Option<&'static Node>, Option<&'static Visibility>), With<Dismiss>>;

/// Whether a popup root is shown (not `Display::None`, not hidden).
fn is_shown(node: Option<&Node>, visibility: Option<&Visibility>) -> bool {
    node.is_none_or(|n| n.display != Display::None) && visibility != Some(&Visibility::Hidden)
}

/// Whether `entity` is `root` or under it.
fn is_within(entity: Entity, root: Entity, parents: &Query<&ChildOf>) -> bool {
    entity == root || parents.iter_ancestors(entity).any(|a| a == root)
}

/// The popup's owner: its nearest `CodeEditor` ancestor.
fn owner_of(
    popup: Entity,
    parents: &Query<&ChildOf>,
    editors: &Query<(), With<CodeEditor>>,
) -> Option<Entity> {
    parents.iter_ancestors(popup).find(|a| editors.contains(*a))
}

/// Escape and focus leaving: ask open [`Dismiss`] popups to close. Runs in
/// Update.
pub fn dismiss_on_escape_or_blur(
    popups: ShownPopups,
    parents: Query<&ChildOf>,
    editors: Query<(), With<CodeEditor>>,
    focus: Option<Res<InputFocus>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut last_focus: Local<Option<Entity>>,
    mut commands: Commands,
) {
    let focused = focus.as_deref().and_then(InputFocus::get);
    let focus_moved = *last_focus != focused;
    *last_focus = focused;
    let escape = keys.is_some_and(|k| k.just_pressed(KeyCode::Escape));
    if !escape && !focus_moved {
        return;
    }
    for (popup, node, visibility) in &popups {
        if !is_shown(node, visibility) {
            continue;
        }
        let owner = owner_of(popup, &parents, &editors);
        let inside =
            focused.is_some_and(|f| is_within(f, popup, &parents) || owner.is_some_and(|o| f == o));
        if (escape && inside) || (focus_moved && !inside) {
            commands.trigger(RequestClose { source: popup });
        }
    }
}

/// A pointer press outside a [`Dismiss`] popup asks it to close.
pub fn dismiss_on_press_outside(
    press: On<PointerPress>,
    popups: ShownPopups,
    parents: Query<&ChildOf>,
    mut commands: Commands,
) {
    // Once per press: at the entity that was hit, not as it bubbles.
    if press.original_event_target() != press.entity {
        return;
    }
    for (popup, node, visibility) in &popups {
        if !is_shown(node, visibility) {
            continue;
        }
        if !is_within(press.entity, popup, &parents) {
            commands.trigger(RequestClose { source: popup });
        }
    }
}

/// The popup behaviours.
pub struct PopupBehavioursPlugin;

impl Plugin for PopupBehavioursPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<TextAnchor>()
            .register_type::<HoverIntent>()
            .register_type::<ListController>()
            .register_type::<Dismiss>()
            .add_systems(
                PostUpdate,
                place_text_anchors.in_set(crate::plugin::RenderingSet),
            )
            .add_systems(Update, (tick_hover_intent, dismiss_on_escape_or_blur))
            .add_observer(on_list_move)
            .add_observer(on_list_accept)
            .add_observer(dismiss_on_press_outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::input_focus::FocusCause;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<InputFocus>();
        app.init_resource::<ButtonInput<KeyCode>>();
        app
    }

    /// Advance a `HoverIntent` by `ms` and report whether it's open.
    fn advance(app: &mut App, popup: Entity, ms: u64) -> bool {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(ms));
        app.world_mut().run_system_once(tick_hover_intent).unwrap();
        app.world().get::<HoverIntent>(popup).unwrap().is_open()
    }

    #[test]
    fn hover_intent_waits_and_stays_open_while_hovered() {
        let mut app = app();
        let popup = app
            .world_mut()
            .spawn(HoverIntent::new(
                Duration::from_millis(300),
                Duration::from_millis(200),
            ))
            .id();
        let want = |app: &mut App, wanted| {
            app.world_mut()
                .get_mut::<HoverIntent>(popup)
                .unwrap()
                .want(wanted);
        };
        want(&mut app, true);
        assert!(!advance(&mut app, popup, 200));
        assert!(advance(&mut app, popup, 150), "open after the show delay");

        // The pointer moves onto the popup: it stays open however long.
        want(&mut app, false);
        app.world_mut().entity_mut(popup).insert(Hovered(true));
        assert!(advance(&mut app, popup, 1000));

        // And leaves it: closed after the hide delay.
        app.world_mut().entity_mut(popup).insert(Hovered(false));
        assert!(advance(&mut app, popup, 100));
        assert!(
            !advance(&mut app, popup, 150),
            "closed after the hide delay"
        );
    }

    #[test]
    fn a_list_move_wraps_and_skips_disabled_rows() {
        let mut app = app();
        app.add_observer(on_list_move);
        let list = app.world_mut().spawn(ListBox).id();
        let rows: Vec<Entity> = (0..3)
            .map(|_| app.world_mut().spawn((ListItem, ChildOf(list))).id())
            .collect();
        app.world_mut()
            .entity_mut(rows[1])
            .insert(bevy::ui::InteractionDisabled);
        let owner = app.world_mut().spawn(ListController { list }).id();
        let step = |app: &mut App, step| {
            app.world_mut().trigger(ListMove {
                entity: owner,
                step,
            });
            app.world_mut().flush();
            app.world().get::<ActiveDescendant>(list).unwrap().0
        };
        assert_eq!(step(&mut app, ListStep::Previous), Some(rows[2]));
        assert_eq!(step(&mut app, ListStep::Next), Some(rows[0]), "wraps");
        assert_eq!(step(&mut app, ListStep::Next), Some(rows[2]), "skips");
        assert_eq!(step(&mut app, ListStep::First), Some(rows[0]));
        assert_eq!(step(&mut app, ListStep::Last), Some(rows[2]));
    }

    #[test]
    fn accepting_a_row_disabled_since_it_was_chosen_does_nothing() {
        #[derive(Resource, Default)]
        struct Activated(Vec<Entity>);
        let mut app = app();
        app.init_resource::<Activated>()
            .add_observer(on_list_accept)
            .add_observer(|a: On<Activate>, mut log: ResMut<Activated>| log.0.push(a.entity));
        let list = app.world_mut().spawn(ListBox).id();
        let row = app.world_mut().spawn((ListItem, ChildOf(list))).id();
        app.world_mut()
            .entity_mut(list)
            .insert(ActiveDescendant(Some(row)));
        let owner = app.world_mut().spawn(ListController { list }).id();
        let accept = |app: &mut App| {
            app.world_mut().trigger(ListAccept { entity: owner });
            app.world_mut().flush();
        };
        accept(&mut app);
        assert_eq!(app.world().resource::<Activated>().0, [row]);
        app.world_mut()
            .entity_mut(row)
            .insert(bevy::ui::InteractionDisabled);
        accept(&mut app);
        assert_eq!(app.world().resource::<Activated>().0, [row], "not again");
    }

    #[test]
    fn a_hidden_popup_is_not_asked_to_close() {
        let (mut app, _, popup) = popup_app();
        app.world_mut().entity_mut(popup).insert(Visibility::Hidden);
        let elsewhere = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(elsewhere, FocusCause::Navigated);
        app.world_mut()
            .run_system_once(dismiss_on_escape_or_blur)
            .unwrap();
        assert!(app.world().resource::<Closes>().0.is_empty());
    }

    #[derive(Resource, Default)]
    struct Closes(Vec<Entity>);

    /// A popup under an editor, with close requests recorded at the popup.
    fn popup_app() -> (App, Entity, Entity) {
        let mut app = app();
        app.init_resource::<Closes>()
            .add_observer(dismiss_on_press_outside)
            .add_observer(|close: On<RequestClose>, mut closes: ResMut<Closes>| {
                if close.original_event_target() == close.event().source {
                    closes.0.push(close.event().source);
                }
            });
        let editor = app.world_mut().spawn(CodeEditor).id();
        let popup = app.world_mut().spawn((Dismiss, ChildOf(editor))).id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(editor, FocusCause::Navigated);
        app.world_mut()
            .run_system_once(dismiss_on_escape_or_blur)
            .unwrap();
        (app, editor, popup)
    }

    #[test]
    fn focus_leaving_the_owner_asks_the_popup_to_close() {
        let (mut app, _, popup) = popup_app();
        app.world_mut()
            .run_system_once(dismiss_on_escape_or_blur)
            .unwrap();
        assert!(app.world().resource::<Closes>().0.is_empty());
        let elsewhere = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(elsewhere, FocusCause::Navigated);
        app.world_mut()
            .run_system_once(dismiss_on_escape_or_blur)
            .unwrap();
        assert_eq!(app.world().resource::<Closes>().0, [popup]);
    }

    #[test]
    fn a_press_outside_asks_the_popup_to_close() {
        use bevy::picking::backend::HitData;
        use bevy::picking::pointer::{Location, PointerButton, PointerId};
        let (mut app, _, popup) = popup_app();
        let row = app.world_mut().spawn(ChildOf(popup)).id();
        let outside = app.world_mut().spawn_empty().id();
        let camera = app.world_mut().spawn_empty().id();
        let window = app.world_mut().spawn(bevy::window::Window::default()).id();
        let target = bevy::window::WindowRef::Entity(window)
            .normalize(None)
            .unwrap();
        let press = |app: &mut App, entity| {
            app.world_mut().trigger(PointerPress {
                entity,
                pointer: bevy::picking::events::Pointer::new(
                    PointerId::Mouse,
                    Location {
                        target: bevy::camera::NormalizedRenderTarget::Window(target),
                        position: Vec2::ZERO,
                    },
                ),
                button: PointerButton::Primary,
                hit: HitData::new(camera, 0.0, None, None),
                count: 1,
            });
            app.world_mut().flush();
        };
        press(&mut app, row);
        assert!(app.world().resource::<Closes>().0.is_empty(), "inside");
        press(&mut app, outside);
        assert_eq!(app.world().resource::<Closes>().0, [popup]);
    }
}
