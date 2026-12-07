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
use crate::settings::EditorRenderView;
use crate::types::{CodeEditor, CursorState, SelectionState};

/// Where an editor's context menu is open.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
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
            });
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
        .init_resource::<EditorContextMenuEntries>()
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
        );
}
