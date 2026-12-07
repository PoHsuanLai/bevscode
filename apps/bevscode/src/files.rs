//! File I/O, which the widgets leave to the app: opening a file in the
//! editor (also for go-to-definition into another file), saving it, and
//! applying the part of a language server's workspace edit no open editor
//! holds.

use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::{CodeEditor, CursorState, SelectionCollection, SelectionState};
use bevy_code_editor_lsp::lsp_ui::{
    attach_lsp, DocumentSaved, NavigateToFile, WorkspaceEditRequested,
};
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, RopeBuffer};
use bevy_lsp::{
    lsp_position_to_rope_char, LspDocument, LspDocumentOf, LspRequest, LspServerCapabilities,
    PositionEncoding,
};
use lsp_types::{
    DocumentChangeOperation, DocumentChanges, OneOf, Position, ResourceOp, TextEdit, Url,
    WorkspaceEdit,
};
use ropey::Rope;

use crate::language::{language_for, LanguageServers};

/// The directory the app works in: language servers' root, and the
/// terminal's starting directory.
#[derive(Resource, Clone, Debug)]
pub struct Workspace {
    pub root: PathBuf,
}

/// The file an editor shows.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct OpenFile(pub PathBuf);

/// Write the editor's text to its [`OpenFile`].
#[derive(EntityEvent, Clone, Copy, Debug)]
pub struct SaveFile {
    pub entity: Entity,
}

/// Show `path` in the editor, with the caret at `reveal` if given. Refused
/// while the editor holds unsaved changes.
#[derive(EntityEvent, Clone, Debug)]
pub struct OpenPath {
    pub entity: Entity,
    pub path: PathBuf,
    pub reveal: Option<Reveal>,
}

/// A position to put the caret at, in a language server's terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub position: Position,
    pub encoding: PositionEncoding,
}

/// A caret move waiting for the opened text to reach the buffer: it waits
/// for the editor to apply its queue (which holds the `SetText`), then
/// moves the caret in whatever text the buffer holds. Waiting on the text
/// itself would wait forever if the editor stored it differently.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct PendingReveal {
    reveal: Reveal,
}

/// Whether the editor's text differs from its file (or, with no file, is
/// not empty): what opening another file would lose. `pending` is the
/// editor's queue: an open waiting there (a `SetText` last) is the text the
/// editor is about to hold.
pub fn is_dirty(file: Option<&OpenFile>, rope: &Rope, pending: &[CodeEdit]) -> bool {
    let queued = match pending.last() {
        Some(CodeEdit::SetText(text)) => Some(text.as_str()),
        _ => None,
    };
    let differs = |disk: &str| match queued {
        Some(text) => text != disk,
        None => *rope != disk,
    };
    match file {
        Some(OpenFile(path)) => fs::read_to_string(path).map_or(true, |disk| differs(&disk)),
        None => queued.map_or(rope.len_chars(), |t| t.len()) > 0,
    }
}

type OpenRow<'a> = (
    Option<&'a OpenFile>,
    &'a InstancedText<RopeBuffer>,
    &'a mut CodeEditQueue,
);

pub(crate) fn on_open_path(
    open: On<OpenPath>,
    workspace: Res<Workspace>,
    mut servers: ResMut<LanguageServers>,
    mut editors: Query<OpenRow, With<CodeEditor>>,
    mut lsp_requests: MessageWriter<LspRequest>,
    mut commands: Commands,
) {
    let entity = open.entity;
    let Ok((file, buffer, mut queue)) = editors.get_mut(entity) else {
        return;
    };
    // One spelling per file (no `.`, `..` or symlinks), so a server's URI
    // and the path the user typed compare equal.
    let path = match open.path.canonicalize() {
        Ok(path) => path,
        Err(err) => {
            warn!("could not open {}: {err}", open.path.display());
            return;
        }
    };
    let path = path.as_path();
    if file.is_some_and(|f| f.0 == path) {
        if let Some(reveal) = open.reveal {
            commands.entity(entity).insert(PendingReveal { reveal });
        }
        return;
    }
    if is_dirty(file, buffer.rope(), queue.pending()) {
        warn!(
            "not opening {}: the editor has unsaved changes (save them first)",
            path.display()
        );
        return;
    }
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            warn!("could not open {}: {err}", path.display());
            return;
        }
    };
    queue.push(CodeEdit::SetText(text.clone()));
    let mut editor = commands.entity(entity);
    editor.insert(OpenFile(path.to_path_buf()));
    match open.reveal {
        Some(reveal) => editor.insert(PendingReveal { reveal }),
        None => editor.remove::<PendingReveal>(),
    };

    let language = language_for(path);
    match language {
        Some(language) => editor.insert(bevy_tree_sitter::GrammarName::from(language.grammar)),
        None => editor.remove::<bevy_tree_sitter::GrammarName>(),
    };
    let server = language.and_then(|language| {
        servers.get_or_start(language, &workspace.root, &mut commands, &mut lsp_requests)
    });
    let uri = Url::from_file_path(path).ok();
    match (language, server, uri) {
        (Some(language), Some(server), Some(uri)) => attach_lsp(
            &mut commands,
            &mut lsp_requests,
            entity,
            server,
            uri,
            language.id,
            text,
        ),
        // Removing the link sends the old document's `didClose`.
        _ => {
            commands
                .entity(entity)
                .remove::<(LspDocumentOf, LspDocument, LspServerCapabilities)>();
        }
    }
}

type RevealRow<'a> = (
    Entity,
    &'a PendingReveal,
    &'a InstancedText<RopeBuffer>,
    &'a CodeEditQueue,
    &'a mut CursorState,
    &'a mut SelectionState,
);

/// Move the caret once the opened text is in the buffer.
pub(crate) fn reveal_pending(mut editors: Query<RevealRow>, mut commands: Commands) {
    for (entity, pending, buffer, queue, mut cursor, mut selection) in &mut editors {
        if !queue.is_empty() {
            continue;
        }
        let rope = buffer.rope();
        let at =
            lsp_position_to_rope_char(rope, pending.reveal.position, pending.reveal.encoding).get();
        cursor.position.0 = at;
        selection.selections = SelectionCollection::with_cursor(at);
        commands.entity(entity).remove::<PendingReveal>();
    }
}

/// Go-to-definition into another file opens it in the same editor.
pub(crate) fn on_navigate_to_file(navigate: On<NavigateToFile>, mut commands: Commands) {
    let Ok(path) = navigate.uri.to_file_path() else {
        warn!("can't open {}: not a file", navigate.uri);
        return;
    };
    commands.trigger(OpenPath {
        entity: navigate.entity,
        path,
        reveal: Some(Reveal {
            position: Position::new(navigate.line as u32, navigate.character as u32),
            encoding: navigate.encoding,
        }),
    });
}

pub(crate) fn on_save_file(
    save: On<SaveFile>,
    editors: Query<(Option<&OpenFile>, &InstancedText<RopeBuffer>), With<CodeEditor>>,
    mut commands: Commands,
) {
    let Ok((file, buffer)) = editors.get(save.entity) else {
        return;
    };
    let Some(OpenFile(path)) = file else {
        warn!("nothing to save to: this editor has no file");
        return;
    };
    match write_rope(path, buffer.rope()) {
        // Tells the language server, if the editor has one.
        Ok(()) => commands.trigger(DocumentSaved {
            entity: save.entity,
        }),
        Err(err) => warn!("could not save {}: {err}", path.display()),
    }
}

fn write_rope(path: &Path, rope: &Rope) -> std::io::Result<()> {
    write_atomically(path, |out| rope.write_to(out))
}

/// Write `path` through a temporary file beside it, renamed over it once
/// complete, so a failed write (a full disk) leaves the old file whole.
/// The file keeps its permissions.
pub fn write_atomically(
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.bevscode-{}", std::process::id()));
    let result = (|| {
        let mut out = std::io::BufWriter::new(fs::File::create(&temp)?);
        write(&mut out)?;
        let file = out.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()?;
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&temp, meta.permissions())?;
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Apply the edit's remaining files on disk, and answer the server if it
/// asked with `workspace/applyEdit`.
pub(crate) fn on_workspace_edit(
    request: On<WorkspaceEditRequested>,
    capabilities: Query<&LspServerCapabilities>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let encoding = capabilities.get(request.entity).map_or(
        PositionEncoding::Utf16,
        LspServerCapabilities::position_encoding,
    );
    let result = apply_workspace_edit(&request.edit, encoding);
    if let Err(err) = &result {
        warn!("workspace edit failed: {err}");
    }
    if let Some(reply) = request.respond(result.is_ok(), result.err()) {
        lsp_requests.write(reply);
    }
}

/// Apply a workspace edit to the files on disk. Stops at the first part
/// that fails; the parts before it stay applied.
pub fn apply_workspace_edit(
    edit: &WorkspaceEdit,
    encoding: PositionEncoding,
) -> Result<(), String> {
    let text_edits = |edits: &[OneOf<TextEdit, lsp_types::AnnotatedTextEdit>]| -> Vec<TextEdit> {
        edits
            .iter()
            .map(|e| match e {
                OneOf::Left(edit) => edit.clone(),
                OneOf::Right(annotated) => annotated.text_edit.clone(),
            })
            .collect()
    };
    // With `documentChanges`, the client ignores `changes` (LSP spec).
    match &edit.document_changes {
        Some(DocumentChanges::Edits(edits)) => {
            for edit in edits {
                edit_file(&edit.text_document.uri, &text_edits(&edit.edits), encoding)?;
            }
        }
        Some(DocumentChanges::Operations(operations)) => {
            for operation in operations {
                match operation {
                    DocumentChangeOperation::Edit(edit) => {
                        edit_file(&edit.text_document.uri, &text_edits(&edit.edits), encoding)?;
                    }
                    DocumentChangeOperation::Op(op) => resource_op(op)?,
                }
            }
        }
        None => {
            for (uri, edits) in edit.changes.iter().flatten() {
                edit_file(uri, edits, encoding)?;
            }
        }
    }
    Ok(())
}

fn path_of(uri: &Url) -> Result<PathBuf, String> {
    uri.to_file_path()
        .map_err(|()| format!("{uri} is not a file"))
}

fn edit_file(uri: &Url, edits: &[TextEdit], encoding: PositionEncoding) -> Result<(), String> {
    let path = path_of(uri)?;
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let edited = apply_text_edits(&text, edits, encoding).map_err(|e| format!("{uri}: {e}"))?;
    write_atomically(&path, |out| {
        std::io::Write::write_all(out, edited.as_bytes())
    })
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// `text` with the server's `edits` applied. Every range is in the
/// original text; inserts at one offset land in list order, other
/// overlapping ranges are an error.
pub fn apply_text_edits(
    text: &str,
    edits: &[TextEdit],
    encoding: PositionEncoding,
) -> Result<String, String> {
    let rope = Rope::from_str(text);
    let char_at = |p: Position| lsp_position_to_rope_char(&rope, p, encoding).get();
    let mut ranges: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            let start = char_at(e.range.start);
            (start, char_at(e.range.end).max(start), e.new_text.as_str())
        })
        .collect();
    // An insert sorts before a replace starting where it is; stable, so
    // inserts at one offset keep their order.
    ranges.sort_by_key(|&(start, end, _)| (start, end));
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (start, end, new_text) in ranges {
        if start < done {
            return Err("overlapping edits".into());
        }
        out.extend(rope.slice(done..start).chunks());
        out.push_str(new_text);
        done = end;
    }
    out.extend(rope.slice(done..).chunks());
    Ok(out)
}

/// An I/O error, with the path it was about.
fn io(path: &Path) -> impl FnOnce(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

fn resource_op(op: &ResourceOp) -> Result<(), String> {
    match op {
        ResourceOp::Create(create) => {
            let path = path_of(&create.uri)?;
            let options = create.options.as_ref();
            if path.exists() {
                if options.and_then(|o| o.overwrite) == Some(true) {
                    // Overwrite wins over ignoreIfExists.
                } else if options.and_then(|o| o.ignore_if_exists) == Some(true) {
                    return Ok(());
                } else {
                    return Err(format!("{} already exists", path.display()));
                }
            }
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(io(parent))?;
            }
            fs::write(&path, "").map_err(io(&path))
        }
        ResourceOp::Rename(rename) => {
            let from = path_of(&rename.old_uri)?;
            let to = path_of(&rename.new_uri)?;
            let options = rename.options.as_ref();
            if to.exists() {
                if options.and_then(|o| o.overwrite) == Some(true) {
                } else if options.and_then(|o| o.ignore_if_exists) == Some(true) {
                    return Ok(());
                } else {
                    return Err(format!("{} already exists", to.display()));
                }
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(io(parent))?;
            }
            fs::rename(&from, &to).map_err(io(&from))
        }
        ResourceOp::Delete(delete) => {
            let path = path_of(&delete.uri)?;
            let options = delete.options.as_ref();
            if !path.exists() {
                return if options.and_then(|o| o.ignore_if_not_exists) == Some(true) {
                    Ok(())
                } else {
                    Err(format!("{} doesn't exist", path.display()))
                };
            }
            if path.is_dir() {
                if options.and_then(|o| o.recursive) == Some(true) {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_dir(&path)
                }
            } else {
                fs::remove_file(&path)
            }
            .map_err(io(&path))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::Range;

    fn edit(start: (u32, u32), end: (u32, u32), text: &str) -> TextEdit {
        TextEdit::new(
            Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
            text.into(),
        )
    }

    #[test]
    fn edits_apply_in_the_original_texts_positions() {
        let text = "let a = 1;\nlet b = a;\n";
        let edits = [edit((1, 8), (1, 9), "alpha"), edit((0, 4), (0, 5), "alpha")];
        assert_eq!(
            apply_text_edits(text, &edits, PositionEncoding::Utf16).unwrap(),
            "let alpha = 1;\nlet b = alpha;\n"
        );
    }

    #[test]
    fn inserts_at_one_offset_keep_their_order() {
        let edits = [edit((0, 0), (0, 0), "a"), edit((0, 0), (0, 0), "b")];
        assert_eq!(
            apply_text_edits("x", &edits, PositionEncoding::Utf16).unwrap(),
            "abx"
        );
    }

    /// Review of #67: an insert listed after a replace at the same start
    /// sorted after it and was refused as overlapping.
    #[test]
    fn an_insert_at_a_replaces_start_goes_first() {
        let edits = [edit((0, 0), (0, 3), "new"), edit((0, 0), (0, 0), "use x; ")];
        assert_eq!(
            apply_text_edits("old()", &edits, PositionEncoding::Utf16).unwrap(),
            "use x; new()"
        );
    }

    /// Review of #67: saving truncated the file before writing, so a failed
    /// write left it cut short.
    #[test]
    fn a_failed_write_leaves_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("bevscode-app-{}-atomic", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.rs");
        fs::write(&path, "fn main() {}\n").unwrap();
        let failed = write_atomically(&path, |out| {
            std::io::Write::write_all(out, b"fn ma")?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "fn main() {}\n");
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary file left"
        );
        write_atomically(&path, |out| std::io::Write::write_all(out, b"new")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn overlapping_edits_are_refused() {
        let edits = [edit((0, 0), (0, 3), "a"), edit((0, 2), (0, 4), "b")];
        assert!(apply_text_edits("xxxxx", &edits, PositionEncoding::Utf16).is_err());
    }

    /// The column is in the server's code units: past an astral char it is
    /// two UTF-16 units but one char.
    #[test]
    fn columns_are_in_the_negotiated_encoding() {
        let text = "😀x\n";
        let edits = [edit((0, 2), (0, 3), "y")];
        assert_eq!(
            apply_text_edits(text, &edits, PositionEncoding::Utf16).unwrap(),
            "😀y\n"
        );
    }
}
