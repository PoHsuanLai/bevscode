//! The editor's context menu: what it holds and what it does, not how it
//! looks.
//!
//! A right-click on an editor's text opens [`EditorContextMenu`] there,
//! first moving the caret to the clicked char unless the click is inside
//! the selection (as VS Code does: the commands act on the caret).
//! [`OpenContextMenu`] opens it at the caret, for a key. The entries are
//! [`EditorContextMenuEntries`]: the editor's Cut, Copy and Paste, and what
//! other plugins (the LSP adapter) and the app add, in groups.
//!
//! The app draws it with Bevy's `MenuPopup`: each item marked
//! [`ContextMenuItem`], whose `Activate` runs its entry on the editor, and
//! the popup under the editor, so the menu's `MenuEvent`s bubble to it
//! (`CloseAll` closes the menu, `FocusRoot` gives the editor focus back).

use bevy::ecs::change_detection::Tick;
use bevy::ecs::system::SystemId;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy::ui_widgets::{Activate, MenuAction, MenuEvent};
use bevy_instanced_text_editor::TextEditQueue;

use crate::input::mouse::hit_to_local_px;
use crate::input::EditorField;
use crate::settings::{EditorRenderView, Misc};
use crate::types::{CodeEditor, CursorState, SelectionState};

/// Where an editor's context menu is open.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
#[require(ShownContextMenuEntries)]
pub enum EditorContextMenu {
    #[default]
    Closed,
    /// At `at`, in the editor node's logical pixels; at the caret when
    /// `None` (opened from the keyboard).
    Open { at: Option<Vec2> },
}

impl EditorContextMenu {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open { .. })
    }
}

/// Open `entity`'s context menu at its caret.
#[derive(EntityEvent, Clone, Copy, Debug, Reflect)]
#[reflect(Event)]
pub struct OpenContextMenu {
    pub entity: Entity,
}

/// One entry of the editors' context menu.
#[derive(Clone, Debug)]
pub struct ContextMenuEntry {
    /// A stable name (`editor.copy`, `lsp.rename`), for an app to find the
    /// entry by: to show its keys, or take it out.
    pub id: &'static str,
    pub label: String,
    /// The keys bound to it, shown beside the label (the app's keymap
    /// knows them; entries come without).
    pub keys: Option<String>,
    /// Entries are shown by group, in ascending order, with a separator
    /// between groups; in the order added within one.
    pub group: u32,
    /// Run with the editor.
    pub action: SystemId<In<Entity>>,
    /// Whether an editor's menu shows the entry, asked with the editor each
    /// time the menu opens; always when `None`.
    pub when: Option<SystemId<In<Entity>, bool>>,
}

/// The entries of every editor's context menu.
#[derive(Resource, Default, Debug)]
pub struct EditorContextMenuEntries(pub Vec<ContextMenuEntry>);

impl EditorContextMenuEntries {
    /// The entries in menu order: by group, then as added.
    pub fn in_order(&self) -> Vec<(usize, &ContextMenuEntry)> {
        let mut entries: Vec<_> = self.0.iter().enumerate().collect();
        entries.sort_by_key(|(i, entry)| (entry.group, *i));
        entries
    }

    /// Show `keys` beside the entry `id`, if there is one.
    pub fn set_keys(&mut self, id: &str, keys: impl Into<String>) {
        if let Some(entry) = self.0.iter_mut().find(|e| e.id == id) {
            entry.keys = Some(keys.into());
        }
    }
}

/// The entries an editor's open menu shows, in menu order (indices into
/// [`EditorContextMenuEntries`]): those whose
/// [`when`](ContextMenuEntry::when) held as it opened. What a view draws.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct ShownContextMenuEntries(pub Vec<usize>);

/// The context menu's systems, in `PostUpdate`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextMenuSystems {
    /// Fills [`ShownContextMenuEntries`] for menus that opened, and closes
    /// one with nothing to show. Draw the menu after it; a system in
    /// `PostUpdate` that opens one runs before it.
    Entries,
}

/// The groups the built-in entries use.
pub mod groups {
    /// Navigation: go to definition, find references.
    pub const NAVIGATE: u32 = 10;
    /// Changes to the code: rename, format, code actions.
    pub const MODIFY: u32 = 20;
    /// Cut, copy, paste.
    pub const CLIPBOARD: u32 = 30;
}

/// Adding context menu entries on an [`App`].
pub trait ContextMenuAppExt {
    /// Add an entry to every editor's context menu, running `action` with
    /// the editor.
    fn add_context_menu_entry<M>(
        &mut self,
        id: &'static str,
        label: impl Into<String>,
        group: u32,
        action: impl IntoSystem<In<Entity>, (), M> + 'static,
    ) -> &mut Self;

    /// Show the entry `id` only in the menu of an editor `condition` holds
    /// for as the menu opens. Replaces the entry's condition, if it has one.
    fn show_context_menu_entry_when<M>(
        &mut self,
        id: &str,
        condition: impl IntoSystem<In<Entity>, bool, M> + 'static,
    ) -> &mut Self;
}

impl ContextMenuAppExt for App {
    fn add_context_menu_entry<M>(
        &mut self,
        id: &'static str,
        label: impl Into<String>,
        group: u32,
        action: impl IntoSystem<In<Entity>, (), M> + 'static,
    ) -> &mut Self {
        let action = self.world_mut().register_system(action);
        self.world_mut()
            .get_resource_or_init::<EditorContextMenuEntries>()
            .0
            .push(ContextMenuEntry {
                id,
                label: label.into(),
                keys: None,
                group,
                action,
                when: None,
            });
        self
    }

    fn show_context_menu_entry_when<M>(
        &mut self,
        id: &str,
        condition: impl IntoSystem<In<Entity>, bool, M> + 'static,
    ) -> &mut Self {
        let condition = self.world_mut().register_system(condition);
        let mut entries = self
            .world_mut()
            .get_resource_or_init::<EditorContextMenuEntries>();
        match entries.0.iter_mut().find(|e| e.id == id) {
            Some(entry) => entry.when = Some(condition),
            None => warn!("no context menu entry `{id}` to show conditionally"),
        }
        self
    }
}

/// An item of an editor's drawn context menu: entry `entry` (an index into
/// [`EditorContextMenuEntries`]) for `editor`.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct ContextMenuItem {
    pub editor: Entity,
    pub entry: usize,
}

impl EditorField for ContextMenuItem {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// A right-click on an editor opens its context menu at the pointer,
/// moving the caret to the clicked char first unless it's in the
/// selection.
pub fn open_context_menu_on_right_click(
    press: On<PointerPress>,
    mut editors: Query<
        (
            &mut EditorContextMenu,
            &mut SelectionState,
            &mut CursorState,
            EditorRenderView,
        ),
        With<CodeEditor>,
    >,
    mut focus: ResMut<InputFocus>,
) {
    if press.button != PointerButton::Secondary {
        return;
    }
    let editor = press.entity;
    let Ok((mut menu, mut selection, mut cursor, view)) = editors.get_mut(editor) else {
        return;
    };
    let Some(local) = hit_to_local_px(&press.hit, view.computed) else {
        return;
    };
    let clicked = bevy_instanced_text_editor::CharOffset(view.char_at(local));
    let in_selection = selection
        .selection_ranges()
        .iter()
        .any(|&(start, end)| start != end && (start..=end).contains(&clicked));
    if !in_selection {
        cursor.position = clicked;
        selection.apply_primary_cursor(&cursor);
    }
    focus.set(editor, FocusCause::Pressed);
    *menu = EditorContextMenu::Open { at: Some(local) };
}

/// [`OpenContextMenu`]: open the menu at the caret.
pub fn on_open_context_menu(
    open: On<OpenContextMenu>,
    mut menus: Query<&mut EditorContextMenu, With<CodeEditor>>,
) {
    if let Ok(mut menu) = menus.get_mut(open.entity) {
        *menu = EditorContextMenu::Open { at: None };
    }
}

/// An item's `Activate` runs its entry on the editor.
pub fn run_context_menu_item(
    activate: On<Activate>,
    items: Query<&ContextMenuItem>,
    entries: Res<EditorContextMenuEntries>,
    mut commands: Commands,
) {
    let Ok(item) = items.get(activate.entity) else {
        return;
    };
    if let Some(entry) = entries.0.get(item.entry) {
        commands.run_system_with(entry.action, item.editor);
    }
}

/// The menu's events reach its editor: `CloseAll` closes it, `FocusRoot`
/// gives the editor focus back.
pub fn on_context_menu_event(
    event: On<MenuEvent>,
    mut menus: Query<&mut EditorContextMenu, With<CodeEditor>>,
    mut commands: Commands,
) {
    let editor = event.event_target();
    let Ok(mut menu) = menus.get_mut(editor) else {
        return;
    };
    match event.action {
        MenuAction::CloseAll => {
            if menu.is_open() {
                *menu = EditorContextMenu::Closed;
            }
        }
        MenuAction::FocusRoot => crate::input::focus_after_input(&mut commands, editor),
        MenuAction::Open(_) | MenuAction::Toggle => {}
    }
}

/// Whether a menu needs its entries worked out: it opened (again), or the
/// entries changed while it is open.
fn menus_opened(
    changed: Query<&EditorContextMenu, Changed<EditorContextMenu>>,
    menus: Query<&EditorContextMenu>,
    entries: Res<EditorContextMenuEntries>,
) -> bool {
    changed.iter().any(EditorContextMenu::is_open)
        || entries.is_changed() && menus.iter().any(EditorContextMenu::is_open)
}

/// Ask each entry's condition for the editors whose menu opened.
fn work_out_entries(
    world: &mut World,
    menus: &mut QueryState<(Entity, Ref<EditorContextMenu>), With<CodeEditor>>,
    mut seen_entries: Local<Option<Tick>>,
) {
    // A menu already open keeps the list it opened with, unless the
    // entries themselves changed.
    let entries_changed = world
        .resource_ref::<EditorContextMenuEntries>()
        .last_changed();
    let relist_all = seen_entries.replace(entries_changed) != Some(entries_changed);
    let open: Vec<Entity> = menus
        .iter(world)
        .filter(|(_, menu)| menu.is_open() && (relist_all || menu.is_changed()))
        .map(|(editor, _)| editor)
        .collect();
    let entries: Vec<_> = world
        .resource::<EditorContextMenuEntries>()
        .in_order()
        .into_iter()
        .map(|(index, entry)| (index, entry.id, entry.when))
        .collect();
    for editor in open {
        let shown: Vec<usize> = entries
            .iter()
            .filter(|(_, id, when)| {
                when.is_none_or(|when| {
                    world.run_system_with(when, editor).unwrap_or_else(|err| {
                        warn!("context menu entry `{id}`'s condition: {err}");
                        false
                    })
                })
            })
            .map(|&(index, ..)| index)
            .collect();
        let Ok(mut editor) = world.get_entity_mut(editor) else {
            continue;
        };
        if shown.is_empty() {
            if let Some(mut menu) = editor.get_mut::<EditorContextMenu>() {
                *menu = EditorContextMenu::Closed;
            }
        }
        if let Some(mut entries) = editor.get_mut::<ShownContextMenuEntries>() {
            entries.set_if_neq(ShownContextMenuEntries(shown));
        }
    }
}

/// A condition for an entry that changes the text: the editor isn't
/// read-only.
pub fn is_editable(In(editor): In<Entity>, editors: Query<&Misc>) -> bool {
    editors.get(editor).is_ok_and(|misc| !misc.read_only)
}

fn clipboard(edit: TextEdit) -> impl Fn(In<Entity>, Query<&mut TextEditQueue>) {
    move |In(editor), mut queues| {
        if let Ok(mut queue) = queues.get_mut(editor) {
            queue.queue_edit(edit.clone());
        }
    }
}

/// The menu's behaviour, and the editor's own entries: Cut, Copy, Paste.
/// A key the menu doesn't take stays out of the editor (typing with the
/// menu open types nothing, as in VS Code), and a menu closed from outside
/// gives the editor focus back.
pub(crate) fn build(app: &mut App) {
    app.register_type::<EditorContextMenu>()
        .register_type::<ContextMenuItem>()
        .register_type::<OpenContextMenu>()
        .register_type::<ShownContextMenuEntries>()
        .init_resource::<EditorContextMenuEntries>()
        .add_systems(
            PostUpdate,
            work_out_entries
                .run_if(menus_opened)
                .in_set(ContextMenuSystems::Entries),
        )
        .add_observer(open_context_menu_on_right_click)
        .add_observer(on_open_context_menu)
        .add_observer(run_context_menu_item)
        .add_observer(on_context_menu_event)
        .add_observer(crate::input::keep_field_keys::<ContextMenuItem>)
        .add_observer(crate::input::refocus_editor_when_field_goes::<ContextMenuItem>);
    use groups::CLIPBOARD;
    app.add_context_menu_entry("editor.cut", "Cut", CLIPBOARD, clipboard(TextEdit::Cut))
        .add_context_menu_entry("editor.copy", "Copy", CLIPBOARD, clipboard(TextEdit::Copy))
        .add_context_menu_entry(
            "editor.paste",
            "Paste",
            CLIPBOARD,
            clipboard(TextEdit::Paste),
        )
        .show_context_menu_entry_when("editor.cut", is_editable)
        .show_context_menu_entry_when("editor.paste", is_editable);
}
