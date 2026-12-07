//! bevscode as an embeddable web code editor, used from JavaScript the way
//! CodeMirror or Monaco are:
//!
//! ```js
//! import init, { BevscodeEditor } from "./pkg/bevscode_web.js";
//! await init();
//! const editor = new BevscodeEditor(document.getElementById("editor"), {
//!   text: "fn main() {}\n",
//!   language: "rust",
//! });
//! editor.onChange(() => console.log(editor.text));
//! ```
//!
//! A page runs one winit event loop, so one Bevy app serves every editor on
//! it: each mount adds a `Window` bound to a canvas of its own inside the
//! host's element, a camera on that window, and a themed editor whose UI
//! targets that camera. The first editor's window is made with the app (on
//! the web, Bevy's renderer starts from the primary window), and its mount
//! adopts that window rather than adding one.
//!
//! [`EmbedPlugin`] is that app's logic and is plain Bevy, so it builds and is
//! tested natively; the JavaScript API (`js`) exists on wasm32 only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::window::WindowRef;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::{RopeBuffer, TextRevision};
use bevy_tree_sitter::{grammars, TreeSitterGrammar};

#[cfg(target_arch = "wasm32")]
mod js;

/// An embedded editor's id, unique for the page.
pub type EmbedId = u32;

/// What the JavaScript side asks of the app. Queued on the [`EmbedBridge`]
/// and applied at the start of the next frame.
#[derive(Debug, Clone, PartialEq)]
pub enum EmbedCommand {
    /// Add an editor drawing into the canvas `canvas` (a CSS selector).
    Mount {
        id: EmbedId,
        canvas: String,
        text: String,
        language: Option<String>,
    },
    SetText {
        id: EmbedId,
        text: String,
    },
    /// Change the syntax grammar; `None` or an unknown id turns it off.
    SetLanguage {
        id: EmbedId,
        language: Option<String>,
    },
    Focus {
        id: EmbedId,
    },
    Unmount {
        id: EmbedId,
    },
}

impl EmbedCommand {
    /// The editor the command is about.
    pub fn id(&self) -> EmbedId {
        match self {
            Self::Mount { id, .. }
            | Self::SetText { id, .. }
            | Self::SetLanguage { id, .. }
            | Self::Focus { id }
            | Self::Unmount { id } => *id,
        }
    }
}

/// State shared between the app and the JavaScript handles.
#[derive(Debug, Default)]
pub struct Shared {
    pub commands: Vec<EmbedCommand>,
    /// Each editor's text, as of the last frame (or the last `SetText`).
    pub texts: HashMap<EmbedId, String>,
    /// Editors whose text the user changed since the JS side last looked.
    pub changed: Vec<EmbedId>,
}

/// The app's end of the bridge to JavaScript. Cloned into the JS handles;
/// the browser is single-threaded, the mutex is for `Resource`'s bounds.
#[derive(Resource, Clone, Default)]
pub struct EmbedBridge(Arc<Mutex<Shared>>);

impl EmbedBridge {
    pub fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    /// Queue `command`. `SetText` also updates the cached text at once, so
    /// reading the text right after setting it gives the new text.
    pub fn send(&self, command: EmbedCommand) {
        let mut shared = self.lock();
        match &command {
            EmbedCommand::Mount { id, text, .. } | EmbedCommand::SetText { id, text } => {
                shared.texts.insert(*id, text.clone());
            }
            EmbedCommand::Unmount { id } => {
                shared.texts.remove(id);
            }
            _ => {}
        }
        shared.commands.push(command);
    }
}

/// On an embedded editor: its id and the entities made for it.
#[derive(Component, Debug)]
pub struct Embed {
    pub id: EmbedId,
    pub window: Entity,
    pub camera: Entity,
    pub row: Entity,
    /// The text revision last copied to the bridge.
    seen: Option<TextRevision>,
    /// The text the host last set (by mounting or `SetText`) and the
    /// editor hasn't shown yet. Reaching exactly this text isn't the user's
    /// change; anything else is, even in the same frame.
    host_text: Option<String>,
}

/// The language ids [`EmbedCommand::Mount`] and `SetLanguage` accept.
pub const LANGUAGES: &[&str] = &[
    "rust",
    "c",
    "python",
    "javascript",
    "typescript",
    "json",
    "toml",
];

/// The grammar for a language id, if this build has it.
pub fn grammar(language: &str) -> Option<TreeSitterGrammar> {
    let (language, query) = match language {
        "rust" => (grammars::rust::language(), grammars::rust::HIGHLIGHTS_QUERY),
        "c" => (grammars::c::language(), grammars::c::HIGHLIGHTS_QUERY),
        "python" => (
            grammars::python::language(),
            grammars::python::HIGHLIGHTS_QUERY,
        ),
        "javascript" => (
            grammars::javascript::language(),
            grammars::javascript::HIGHLIGHTS_QUERY,
        ),
        "typescript" => (
            grammars::typescript::language(),
            grammars::typescript::HIGHLIGHTS_QUERY.as_str(),
        ),
        "json" => (grammars::json::language(), grammars::json::HIGHLIGHTS_QUERY),
        "toml" => (grammars::toml::language(), grammars::toml::HIGHLIGHTS_QUERY),
        _ => return None,
    };
    Some(TreeSitterGrammar::new(language.into(), query))
}

/// The embedding app's logic: applies [`EmbedCommand`]s and copies text
/// changes back to the [`EmbedBridge`]. Needs the editor's plugins
/// ([`EditorPlugins`]) and `bevscode::BevscodePlugin`.
pub struct EmbedPlugin;

impl Plugin for EmbedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EmbedBridge>()
            .add_systems(First, apply_commands)
            .add_systems(Last, report_changes);
    }
}

/// The plugins an embedded editor needs, each added once: the text and
/// editor stacks, syntax highlighting and bevscode's styling.
pub struct EditorPlugins;

impl Plugin for EditorPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_tree_sitter::TreeSitterPlugin,
            bevy::picking::cursor::CursorIconPlugin,
            CodeEditorPlugins,
            bevscode::BevscodePlugin,
        ));
    }
}

fn apply_commands(
    bridge: Res<EmbedBridge>,
    primary: Query<(Entity, &Window), With<bevy::window::PrimaryWindow>>,
    mut embeds: Query<(Entity, &mut Embed)>,
    mut queues: Query<&mut CodeEditQueue>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
    mut commands: Commands,
) {
    let pending = std::mem::take(&mut bridge.lock().commands);
    // An editor mounted this frame exists once these commands are applied,
    // so what the page asked of it since (focus right after creating it,
    // typically) waits for the next frame, in order.
    let mut mounted: Vec<EmbedId> = Vec::new();
    let mut later: Vec<EmbedCommand> = Vec::new();
    // Editors unmounted in this batch: despawned only when the commands
    // apply, but their windows are free for a mount later in the batch
    // (`destroy()` then a new editor in one tick).
    let mut unmounted: Vec<Entity> = Vec::new();
    for command in pending {
        let id = command.id();
        if mounted.contains(&id) {
            later.push(command);
            continue;
        }
        let editor = embeds.iter().find(|(_, e)| e.id == id).map(|(e, _)| e);
        match (command, editor) {
            (
                EmbedCommand::Mount {
                    canvas,
                    text,
                    language,
                    ..
                },
                _,
            ) => {
                mounted.push(id);
                let adopt = primary
                    .iter()
                    .find(|(window, w)| {
                        w.canvas.as_deref() == Some(canvas.as_str())
                            && !embeds.iter().any(|(editor, e)| {
                                e.window == *window && !unmounted.contains(&editor)
                            })
                    })
                    .map(|(window, _)| window);
                mount(&mut commands, id, canvas, text, language.as_deref(), adopt);
            }
            (EmbedCommand::SetText { text, .. }, Some(editor)) => {
                if let Ok((_, mut embed)) = embeds.get_mut(editor) {
                    embed.host_text = Some(text.clone());
                }
                if let Ok(mut queue) = queues.get_mut(editor) {
                    queue.push(CodeEdit::SetText(text));
                }
            }
            (EmbedCommand::SetLanguage { language, .. }, Some(editor)) => {
                match language.as_deref().and_then(grammar) {
                    Some(grammar) => commands.entity(editor).insert(grammar),
                    None => commands.entity(editor).remove::<TreeSitterGrammar>(),
                };
            }
            (EmbedCommand::Focus { .. }, Some(editor)) => {
                focus.set(editor, bevy::input_focus::FocusCause::Navigated);
            }
            (EmbedCommand::Unmount { .. }, Some(editor)) => {
                let Ok((_, embed)) = embeds.get(editor) else {
                    continue;
                };
                unmounted.push(editor);
                if focus.get() == Some(editor) {
                    focus.clear();
                }
                commands.entity(embed.row).despawn();
                commands.entity(embed.camera).despawn();
                // The primary window stays for the next editor: on the web,
                // the renderer was made for its canvas.
                if !primary.contains(embed.window) {
                    commands.entity(embed.window).despawn();
                }
            }
            // An editor already unmounted, or never mounted.
            (_, None) => {}
        }
    }
    if !later.is_empty() {
        bridge.lock().commands.splice(0..0, later);
    }
}

/// The `Window` of an editor drawing into `canvas` (a CSS selector).
pub fn embed_window(canvas: String) -> Window {
    Window {
        canvas: Some(canvas),
        // The host's element sizes the editor, as it would a <div>.
        fit_canvas_to_parent: true,
        // The page keeps its own keys and scrolling outside the canvas;
        // inside it the editor takes them.
        prevent_default_event_handling: true,
        ..default()
    }
}

fn mount(
    commands: &mut Commands,
    id: EmbedId,
    canvas: String,
    text: String,
    language: Option<&str>,
    adopt: Option<Entity>,
) {
    // Bevy's renderer starts from the primary window, which on the web must
    // exist when the app is built: the first editor's window is made then,
    // and adopted here.
    let window = match adopt {
        Some(window) => window,
        None => commands
            .spawn((
                embed_window(canvas),
                Name::new(format!("BevscodeWindow{id}")),
            ))
            .id(),
    };
    let camera = commands
        .spawn((
            Camera2d,
            RenderTarget::Window(WindowRef::Entity(window)),
            Name::new(format!("BevscodeCamera{id}")),
        ))
        .id();
    let editor = bevy_code_editor::gutter::spawn_code_editor(
        commands,
        (
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            UiTargetCamera(camera),
            bevscode::ThemedBackground {
                token: bevscode::tokens::EDITOR_BG,
                fallback: bevy_code_editor::settings::DEFAULT_BACKGROUND,
            },
        ),
        (
            CodeEditor,
            bevscode::ThemedEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text.as_str())),
        ),
    );
    let mut entity = commands.entity(editor.editor);
    entity.insert(Embed {
        id,
        window,
        camera,
        row: editor.row,
        seen: None,
        host_text: Some(text),
    });
    if let Some(grammar) = language.and_then(grammar) {
        entity.insert(grammar);
    }
}

/// Copy each editor's text to the bridge when it changed, and note the
/// changes the user made (not those `SetText` made).
pub(crate) fn report_changes(
    bridge: Res<EmbedBridge>,
    mut embeds: Query<(&mut Embed, &InstancedText<RopeBuffer>, &CodeEditQueue)>,
) {
    for (mut embed, text, queue) in &mut embeds {
        // A queued `SetText` hasn't reached the buffer yet.
        if !queue.is_empty() {
            continue;
        }
        let revision = text.revision();
        if embed.seen == Some(revision) {
            continue;
        }
        embed.seen = Some(revision);
        let now = text.rope().to_string();
        let host = embed.host_text.take().is_some_and(|host| host == now);
        let mut shared = bridge.lock();
        shared.texts.insert(embed.id, now);
        if host {
            continue;
        }
        if !shared.changed.contains(&embed.id) {
            shared.changed.push(embed.id);
        }
    }
}
