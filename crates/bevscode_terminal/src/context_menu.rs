//! A terminal's context menu: Copy, Paste and Select All, opened by a
//! right-click and drawn as an editor's is.

use bevscode::context_menu::{
    context_menu_node, spawn_context_menu, ContextMenuAnchor, ContextMenuEntryRow,
};
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, MenuAction, MenuEvent};
use bevy_code_editor::input::mouse::hit_to_local_px;
use bevy_code_editor::input::{
    focus_after_input, keep_field_keys, refocus_editor_when_field_goes, EditorField,
};
use bevy_instanced_text::{InstancedText, SelectionState};
use bevy_terminal_emulator::prelude::*;

/// What an item of a terminal's context menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum TerminalMenuAction {
    /// Copy the selection. Listed when there is one.
    Copy,
    /// Paste the clipboard. Listed for a terminal that takes input.
    Paste,
    /// Select everything, down to the last line with text.
    SelectAll,
}

/// An item of `terminal`'s context menu.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct TerminalMenuItem {
    pub terminal: Entity,
    pub action: TerminalMenuAction,
}

/// The terminal gets focus back as an editor does from its menu.
impl EditorField for TerminalMenuItem {
    fn editor(&self) -> Entity {
        self.terminal
    }
}

/// The copy and paste keys, as `bevy_terminal_emulator` binds them.
const KEYS: [&str; 2] = if cfg!(target_os = "macos") {
    ["Cmd+C", "Cmd+V"]
} else {
    ["Ctrl+Shift+C", "Ctrl+Shift+V"]
};

type MenuTerminal<'a> = (
    &'a ComputedNode,
    &'a SelectionState,
    Has<TerminalInput>,
    Option<&'a TextFont>,
);

fn open_on_right_click(
    press: On<PointerPress>,
    terminals: Query<MenuTerminal, With<TerminalView>>,
    open: Query<(Entity, &ChildOf), With<ContextMenuAnchor>>,
    mut commands: Commands,
) {
    if press.button != PointerButton::Secondary {
        return;
    }
    let terminal = press.entity;
    let Ok((computed, selection, takes_input, font)) = terminals.get(terminal) else {
        return;
    };
    let Some(at) = hit_to_local_px(&press.hit, computed) else {
        return;
    };
    close(terminal, &open, &mut commands);
    let row = |label: &str, keys: Option<&str>, group, action| ContextMenuEntryRow {
        label: label.into(),
        keys: keys.map(Into::into),
        group,
        item: TerminalMenuItem { terminal, action },
    };
    let [copy, paste] = KEYS;
    let rows = [
        selection
            .selections
            .primary()
            .has_selection()
            .then(|| row("Copy", Some(copy), 0, TerminalMenuAction::Copy)),
        takes_input.then(|| row("Paste", Some(paste), 0, TerminalMenuAction::Paste)),
        Some(row("Select All", None, 1, TerminalMenuAction::SelectAll)),
    ];
    let font = font.map(|f| f.font.clone()).unwrap_or_default();
    let anchor = spawn_context_menu(&mut commands, terminal, rows.into_iter().flatten(), font);
    commands
        .entity(anchor)
        .insert(context_menu_node(at, computed));
}

fn close(
    terminal: Entity,
    open: &Query<(Entity, &ChildOf), With<ContextMenuAnchor>>,
    commands: &mut Commands,
) {
    for (anchor, _) in open.iter().filter(|(_, of)| of.parent() == terminal) {
        commands.entity(anchor).try_despawn();
    }
}

fn run_item(
    activate: On<Activate>,
    items: Query<&TerminalMenuItem>,
    mut terminals: Query<(&InstancedText<String>, &mut SelectionState)>,
    mut commands: Commands,
) {
    let Ok(&TerminalMenuItem { terminal, action }) = items.get(activate.entity) else {
        return;
    };
    match action {
        TerminalMenuAction::Copy => commands.trigger(TerminalCopySelection { entity: terminal }),
        TerminalMenuAction::Paste => commands.trigger(TerminalPasteClipboard { entity: terminal }),
        TerminalMenuAction::SelectAll => {
            if let Ok((text, mut selection)) = terminals.get_mut(terminal) {
                // The grid's rows are blank below the output.
                let end = text.trim_end().chars().count();
                selection.selections.set_selection(end, 0usize);
            }
        }
    }
}

fn on_menu_event(
    event: On<MenuEvent>,
    terminals: Query<(), With<TerminalView>>,
    open: Query<(Entity, &ChildOf), With<ContextMenuAnchor>>,
    mut commands: Commands,
) {
    let terminal = event.event_target();
    if !terminals.contains(terminal) {
        return;
    }
    match event.action {
        MenuAction::CloseAll => close(terminal, &open, &mut commands),
        MenuAction::FocusRoot => focus_after_input(&mut commands, terminal),
        MenuAction::Open(_) | MenuAction::Toggle => {}
    }
}

pub(crate) fn build(app: &mut App) {
    app.register_type::<TerminalMenuItem>()
        .register_type::<TerminalMenuAction>()
        .add_observer(open_on_right_click)
        .add_observer(run_item)
        .add_observer(on_menu_event)
        // Typing with the menu open types nothing, as in an editor's.
        .add_observer(keep_field_keys::<TerminalMenuItem>)
        .add_observer(refocus_editor_when_field_goes::<TerminalMenuItem>);
}
