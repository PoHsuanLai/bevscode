//! Typed events for the IDE half of [`super::EditorAction`]. The editing
//! half is queued on the editor as `TextEdit` / `CodeEdit` commands instead.

use bevy::prelude::*;

macro_rules! action_event {
    ($($name:ident),* $(,)?) => {
        $(
            #[derive(Message, Clone, Copy, Debug, Default, Reflect)]
            #[reflect(Clone, Debug, Default)]
            pub struct $name;
        )*
    };
}

action_event!(GotoLineRequested);

// Notifications of a command bevscode queued or saw queued, for its own
// follow-ups (syntax-highlighted copy).
action_event!(CopyRequested);

action_event!(
    RequestCompletionRequested,
    GotoDefinitionRequested,
    RenameSymbolRequested,
);

action_event!(
    AddCursorAtNextOccurrenceRequested,
    AddCursorAboveRequested,
    AddCursorBelowRequested,
    ClearSecondaryCursorsRequested,
);

action_event!(
    ToggleFoldRequested,
    FoldRequested,
    UnfoldRequested,
    FoldAllRequested,
    UnfoldAllRequested,
);
