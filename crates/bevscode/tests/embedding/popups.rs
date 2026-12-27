//! The popup views (`lsp` feature): each adapter popup state draws a card
//! under a text anchor on its editor, rebuilt only when what it shows
//! changes, and clicks on rows become the adapter's commands.

use bevscode::popups::{PopupCard, PopupRow};
use bevscode::{ThemedBackground, ThemedMarkdown, ThemedText};
use bevy::feathers::tokens::{LISTROW_BG_SELECTED, TEXT_DIM, TEXT_MAIN};
use bevy::picking::backend::HitData;
use bevy::picking::events::{
    Pointer, PointerClick, PointerEnter, PointerLeave, PointerOut, PointerPress, PointerScroll,
};
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::popover::Popover;
use bevy::ui_widgets::TextInput;
use bevy_code_editor::completion::{CompletionEntry, CompletionMenu, CompletionSource};
use bevy_code_editor::input::commands::ApplyCompletion;
use bevy_code_editor::popup::TextAnchor;
use bevy_code_editor::prelude::{CodeEditor, CursorState};
use bevy_code_editor_lsp::commands::ApplyCodeAction;
use bevy_code_editor_lsp::lsp_ui::state::HoverContentView;
use bevy_code_editor_lsp::lsp_ui::{
    CodeActionOrCommand, HoverLifecycle, LspCodeActionsPopup, LspHoverPopup, LspPopupsPresented,
    LspRenamePopup, LspSignatureHelpPopup, RenameField,
};
use bevy_code_editor_lsp::settings::LspConfig;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_markdown::MarkdownSource;
use lsp_types::{Command, MarkupKind, ParameterInformation, ParameterLabel, SignatureInformation};

fn app() -> App {
    let mut app = super::app(bevscode::dark_theme());
    // Pointer events bubble through `PointerTraversal`, which reads
    // `Option<&Window>`: with `Window` never registered (no window plugin)
    // the read fails and an event stops where it was triggered, so a test
    // of what a card keeps from the editor would pass without bubbling.
    app.world_mut().register_component::<Window>();
    app
}

fn editor(app: &mut App) -> Entity {
    app.world_mut().spawn(CodeEditor).id()
}

/// The text anchors under `editor`, and the card under each.
pub(super) fn cards(app: &mut App, editor: Entity) -> Vec<(Entity, Entity)> {
    let world = app.world_mut();
    let mut anchors = world.query::<(Entity, &TextAnchor, &ChildOf)>();
    let anchors: Vec<Entity> = anchors
        .iter(world)
        .filter(|(_, _, child_of)| child_of.parent() == editor)
        .map(|(e, ..)| e)
        .collect();
    anchors
        .into_iter()
        .map(|anchor| {
            let frame = world.get::<Children>(anchor).expect("a frame")[0];
            let card = world
                .get::<Children>(frame)
                .expect("a card")
                .iter()
                .find(|c| world.get::<PopupCard>(*c).is_some())
                .expect("a card");
            (anchor, card)
        })
        .collect()
}

pub(super) fn the_card(app: &mut App, editor: Entity) -> (Entity, Entity) {
    let cards = cards(app, editor);
    assert_eq!(cards.len(), 1, "one popup shown");
    cards[0]
}

/// The rows under `card`, in order.
fn rows(app: &App, card: Entity) -> Vec<(Entity, usize)> {
    let world = app.world();
    world
        .get::<Children>(card)
        .map(|c| c.iter().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| world.get::<PopupRow>(row).map(|r| (row, r.index)))
        .collect()
}

/// The text of every `Text` and `TextSpan` under `root`.
fn texts(app: &App, root: Entity) -> Vec<String> {
    let world = app.world();
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if let Some(text) = world.get::<Text>(entity) {
            if !text.0.is_empty() {
                out.push(text.0.clone());
            }
        }
        if let Some(span) = world.get::<TextSpan>(entity) {
            out.push(span.0.clone());
        }
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter().rev());
        }
    }
    out
}

fn is_selected(app: &App, row: Entity) -> bool {
    app.world()
        .get::<ThemedBackground>(row)
        .is_some_and(|b| b.token == LISTROW_BG_SELECTED)
}

fn pointer() -> Pointer {
    // Any target: the views read only the button.
    let target = bevy::window::WindowRef::Primary
        .normalize(Some(Entity::PLACEHOLDER))
        .unwrap();
    Pointer::new(
        PointerId::Mouse,
        Location {
            target: bevy::camera::NormalizedRenderTarget::Window(target),
            position: Vec2::ZERO,
        },
    )
}

fn hit() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

fn click(app: &mut App, entity: Entity) {
    app.world_mut().trigger(PointerClick {
        entity,
        pointer: pointer(),
        button: PointerButton::Primary,
        hit: hit(),
        duration: std::time::Duration::ZERO,
        count: 1,
    });
    app.world_mut().flush();
}

fn code_actions(titles: &[&str], selected_index: usize) -> LspCodeActionsPopup {
    LspCodeActionsPopup {
        actions: titles
            .iter()
            .map(|title| {
                CodeActionOrCommand::Command(Command {
                    title: (*title).into(),
                    command: "noop".into(),
                    arguments: None,
                })
            })
            .collect(),
        selected_index,
        anchor: Some(3),
        ..default()
    }
}

#[test]
fn the_views_take_the_popup_keys() {
    let app = app();
    assert!(app.world().contains_resource::<LspPopupsPresented>());
}

#[test]
fn code_actions_show_at_their_anchor_and_close() {
    let mut app = app();
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["Import", "Inline"], 1));
    app.update();
    let (anchor, card) = the_card(&mut app, editor);
    assert_eq!(app.world().get::<TextAnchor>(anchor).unwrap().offset, 3);
    let frame = app.world().get::<ChildOf>(card).unwrap().parent();
    assert!(app.world().get::<Popover>(frame).is_some());
    let rows = rows(&app, card);
    assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [0, 1]);
    assert!(!is_selected(&app, rows[0].0));
    assert!(is_selected(&app, rows[1].0), "the selected action");
    assert_eq!(texts(&app, card), ["Import", "Inline"]);

    app.world_mut()
        .get_mut::<LspCodeActionsPopup>(editor)
        .unwrap()
        .dismiss();
    app.update();
    assert!(cards(&mut app, editor).is_empty());
    assert!(app.world().get_entity(anchor).is_err(), "anchor despawned");
}

fn action(title: &str, kind: &str) -> CodeActionOrCommand {
    CodeActionOrCommand::Action(Box::new(lsp_types::CodeAction {
        title: title.into(),
        kind: Some(lsp_types::CodeActionKind::from(kind.to_string())),
        ..default()
    }))
}

/// 32e: code actions of more than one kind are headed by group, as VS
/// Code's light bulb menu; the headings aren't rows.
#[test]
fn code_actions_are_headed_by_kind() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut actions = vec![
        action("Extract into variable", "refactor.extract"),
        action("Add missing import", "quickfix"),
        action("Organize imports", "source.organizeImports"),
    ];
    bevy_code_editor_lsp::lsp_ui::group_code_actions(&mut actions);
    app.world_mut()
        .entity_mut(editor)
        .insert(LspCodeActionsPopup {
            actions,
            anchor: Some(0),
            ..default()
        });
    app.update();
    let (_, card) = the_card(&mut app, editor);
    assert_eq!(
        texts(&app, card),
        [
            "Quick Fix",
            "Add missing import",
            "Refactor",
            "Extract into variable",
            "Source Action",
            "Organize imports"
        ]
    );
    assert_eq!(
        rows(&app, card).iter().map(|r| r.1).collect::<Vec<_>>(),
        [0, 1, 2]
    );

    // One kind: no heading.
    app.world_mut()
        .entity_mut(editor)
        .insert(LspCodeActionsPopup {
            actions: vec![action("Add missing import", "quickfix")],
            anchor: Some(0),
            ..default()
        });
    app.update();
    let (_, card) = the_card(&mut app, editor);
    assert_eq!(texts(&app, card), ["Add missing import"]);
}

#[test]
fn clicking_a_row_applies_it_and_a_press_stays_off_the_editor() {
    #[derive(Resource, Default)]
    struct Seen {
        applied: Vec<usize>,
        editor_presses: usize,
    }
    let mut app = app();
    app.init_resource::<Seen>()
        .add_observer(|a: On<ApplyCodeAction>, mut seen: ResMut<Seen>| seen.applied.push(a.index));
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["A", "B", "C"], 0))
        .observe(|_: On<PointerPress>, mut seen: ResMut<Seen>| seen.editor_presses += 1);
    app.update();
    let (_, card) = the_card(&mut app, editor);
    let row = rows(&app, card)[2].0;
    click(&mut app, row);
    assert_eq!(app.world().resource::<Seen>().applied, [2]);

    app.world_mut().trigger(PointerPress {
        entity: row,
        pointer: pointer(),
        button: PointerButton::Primary,
        hit: hit(),
        count: 1,
    });
    app.world_mut().flush();
    assert_eq!(app.world().resource::<Seen>().editor_presses, 0);
}

fn entry(label: &str) -> CompletionEntry {
    CompletionEntry {
        label: label.into(),
        detail: Some(format!("{label}: i32")),
        ..default()
    }
}

#[test]
fn completion_shows_a_screenful_from_its_scroll_and_applies_by_position() {
    #[derive(Resource, Default)]
    struct Applied(Vec<usize>);
    let mut app = app();
    app.init_resource::<Applied>().add_observer(
        |a: On<ApplyCompletion>, mut seen: ResMut<Applied>| seen.0.push(a.item_index),
    );
    let editor = editor(&mut app);
    let mut config = LspConfig::default();
    config.completion.max_items = 3;
    let mut menu = CompletionMenu::default();
    let buffer = RopeBuffer::new("let a = b");
    menu.open(&buffer, 8, 9);
    let mut entries = ["b1", "b2", "b3", "b4", "b5"].map(entry).to_vec();
    entries[2].label_detail = Some("(as Clone)".into());
    menu.set_entries(CompletionSource::Words, entries, false, None);
    // Select the fifth: the list scrolls so it's on screen.
    menu.select(4, 3);
    app.world_mut().entity_mut(editor).insert((config, menu));
    app.update();

    let (anchor, card) = the_card(&mut app, editor);
    assert_eq!(app.world().get::<TextAnchor>(anchor).unwrap().offset, 8);
    let rows = rows(&app, card);
    assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [2, 3, 4]);
    assert!(is_selected(&app, rows[2].0));
    assert_eq!(
        texts(&app, card),
        [
            "b3",
            "(as Clone)",
            "b3: i32",
            "b4",
            "b4: i32",
            "b5",
            "b5: i32"
        ]
    );
    // The label's detail, dimmed right after it; the entry's detail,
    // dimmed at the row's end.
    let children = |e: Entity| app.world().get::<Children>(e).unwrap().to_vec();
    let label = children(rows[0].0)[0];
    let after_label = children(label)[0];
    let detail = children(children(rows[0].0)[1])[0];
    for dim in [after_label, detail] {
        assert_eq!(app.world().get::<ThemedText>(dim).unwrap().token, TEXT_DIM);
    }

    click(&mut app, rows[1].0);
    assert_eq!(app.world().resource::<Applied>().0, [3]);
}

fn wheel(app: &mut App, entity: Entity, unit: bevy::input::mouse::MouseScrollUnit, y: f32) {
    app.world_mut().trigger(PointerScroll {
        entity,
        pointer: pointer(),
        unit,
        x: 0.0,
        y,
        hit: hit(),
        phase: bevy::input::touch::TouchPhase::Moved,
    });
    app.world_mut().flush();
}

/// The card holds only the rows on screen, so the wheel used to do
/// nothing over a long list; it scrolls the list now, and leaves the
/// selection be.
#[test]
fn the_wheel_scrolls_a_long_completion_list() {
    use bevy::input::mouse::MouseScrollUnit;
    let mut app = app();
    let editor = editor(&mut app);
    let mut config = LspConfig::default();
    config.completion.max_items = 3;
    let mut menu = CompletionMenu::default();
    let buffer = RopeBuffer::new("let a = b");
    menu.open(&buffer, 8, 9);
    let entries = ["b1", "b2", "b3", "b4", "b5", "b6"].map(entry).to_vec();
    menu.set_entries(CompletionSource::Words, entries, false, None);
    app.world_mut().entity_mut(editor).insert((config, menu));
    app.update();
    let first_row = |app: &mut App| {
        let (_, card) = the_card(app, editor);
        rows(app, card)[0]
    };

    let (row, _) = first_row(&mut app);
    wheel(&mut app, row, MouseScrollUnit::Line, -2.0);
    app.update();
    assert_eq!(first_row(&mut app).1, 2);
    let menu = app.world().get::<CompletionMenu>(editor).unwrap();
    assert_eq!(menu.active(), 0);

    // Past the end it stops at the last screenful.
    let (row, _) = first_row(&mut app);
    wheel(&mut app, row, MouseScrollUnit::Line, -5.0);
    app.update();
    assert_eq!(first_row(&mut app).1, 3);

    // A trackpad's small pixel deltas add up to a row.
    for _ in 0..3 {
        let (row, _) = first_row(&mut app);
        wheel(&mut app, row, MouseScrollUnit::Pixel, 8.0);
    }
    app.update();
    assert_eq!(first_row(&mut app).1, 2);
}

pub(super) fn hover(content: &str, kind: MarkupKind) -> HoverContentView {
    HoverContentView {
        content: content.into(),
        kind,
        range: None,
        diagnostics: Vec::new(),
    }
}

fn markdown_view(app: &App, card: Entity) -> Entity {
    let world = app.world();
    let children = world.get::<Children>(card).unwrap();
    children
        .iter()
        .find(|&c| world.get::<MarkdownSource>(c).is_some())
        .expect("a markdown view")
}

/// A markdown hover has a button, there while the pointer is on the card,
/// that copies it as it reads.
#[test]
fn a_markdown_hover_is_copied_by_its_button() {
    use bevscode::popups::{CopyHoverButton, HoverCopied};
    #[derive(Resource, Default)]
    struct Copied(Vec<HoverCopied>);

    let mut app = app();
    // The click would overwrite the clipboard of whoever runs the tests.
    app.world_mut()
        .remove_resource::<bevy::clipboard::Clipboard>();
    app.init_resource::<Copied>().add_observer(
        |copied: On<HoverCopied>, mut seen: ResMut<Copied>| seen.0.push(copied.clone()),
    );
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover(
        "```rust\nfn f()\n```\n\nCalls **g**.",
        MarkupKind::Markdown,
    ));
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    app.update();
    let mut buttons = app
        .world_mut()
        .query_filtered::<Entity, With<CopyHoverButton>>();
    let button = buttons.single(app.world()).unwrap();
    let visibility = |app: &App| *app.world().get::<Visibility>(button).unwrap();
    assert_eq!(visibility(&app), Visibility::Hidden);
    app.world_mut()
        .get_mut::<HoverLifecycle>(editor)
        .unwrap()
        .pointer_in_popup = true;
    app.update();
    assert_eq!(visibility(&app), Visibility::Inherited);

    // It stays put as the card scrolls, beside the text rather than over it.
    let (_, card) = the_card(&mut app, editor);
    let world = app.world();
    assert_eq!(world.get::<ChildOf>(button).unwrap().parent(), card);
    assert!(world.get::<IgnoreScroll>(button).unwrap().y);
    let (Val::Px(room), Val::Px(width)) = (
        world.get::<Node>(card).unwrap().padding.right,
        world.get::<Node>(button).unwrap().width,
    ) else {
        panic!("pixels")
    };
    assert!(room > width, "{room} for a button of {width}");

    app.world_mut()
        .trigger(bevy::ui_widgets::Activate { entity: button });
    app.world_mut().flush();
    let text = "fn f()\n\nCalls g.".to_string();
    assert_eq!(
        app.world().resource::<Copied>().0,
        [HoverCopied {
            entity: editor,
            text
        }]
    );
    // With no clipboard nothing was copied, and it doesn't say so.
    assert_eq!(texts(&app, button), ["Copy"]);

    // Once it has said "Copied", it offers again when the pointer is back.
    let label = app.world().get::<Children>(button).unwrap()[0];
    app.world_mut().get_mut::<Text>(label).unwrap().0 = "Copied".into();
    app.update();
    assert_eq!(texts(&app, button), ["Copied"]);
    app.world_mut()
        .get_mut::<HoverLifecycle>(editor)
        .unwrap()
        .pointer_in_popup = false;
    app.update();
    assert_eq!(texts(&app, button), ["Copy"]);

    // Nothing to copy: no button.
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(hover("---", MarkupKind::Markdown));
    app.update();
    assert_eq!(buttons.iter(app.world()).count(), 0);
}

#[test]
fn a_hover_card_is_markdown_and_rebuilt_only_for_new_content() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover("**fn** f()", MarkupKind::Markdown));
    popup.trigger_char_index.0 = 5;
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    app.update();
    let (anchor, card) = the_card(&mut app, editor);
    assert_eq!(app.world().get::<TextAnchor>(anchor).unwrap().offset, 5);
    let view = markdown_view(&app, card);
    assert_eq!(
        app.world().get::<MarkdownSource>(view).unwrap().0,
        "**fn** f()"
    );
    assert!(app.world().get::<ThemedMarkdown>(view).is_some());

    // The pointer moving changes the state but not what it shows.
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .last_pointer_pos = Some(Vec2::new(40.0, 2.0));
    app.update();
    assert_eq!(the_card(&mut app, editor).1, card, "the same card");

    // New content: a new card, plain text this time.
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(hover("f() -> i32", MarkupKind::PlainText));
    app.update();
    let (same_anchor, new_card) = the_card(&mut app, editor);
    assert_eq!(same_anchor, anchor);
    assert_ne!(new_card, card);
    assert!(app.world().get_entity(card).is_err(), "old card despawned");
    assert_eq!(texts(&app, new_card), ["f() -> i32"]);
}

/// A hover with nothing to show opens no card; one with only the
/// diagnostics under the pointer shows them, and with an answer too, the
/// diagnostics come first.
#[test]
fn a_hover_card_shows_the_diagnostics_under_the_pointer() {
    use bevy_code_editor::diagnostics::{Diagnostic, Severity};
    let mut app = app();
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover("", MarkupKind::PlainText));
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    app.update();
    assert!(cards(&mut app, editor).is_empty(), "nothing to show");

    let mut shown = hover("", MarkupKind::PlainText);
    shown.diagnostics = vec![Diagnostic {
        range: 0..3,
        severity: Severity::Error,
        message: "mismatched types".into(),
        source: Some("rustc".into()),
        code: Some("E0308".into()),
    }];
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(shown.clone());
    app.update();
    let (_, card) = the_card(&mut app, editor);
    assert_eq!(texts(&app, card), ["mismatched types rustc(E0308)"]);

    shown.content = "fn f()".into();
    app.world_mut()
        .get_mut::<LspHoverPopup>(editor)
        .unwrap()
        .show(shown);
    app.update();
    let (_, card) = the_card(&mut app, editor);
    assert_eq!(
        texts(&app, card),
        ["mismatched types rustc(E0308)", "fn f()"]
    );
}

/// The markdown view builds its text under the card, so the card isn't an
/// empty box (the app once lacked the markdown plugin).
#[test]
fn a_markdown_hover_builds_its_text() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover("**fn** f()", MarkupKind::Markdown));
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    for _ in 0..3 {
        app.update();
    }
    let (_, card) = the_card(&mut app, editor);
    let all = texts(&app, card).concat();
    assert!(all.contains("fn") && all.contains("f()"), "{all:?}");
}

/// A hover's code blocks sit on the card, unboxed, through the theme sync
/// (which owns `MarkdownColors` and used to put the box back).
#[test]
fn a_hover_draws_code_blocks_without_a_box() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover("```rust\nfn f()\n```", MarkupKind::Markdown));
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    for _ in 0..3 {
        app.update();
    }
    let (_, card) = the_card(&mut app, editor);
    let world = app.world();
    let markdown = markdown_view(&app, card);
    let colors = world
        .get::<bevy_markdown::MarkdownColors>(markdown)
        .unwrap();
    assert_eq!(
        (colors.code_bg, colors.code_border),
        (Some(Color::NONE), Some(Color::NONE))
    );
}

#[test]
fn the_pointer_on_a_hover_card_keeps_it_open() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut popup = LspHoverPopup::default();
    popup.show(hover("doc", MarkupKind::PlainText));
    app.world_mut()
        .entity_mut(editor)
        .insert((popup, HoverLifecycle::default()));
    app.update();
    let (_, card) = the_card(&mut app, editor);
    let text = app.world().get::<Children>(card).unwrap()[0];
    let in_popup = |app: &App| {
        app.world()
            .get::<HoverLifecycle>(editor)
            .unwrap()
            .pointer_in_popup
    };
    app.world_mut().trigger(PointerEnter {
        entity: card,
        pointer: pointer(),
        hit: hit(),
        is_in_bounds: true,
    });
    app.world_mut().flush();
    assert!(in_popup(&app));
    // Moving from the text onto the card's padding: out of the text, which
    // bubbles to the card, but still on the card.
    app.world_mut().trigger(PointerOut {
        entity: text,
        pointer: pointer(),
        hit: hit(),
    });
    app.world_mut().flush();
    assert!(in_popup(&app), "still on the card");
    app.world_mut().trigger(PointerLeave {
        entity: card,
        pointer: pointer(),
        hit: hit(),
        was_in_bounds: true,
    });
    app.world_mut().flush();
    assert!(!in_popup(&app));
}

#[test]
fn a_new_selection_restyles_the_rows_without_rebuilding_them() {
    let mut app = app();
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["A", "B"], 0));
    app.update();
    let (_, card) = the_card(&mut app, editor);
    let before = rows(&app, card);
    app.world_mut()
        .get_mut::<LspCodeActionsPopup>(editor)
        .unwrap()
        .selected_index = 1;
    app.update();
    let (_, same_card) = the_card(&mut app, editor);
    assert_eq!(same_card, card, "the same card");
    let after = rows(&app, card);
    assert_eq!(after, before, "the same rows");
    assert!(!is_selected(&app, after[0].0));
    assert!(is_selected(&app, after[1].0));
    assert_eq!(
        app.world().get::<BackgroundColor>(after[0].0).unwrap().0,
        Color::NONE,
        "the old selection's colour is cleared"
    );
}

#[test]
fn the_wheel_over_a_card_stays_off_the_editor() {
    #[derive(Resource, Default)]
    struct EditorScrolls(usize);
    let mut app = app();
    app.init_resource::<EditorScrolls>();
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["A"], 0))
        .observe(|_: On<PointerScroll>, mut seen: ResMut<EditorScrolls>| seen.0 += 1);
    app.update();
    let (_, card) = the_card(&mut app, editor);
    let row = rows(&app, card)[0].0;
    app.world_mut().trigger(PointerScroll {
        entity: row,
        pointer: pointer(),
        unit: bevy::input::mouse::MouseScrollUnit::Line,
        x: 0.0,
        y: -3.0,
        hit: hit(),
        phase: bevy::input::touch::TouchPhase::Moved,
    });
    app.world_mut().flush();
    assert_eq!(app.world().resource::<EditorScrolls>().0, 0);
    // Content that fits doesn't scroll.
    assert_eq!(app.world().get::<ScrollPosition>(card).unwrap().y, 0.0);
}

#[test]
fn signature_help_emphasises_the_active_parameter() {
    let mut app = app();
    let editor = editor(&mut app);
    let signature = SignatureInformation {
        label: "fn f(a: i32, b: u8)".into(),
        documentation: None,
        parameters: Some(vec![
            ParameterInformation {
                label: ParameterLabel::Simple("a: i32".into()),
                documentation: None,
            },
            ParameterInformation {
                label: ParameterLabel::Simple("b: u8".into()),
                documentation: None,
            },
        ]),
        active_parameter: None,
    };
    app.world_mut()
        .entity_mut(editor)
        .insert(LspSignatureHelpPopup {
            signatures: vec![signature],
            active_parameter: 1,
            anchor: Some(4),
            ..default()
        });
    app.update();
    let (_, card) = the_card(&mut app, editor);
    assert_eq!(texts(&app, card), ["fn f(a: i32, ", "b: u8", ")"]);
    let text = app.world().get::<Children>(card).unwrap()[0];
    let spans: Vec<Entity> = app.world().get::<Children>(text).unwrap().iter().collect();
    let token = |e: Entity| app.world().get::<ThemedText>(e).unwrap().token.clone();
    assert_eq!(token(spans[0]), TEXT_DIM);
    assert_eq!(token(spans[1]), TEXT_MAIN);
    assert_eq!(token(spans[2]), TEXT_DIM);
}

/// The rename card holds Bevy's text input, with the current name, marked
/// for the adapter's rename field; typing (the field's) doesn't rebuild it.
#[test]
fn the_rename_field_is_a_text_input_with_the_name() {
    let mut app = app();
    let editor = editor(&mut app);
    let mut rename = LspRenamePopup::Preparing {
        position: Default::default(),
    };
    rename.enter_editing(Default::default(), "origin".into());
    app.world_mut().entity_mut(editor).insert((
        CursorState {
            position: bevy_lsp_char(7),
        },
        rename,
    ));
    app.update();
    let (anchor, card) = the_card(&mut app, editor);
    assert_eq!(app.world().get::<TextAnchor>(anchor).unwrap().offset, 7);
    let mut fields = app
        .world_mut()
        .query::<(Entity, &EditableText, &RenameField)>();
    let fields: Vec<_> = fields
        .iter(app.world())
        .map(|(e, text, field)| (e, text.value().to_string(), field.editor))
        .collect();
    assert_eq!(fields.len(), 1);
    let (field, name, of) = fields[0].clone();
    assert_eq!((name.as_str(), of), ("origin", editor));
    assert!(app.world().get::<TextInput>(field).is_some());

    // What's typed is the field's: the state's name changing doesn't
    // rebuild the card.
    *app.world_mut()
        .get_mut::<LspRenamePopup>(editor)
        .unwrap()
        .new_name_mut()
        .unwrap() = "start".into();
    app.update();
    assert!(app.world().get_entity(field).is_ok(), "the field stays");
    assert_eq!(the_card(&mut app, editor).1, card);

    *app.world_mut().get_mut::<LspRenamePopup>(editor).unwrap() = LspRenamePopup::Idle;
    app.update();
    assert!(cards(&mut app, editor).is_empty());
}

fn bevy_lsp_char(offset: usize) -> bevy_instanced_text_editor::CharOffset {
    bevy_instanced_text_editor::CharOffset(offset)
}

#[test]
fn removing_the_popup_state_takes_its_card() {
    let mut app = app();
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["A"], 0));
    app.update();
    let (anchor, _) = the_card(&mut app, editor);
    app.world_mut()
        .entity_mut(editor)
        .remove::<LspCodeActionsPopup>();
    app.update();
    assert!(app.world().get_entity(anchor).is_err());
}

/// The editor, the adapter and Bevy's UI and picking, without a window.
fn pipeline_app() -> App {
    pipeline_app_with(|_| {})
}

/// [`pipeline_app`] with what `add` adds before the plugins finish.
pub(super) fn pipeline_app_with(add: impl FnOnce(&mut App)) -> App {
    use bevy::time::TimePlugin;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.build().disable::<TimePlugin>());
    app.add_plugins((
        TimePlugin,
        bevy::input::InputPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::scene::ScenePlugin,
        bevy::text::TextPlugin,
        bevy::picking::DefaultPickingPlugins,
        bevy::ui::UiPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>()
        .init_asset::<bevy::image::TextureAtlasLayout>()
        .add_plugins((
            bevy_code_editor::plugin::CodeEditorPlugin,
            bevy_code_editor::completion::CompletionPlugin,
        ))
        .add_plugins(bevy_code_editor_lsp::EditorLspPlugin)
        .add_plugins((bevy_markdown::BevyMarkdownPlugin, bevscode::BevscodePlugin))
        .add_plugins((
            bevy::ui_widgets::popover::PopoverPlugin,
            bevy::ui_widgets::MenuPlugin,
            bevy::ui_widgets::ButtonPlugin,
        ))
        .add_plugins((
            bevy::input_focus::InputDispatchPlugin,
            bevy_instanced_text::InstancedTextPlugin,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_lsp::LspPlugin,
        ));
    add(&mut app);
    app.finish();
    app.cleanup();
    app
}

/// With the editor, the adapter and Bevy's UI, the popup set orders
/// without a cycle, and a popup shown in the real pipeline gets its card.
#[test]
fn the_popup_set_fits_the_editor_and_ui_schedules() {
    let mut app = pipeline_app();
    let editor = editor(&mut app);
    app.world_mut()
        .entity_mut(editor)
        .insert(code_actions(&["A"], 0));
    app.update();
    app.update();
    the_card(&mut app, editor);
}

/// Laid out by Bevy, a card is as tall as its rows, and as wide as its
/// widest row: its text isn't wrapped to the anchor's width while the
/// card's height is worked out (it was, leaving blank space below).
#[test]
fn a_card_is_laid_out_to_fit_its_rows() {
    use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
    use bevy::ui::ComputedNode;
    let mut app = pipeline_app();
    let size = UVec2::new(1200, 800);
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: size,
                    scale_factor: 1.0,
                }),
                ..default()
            },
            viewport: Some(Viewport {
                physical_size: size,
                ..default()
            }),
            ..default()
        },
    ));
    let editor = app
        .world_mut()
        .spawn((
            CodeEditor,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            code_actions(
                &["Insert explicit type `i32`", "Promote local to constant"],
                0,
            ),
        ))
        .id();
    for _ in 0..4 {
        app.update();
    }
    let (_, card) = the_card(&mut app, editor);
    let size_of = |e: Entity| {
        let c = app.world().get::<ComputedNode>(e).unwrap();
        c.size() * c.inverse_scale_factor()
    };
    let rows = rows(&app, card);
    let row_heights: f32 = rows.iter().map(|r| size_of(r.0).y).sum();
    let widest = rows.iter().map(|r| size_of(r.0).x).fold(0.0, f32::max);
    assert!(row_heights > 0.0 && widest > 100.0, "laid out: {rows:?}");
    // The card's padding and border, 4 + 1 a side.
    let card_size = size_of(card);
    assert_eq!(
        card_size,
        Vec2::new(widest, row_heights) + Vec2::splat(10.0)
    );
}

#[test]
#[should_panic(expected = "PopoverPlugin")]
fn the_popup_views_name_the_popover_plugin_when_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins((bevy_markdown::BevyMarkdownPlugin, bevscode::BevscodePlugin));
    app.finish();
}

#[test]
#[should_panic(expected = "BevyMarkdownPlugin")]
fn the_popup_views_name_the_markdown_plugin_when_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((
        bevy::ui_widgets::popover::PopoverPlugin,
        bevscode::BevscodePlugin,
    ));
    app.finish();
}

/// A card's text is in the editor's font face (Bevy's default font is a
/// subset without `…`, which showed as a box), and follows it.
#[test]
fn a_card_takes_the_editors_font() {
    let mut app = app();
    let editor = editor(&mut app);
    let face = |n: u128| {
        bevy::text::FontSource::Handle(Handle::from(bevy::asset::uuid::Uuid::from_u128(n)))
    };
    app.world_mut().entity_mut(editor).insert((
        TextFont {
            font: face(1),
            ..default()
        },
        code_actions(&["Inline"], 0),
    ));
    app.update();
    let font_of = |app: &mut App| {
        let (_, card) = the_card(app, editor);
        let row = rows(app, card)[0].0;
        let label = app.world().get::<Children>(row).unwrap()[0];
        app.world().get::<TextFont>(label).unwrap().font.clone()
    };
    assert_eq!(font_of(&mut app), face(1));
    app.world_mut().get_mut::<TextFont>(editor).unwrap().font = face(2);
    app.update();
    assert_eq!(font_of(&mut app), face(2));
}
