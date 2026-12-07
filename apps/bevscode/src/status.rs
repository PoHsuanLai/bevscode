//! The status bar under the panels: the open file's language server, and
//! where the caret is. A server that can't start says so here, with the
//! line it printed (it used to show only in the log).

use bevscode::tokens::{DIAGNOSTIC_WARNING, EDITOR_BG};
use bevscode::{ThemedBackground, ThemedText};
use bevy::feathers::tokens::TEXT_DIM;
use bevy::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::{CodeEditor, CursorState};
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{LspClient, LspDocumentOf};

use crate::files::OpenFile;
use crate::language::{language_for, Language, LanguageServers};

/// The bar's height, in logical pixels.
const HEIGHT: f32 = 22.0;
const FONT_SIZE: f32 = 12.0;
/// Text colour when the theme lacks its token.
const FALLBACK_TEXT: Color = Color::srgb(0.6, 0.6, 0.65);

/// The status bar: a row along the window's bottom.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(
    Node = Node {
        height: px(HEIGHT),
        flex_shrink: 0.0,
        padding: UiRect::horizontal(px(10)),
        border: UiRect::top(px(1)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        column_gap: px(24),
        ..default()
    },
    ThemedBackground = ThemedBackground {
        token: EDITOR_BG,
        fallback: bevy_code_editor::settings::DEFAULT_BACKGROUND,
    },
    BorderColor = BorderColor::all(Color::srgb(0.25, 0.25, 0.28)),
)]
pub struct StatusBar;

/// The bar's text about the open file's language server.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(
    Text,
    TextFont = TextFont::from_font_size(FONT_SIZE),
    TextLayout = TextLayout::no_wrap(),
    ThemedText = dim(),
    // A long message is cut at the bar's middle, not pushed off it.
    Node = Node {
        flex_shrink: 1.0,
        min_width: px(0),
        overflow: Overflow::clip(),
        ..default()
    },
)]
pub struct StatusServer;

/// The bar's text about the caret and the file's language.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(
    Text,
    TextFont = TextFont::from_font_size(FONT_SIZE),
    TextLayout = TextLayout::no_wrap(),
    ThemedText = dim(),
    Node = Node { flex_shrink: 0.0, ..default() },
)]
pub struct StatusPosition;

fn dim() -> ThemedText {
    ThemedText {
        token: TEXT_DIM,
        fallback: FALLBACK_TEXT,
    }
}

/// Where a file's language server is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerStatus<'a> {
    /// The app starts no server for the language (or there is no file).
    None,
    Starting(&'a str),
    Ready(&'a str),
    /// Stopped, or couldn't start, and why.
    Failed {
        server: &'a str,
        why: &'a str,
    },
}

impl ServerStatus<'_> {
    /// For an editor showing a file of `language`, `attached` when the
    /// editor's server answered `initialize`.
    pub fn of<'a>(
        language: Option<&'static Language>,
        servers: &'a LanguageServers,
        attached: bool,
    ) -> ServerStatus<'a> {
        let Some((language, (server, _))) = language.and_then(|l| Some((l, l.server?))) else {
            return ServerStatus::None;
        };
        if attached {
            ServerStatus::Ready(server)
        } else if let Some(why) = servers.failure(language.id) {
            ServerStatus::Failed { server, why }
        } else if servers.get(language.id).is_some() {
            ServerStatus::Starting(server)
        } else {
            ServerStatus::None
        }
    }

    /// The bar's text.
    pub fn text(&self) -> String {
        match self {
            ServerStatus::None => String::new(),
            ServerStatus::Starting(server) => format!("{server}: starting..."),
            ServerStatus::Ready(server) => server.to_string(),
            ServerStatus::Failed { server, why } => format!("{server} isn't running: {why}"),
        }
    }
}

type EditorRow<'a> = (
    Option<&'a OpenFile>,
    &'a CursorState,
    &'a InstancedText<RopeBuffer>,
    Option<&'a LspDocumentOf>,
);

/// Whether the editor's server answered `initialize`.
pub(crate) fn server_ready(
    document_of: Option<&LspDocumentOf>,
    clients: &Query<&LspClient>,
) -> bool {
    document_of
        .and_then(|of| clients.get(of.0).ok())
        .is_some_and(LspClient::is_ready)
}

/// Fill the bar from the editor (the app has one), or empty it when there
/// is none.
pub(crate) fn update_status_bar(
    servers: Res<LanguageServers>,
    editors: Query<EditorRow, With<CodeEditor>>,
    clients: Query<&LspClient>,
    mut server_texts: Query<(&mut Text, &mut ThemedText), With<StatusServer>>,
    mut position_texts: Query<&mut Text, (With<StatusPosition>, Without<StatusServer>)>,
) {
    let (status, position) = match editors.iter().next() {
        Some((file, cursor, buffer, document_of)) => {
            let language = file.and_then(|f| language_for(&f.0));
            let status = ServerStatus::of(language, &servers, server_ready(document_of, &clients));
            let rope = buffer.rope();
            let caret = cursor.position.0.min(rope.len_chars());
            let line = rope.char_to_line(caret);
            let column = caret - rope.line_to_char(line);
            let mut position = format!("Ln {}, Col {}", line + 1, column + 1);
            if file.is_some() {
                let name = language.map_or("Plain Text", |l| l.name);
                position = format!("{position}    {name}");
            }
            (status, position)
        }
        None => (ServerStatus::None, String::new()),
    };
    for (mut text, mut color) in &mut server_texts {
        set_text(&mut text, status.text());
        let token = match status {
            ServerStatus::Failed { .. } => DIAGNOSTIC_WARNING,
            _ => TEXT_DIM,
        };
        if color.token != token {
            color.token = token;
        }
    }
    for mut text in &mut position_texts {
        set_text(&mut text, position.clone());
    }
}

fn set_text(text: &mut Mut<Text>, value: String) {
    if text.0 != value {
        text.0 = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::LANGUAGES;

    fn rust() -> Option<&'static Language> {
        LANGUAGES.iter().find(|l| l.id == "rust")
    }

    #[test]
    fn a_language_without_a_server_has_no_status() {
        let servers = LanguageServers::default();
        let toml = LANGUAGES.iter().find(|l| l.id == "toml");
        assert_eq!(ServerStatus::of(toml, &servers, false), ServerStatus::None);
        assert_eq!(ServerStatus::of(None, &servers, false), ServerStatus::None);
        assert_eq!(
            ServerStatus::of(rust(), &servers, true),
            ServerStatus::Ready("rust-analyzer")
        );
    }

    /// A server that couldn't start shows why, in the warning colour.
    #[test]
    fn the_bar_says_why_a_server_isnt_running() {
        let mut app = App::new();
        app.init_resource::<LanguageServers>()
            .add_observer(crate::language::forget_crashed_server)
            .add_systems(Update, update_status_bar);
        let client = app.world_mut().spawn(Name::new("rust-analyzer")).id();
        app.world_mut()
            .resource_mut::<LanguageServers>()
            .insert_for_test("rust", client);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                OpenFile("/w/src/main.rs".into()),
                CursorState::default(),
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("fn main() {}\n")),
            ))
            .id();
        let server = app.world_mut().spawn(StatusServer).id();
        let position = app.world_mut().spawn(StatusPosition).id();
        app.update();
        let text = |app: &App, e: Entity| app.world().get::<Text>(e).unwrap().0.clone();
        assert_eq!(text(&app, server), "rust-analyzer: starting...");
        assert_eq!(text(&app, position), "Ln 1, Col 1    Rust");

        app.world_mut().trigger(bevy_lsp::LspServerCrashed {
            entity: client,
            reason: bevy_lsp::LspCrashReason::UnexpectedExit,
            stderr: vec!["error: Unknown binary 'rust-analyzer'".into()],
        });
        app.update();
        assert_eq!(
            text(&app, server),
            "rust-analyzer isn't running: error: Unknown binary 'rust-analyzer'"
        );
        assert_eq!(
            app.world().get::<ThemedText>(server).unwrap().token,
            DIAGNOSTIC_WARNING
        );

        // With no editor the bar is empty, not left as it was.
        app.world_mut().despawn(editor);
        app.update();
        assert_eq!(text(&app, server), "");
        assert_eq!(text(&app, position), "");
    }
}
