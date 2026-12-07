//! Hover: handle hover responses into popup state.

use bevy::prelude::*;
use lsp_types::MarkupKind;

use bevy_code_editor::diagnostics::{Diagnostic, Diagnostics};
use bevy_code_editor::types::CodeEditor;

use super::super::state::{HoverContentView, HoverLifecycle, LspHoverPopup};
use bevy_lsp::LspHoverResponse;

/// Show the server's answer with the diagnostics under the pointer, or
/// hide the popup when there is neither (an empty card is all a view could
/// draw).
pub fn on_lsp_hover(
    trigger: On<LspHoverResponse>,
    mut query: Query<
        (
            &mut LspHoverPopup,
            &mut HoverLifecycle,
            Option<&Diagnostics>,
        ),
        With<CodeEditor>,
    >,
) {
    let ev = trigger.event();
    let Ok((mut hover_state, mut hover_lifecycle, diagnostics)) = query.get_mut(ev.entity) else {
        return;
    };
    if !hover_lifecycle.accept_response(ev.id) {
        return;
    }
    let at = hover_state.trigger_char_index.0;
    let covering: Vec<Diagnostic> = diagnostics
        .into_iter()
        .flat_map(|all| all.iter())
        .filter(|d| covers(d, at))
        .cloned()
        .collect();
    let mut view = match &ev.hover {
        Some(hover) => HoverContentView::from(hover.clone()),
        None => HoverContentView {
            content: String::new(),
            kind: MarkupKind::PlainText,
            range: None,
            diagnostics: Vec::new(),
        },
    };
    if view.content.trim().is_empty() {
        view.content.clear();
    }
    if view.content.is_empty() && covering.is_empty() {
        hover_state.hide();
        hover_lifecycle.hot_zone = None;
        return;
    }
    hover_lifecycle.hot_zone = view.range;
    view.diagnostics = covering;
    hover_state.show(view);
}

/// Whether the pointer at char `at` is on `diagnostic` (a point diagnostic
/// covers the char it marks).
fn covers(diagnostic: &Diagnostic, at: usize) -> bool {
    let range = &diagnostic.range;
    range.contains(&at) || (range.is_empty() && range.start == at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_code_editor::diagnostics::Severity;
    use bevy_lsp::HoverContent;

    fn answer(app: &mut App, editor: Entity, hover: Option<&str>) {
        let id = app
            .world_mut()
            .get_mut::<HoverLifecycle>(editor)
            .unwrap()
            .new_request();
        app.world_mut().trigger(LspHoverResponse {
            entity: editor,
            id,
            hover: hover.map(|content| HoverContent {
                content: content.into(),
                kind: MarkupKind::Markdown,
                range: None,
            }),
        });
    }

    fn app_with(diagnostics: Vec<Diagnostic>) -> (App, Entity) {
        let mut app = App::new();
        app.add_observer(on_lsp_hover);
        let mut popup = LspHoverPopup::default();
        popup.trigger_char_index.0 = 4;
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                popup,
                HoverLifecycle::default(),
                Diagnostics(diagnostics),
            ))
            .id();
        (app, editor)
    }

    /// No answer and nothing under the pointer: hidden, where it used to
    /// show an empty card that stayed open.
    #[test]
    fn an_empty_answer_hides_the_hover() {
        for hover in [None, Some(""), Some("  \n")] {
            let (mut app, editor) = app_with(Vec::new());
            app.world_mut()
                .get_mut::<LspHoverPopup>(editor)
                .unwrap()
                .show(HoverContentView {
                    content: "old".into(),
                    kind: MarkupKind::PlainText,
                    range: None,
                    diagnostics: Vec::new(),
                });
            answer(&mut app, editor, hover);
            assert!(
                !app.world()
                    .get::<LspHoverPopup>(editor)
                    .unwrap()
                    .is_visible(),
                "{hover:?}"
            );
        }
    }

    /// The diagnostics under the pointer show, with or without an answer.
    #[test]
    fn the_diagnostics_under_the_pointer_show() {
        let under = Diagnostic {
            range: 2..6,
            severity: Severity::Error,
            message: "mismatched types".into(),
            ..default()
        };
        let elsewhere = Diagnostic {
            range: 10..12,
            ..under.clone()
        };
        let (mut app, editor) = app_with(vec![under.clone(), elsewhere]);
        answer(&mut app, editor, None);
        let popup = app.world().get::<LspHoverPopup>(editor).unwrap();
        let shown = popup.display.as_ref().expect("shown");
        assert_eq!(shown.diagnostics, std::slice::from_ref(&under));
        assert!(shown.content.is_empty());

        answer(&mut app, editor, Some("fn f()"));
        let popup = app.world().get::<LspHoverPopup>(editor).unwrap();
        let shown = popup.display.as_ref().unwrap();
        assert_eq!(
            (shown.content.as_str(), shown.diagnostics.len()),
            ("fn f()", 1)
        );
    }
}
