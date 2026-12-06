//! Tempera-skinned renderer for the LSP popup data layer.

pub mod anchor;
pub mod chrome;
pub mod code_actions;
pub mod completion;
pub mod hover;
pub mod inline_decorations;
pub mod rename;
pub mod signature_help;

use bevy::prelude::*;

pub use anchor::{PopupAnchor, PopupPlacement};

/// Marker on every rendered popup chrome entity, inserted by
/// [`LspUiTemperaPlugin`] when reparenting a semantic `*PopupData` entity under
/// its owning editor.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct LspPopupRoot;

/// System set for the update systems that turn `*PopupData` components
/// into `Node` trees.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LspUiViewSet;

/// Adds the tempera-skinned popup renderer.
#[derive(Default)]
pub struct LspUiTemperaPlugin;

impl Plugin for LspUiTemperaPlugin {
    fn build(&self, app: &mut App) {
        // Code blocks in hover docs are highlighted with tree-sitter unless
        // the app inserted a highlighter already; one it inserts later
        // replaces this default.
        if !app
            .world()
            .contains_resource::<bevy_markdown::MarkdownHighlighter>()
        {
            app.insert_resource(bevy_markdown::MarkdownHighlighter(std::sync::Arc::new(
                bevy_markdown::tree_sitter::TreeSitterHighlighter::with_default_colors(),
            )));
        }

        use crate::lsp_ui::components::*;
        app.add_observer(reparent_on_add::<CompletionPopupData>);
        app.add_observer(reparent_on_add::<HoverPopupData>);
        app.add_observer(reparent_on_add::<SignatureHelpPopupData>);
        app.add_observer(reparent_on_add::<CodeActionsPopupData>);
        app.add_observer(reparent_on_add::<RenamePopupData>);

        app.init_resource::<InlineDecorationsTheme>();

        app.add_systems(
            Update,
            (
                completion::update_completion_popup
                    .after(crate::lsp_ui::sync::sync_completion_popup),
                hover::update_hover_popup.after(crate::lsp_ui::sync::sync_hover_popup),
                signature_help::update_signature_help_popup
                    .after(crate::lsp_ui::sync::sync_signature_help_popup),
                code_actions::update_code_actions_popup
                    .after(crate::lsp_ui::sync::sync_code_actions_popup),
                rename::update_rename_input.after(crate::lsp_ui::sync::sync_rename_input),
                inline_decorations::render_document_highlights
                    .before(bevy_instanced_text::TextViewRenderSystems),
            )
                .in_set(LspUiViewSet),
        );

        use crate::lsp_ui::{
            completion::LspCompletionPopup,
            lifecycle::{
                CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, RenameLifecycle,
                SignatureLifecycle,
            },
            state::{LspCodeActionsPopup, LspHoverPopup, LspRenamePopup, LspSignatureHelpPopup},
            systems::tick_popup_dismiss,
        };
        app.add_systems(
            Update,
            (
                tick_popup_dismiss::<HoverLifecycle, LspHoverPopup>,
                tick_popup_dismiss::<CompletionLifecycle, LspCompletionPopup>,
                tick_popup_dismiss::<SignatureLifecycle, LspSignatureHelpPopup>,
                tick_popup_dismiss::<CodeActionsLifecycle, LspCodeActionsPopup>,
                tick_popup_dismiss::<RenameLifecycle, LspRenamePopup>,
            )
                .before(LspUiViewSet),
        );
    }

    fn finish(&self, app: &mut App) {
        crate::plugin::require_plugin::<crate::ui_kit::BevscodePalettePlugin>(
            app,
            "LspUiTemperaPlugin",
            "`bevscode::ui_kit::BevscodePalettePlugin` (in `CodeEditorPlugins`)",
        );
        crate::plugin::require_plugin::<tempera::TemperaCorePlugin>(
            app,
            "LspUiTemperaPlugin",
            "`bevscode::deps::tempera::TemperaPlugins`",
        );
        crate::plugin::require_plugin::<bevy_markdown::BevyMarkdownPlugin>(
            app,
            "LspUiTemperaPlugin",
            "`bevy_markdown::BevyMarkdownPlugin`",
        );
    }
}

fn reparent_on_add<P: crate::lsp_ui::components::PopupData>(
    trigger: On<Add<P>>,
    mut commands: Commands,
    popups: Query<&P>,
) {
    let entity = trigger.entity;
    let Ok(data) = popups.get(entity) else {
        return;
    };
    commands
        .entity(entity)
        .insert((Node::default(), LspPopupRoot, ChildOf(data.editor())));
}
