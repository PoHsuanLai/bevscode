//! The one path server edits take into editors.
//!
//! Rename, code actions, formatting and the server's own
//! `workspace/applyEdit` all hand their edits here. Each open editor whose
//! [`LspDocument`] holds an edited file gets that file's edits as one
//! [`CodeEdit::ReplaceMany`], so they apply and undo as one step. Whatever no
//! editor holds (files that aren't open, creating, renaming or deleting files)
//! is left for the app as [`WorkspaceEditRequested`].

use std::collections::HashMap;
use std::ops::Range;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, RopeBuffer};
use bevy_lsp::{
    lsp_position_to_rope_char, LspDocument, LspDocumentOf, LspInboundRequestId, LspOutbound,
    LspRequest, LspServerCapabilities, PositionEncoding,
};
use lsp_types::{
    ApplyWorkspaceEditResponse, DocumentChangeOperation, DocumentChanges, OneOf, TextEdit, Url,
    WorkspaceEdit,
};

use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

/// The part of an LSP workspace edit no open editor holds, triggered on the
/// editor (rename, code action) or the `LspClient` (`workspace/applyEdit`)
/// it came from. Applying it is the app's job: write the files, create,
/// rename or delete them.
#[derive(EntityEvent, Clone, Debug)]
pub struct WorkspaceEditRequested {
    /// The editor or `LspClient` the edit came from.
    pub entity: Entity,
    /// What is left of the edit.
    pub edit: WorkspaceEdit,
    /// Set when the server asked for the edit with `workspace/applyEdit`: the
    /// app must answer it, with [`Self::respond`].
    pub reply: Option<LspInboundRequestId>,
}

impl WorkspaceEditRequested {
    /// The answer to the server's `workspace/applyEdit`, if it asked: write
    /// the returned request with a `MessageWriter<LspRequest>`. The open
    /// editors already applied their part, so answering `applied: false`
    /// leaves the edit half done; say which part failed in `failure_reason`.
    pub fn respond(&self, applied: bool, failure_reason: Option<String>) -> Option<LspRequest> {
        let request_id = self.reply?;
        Some(LspRequest::direct(
            self.entity,
            LspOutbound::RespondApplyEdit {
                request_id,
                response: ApplyWorkspaceEditResponse {
                    applied,
                    failure_reason,
                    failed_change: None,
                },
            },
        ))
    }
}

/// Why an edit wasn't applied to the open editors. Nothing is applied when
/// any part fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceEditError {
    /// The server edited a version of an open document other than the one
    /// the editor holds.
    StaleVersion(Url),
    /// An edit starts past the end of an open document.
    OutOfRange(Url),
    /// Several `TextDocumentEdit`s for one open document: each applies to
    /// the result of the one before, which this path doesn't support.
    RepeatedDocument(Url),
}

impl std::fmt::Display for WorkspaceEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleVersion(uri) => {
                write!(f, "{uri} changed since the server computed the edit")
            }
            Self::OutOfRange(uri) => write!(f, "an edit falls outside {uri}"),
            Self::RepeatedDocument(uri) => write!(f, "several edits to the open document {uri}"),
        }
    }
}

/// Convert LSP text edits on `rope` into char ranges, or `None` if one
/// starts past the end of the text.
pub fn text_edits_to_ranges(
    rope: &ropey::Rope,
    encoding: PositionEncoding,
    edits: &[TextEdit],
) -> Option<Vec<(Range<usize>, String)>> {
    edits
        .iter()
        .map(|edit| {
            if edit.range.start.line as usize >= rope.len_lines() {
                return None;
            }
            let start = lsp_position_to_rope_char(rope, edit.range.start, encoding).get();
            let end = lsp_position_to_rope_char(rope, edit.range.end, encoding).get();
            Some((start..end.max(start), edit.new_text.clone()))
        })
        .collect()
}

type EditorRow = (
    Entity,
    &'static LspDocument,
    &'static InstancedText<RopeBuffer>,
    Option<&'static LspServerCapabilities>,
    &'static mut CodeEditQueue,
    Option<&'static LspDocumentOf>,
    Option<&'static crate::lsp_ui::state::LspDidChangeBatcher>,
);

/// Applies server edits to the open editors.
#[derive(SystemParam)]
pub struct WorkspaceEdits<'w, 's> {
    editors: Query<'w, 's, EditorRow, With<CodeEditor>>,
}

impl WorkspaceEdits<'_, '_> {
    /// Queue `edits` on `editor` as one step. `Err` (and nothing queued) if
    /// one is out of range.
    pub fn apply_text_edits(
        &mut self,
        editor: Entity,
        edits: &[TextEdit],
    ) -> Result<(), WorkspaceEditError> {
        let Ok((_, doc, buffer, caps, mut queue, ..)) = self.editors.get_mut(editor) else {
            return Ok(());
        };
        let encoding = caps.map_or(PositionEncoding::Utf16, |c| c.position_encoding());
        let ranges = text_edits_to_ranges(buffer.rope(), encoding, edits)
            .ok_or_else(|| WorkspaceEditError::OutOfRange(doc.uri.clone()))?;
        if !ranges.is_empty() {
            queue.push(CodeEdit::ReplaceMany {
                at: buffer.revision(),
                edits: ranges,
            });
        }
        Ok(())
    }

    /// Apply the edits for every document open in an editor of `client` (the
    /// `LspClient` the edit came from) and return the rest. On `Err` nothing
    /// is applied.
    pub fn apply(
        &mut self,
        client: Entity,
        edit: &WorkspaceEdit,
    ) -> Result<WorkspaceEdit, WorkspaceEditError> {
        let of_client =
            |entity: Entity, link: Option<&LspDocumentOf>| link.map_or(entity, |l| l.0) == client;
        // The version the server knows, or `None` once the text is ahead of it.
        let open: HashMap<Url, Option<i32>> = self
            .editors
            .iter()
            .filter(|(entity, .., link, _)| of_client(*entity, *link))
            .map(|(_, doc, .., batcher)| {
                let unsent = doc.has_pending_changes() || batcher.is_some_and(|b| !b.is_clean());
                (doc.uri.clone(), (!unsent).then_some(doc.version().0))
            })
            .collect();
        let split = split(edit, &open)?;

        // Convert everything first, so a bad edit leaves every editor alone.
        let mut queued = Vec::new();
        for (entity, doc, buffer, caps, _, link, _) in self.editors.iter() {
            if !of_client(entity, link) {
                continue;
            }
            let Some(edits) = split.local.get(&doc.uri) else {
                continue;
            };
            let encoding = caps.map_or(PositionEncoding::Utf16, |c| c.position_encoding());
            let ranges = text_edits_to_ranges(buffer.rope(), encoding, edits)
                .ok_or_else(|| WorkspaceEditError::OutOfRange(doc.uri.clone()))?;
            queued.push((entity, buffer.revision(), ranges));
        }
        for (entity, at, edits) in queued {
            if let Ok((_, _, _, _, mut queue, ..)) = self.editors.get_mut(entity) {
                if !edits.is_empty() {
                    queue.push(CodeEdit::ReplaceMany { at, edits });
                }
            }
        }
        Ok(split.rest)
    }
}

/// Whether `edit` changes nothing.
pub fn is_empty(edit: &WorkspaceEdit) -> bool {
    edit.changes.as_ref().is_none_or(HashMap::is_empty)
        && match &edit.document_changes {
            None => true,
            Some(DocumentChanges::Edits(e)) => e.is_empty(),
            Some(DocumentChanges::Operations(o)) => o.is_empty(),
        }
}

struct Split {
    local: HashMap<Url, Vec<TextEdit>>,
    rest: WorkspaceEdit,
}

fn text_edits(edits: &[OneOf<TextEdit, lsp_types::AnnotatedTextEdit>]) -> Vec<TextEdit> {
    edits
        .iter()
        .map(|e| match e {
            OneOf::Left(te) => te.clone(),
            OneOf::Right(annotated) => annotated.text_edit.clone(),
        })
        .collect()
}

/// Separate the edits for open documents (`open` maps URI to the version the
/// server knows, `None` when the editor holds changes it hasn't sent) from
/// the rest. `documentChanges`, when present, wins over `changes`, as the
/// spec asks of a client that supports it.
fn split(
    edit: &WorkspaceEdit,
    open: &HashMap<Url, Option<i32>>,
) -> Result<Split, WorkspaceEditError> {
    let mut local: HashMap<Url, Vec<TextEdit>> = HashMap::new();
    let mut rest = edit.clone();
    if rest.document_changes.is_some() {
        rest.changes = None;
    }

    if let Some(changes) = rest.changes.as_mut() {
        changes.retain(|uri, edits| {
            if open.contains_key(uri) {
                local.entry(uri.clone()).or_default().append(edits);
                false
            } else {
                true
            }
        });
    }

    let mut take = |doc_edit: &lsp_types::TextDocumentEdit| -> Result<bool, WorkspaceEditError> {
        let uri = &doc_edit.text_document.uri;
        let Some(&version) = open.get(uri) else {
            return Ok(false);
        };
        if doc_edit
            .text_document
            .version
            .is_some_and(|v| version != Some(v))
        {
            return Err(WorkspaceEditError::StaleVersion(uri.clone()));
        }
        if local.contains_key(uri) {
            return Err(WorkspaceEditError::RepeatedDocument(uri.clone()));
        }
        local.insert(uri.clone(), text_edits(&doc_edit.edits));
        Ok(true)
    };

    match rest.document_changes.as_mut() {
        Some(DocumentChanges::Edits(edits)) => {
            let mut kept = Vec::new();
            for e in edits.drain(..) {
                if !take(&e)? {
                    kept.push(e);
                }
            }
            *edits = kept;
        }
        Some(DocumentChanges::Operations(ops)) => {
            let mut kept = Vec::new();
            for op in ops.drain(..) {
                match &op {
                    DocumentChangeOperation::Edit(e) if take(e)? => {}
                    _ => kept.push(op),
                }
            }
            *ops = kept;
        }
        None => {}
    }

    if rest.changes.as_ref().is_some_and(HashMap::is_empty) {
        rest.changes = None;
    }
    if rest.document_changes.is_some()
        && is_empty(&WorkspaceEdit {
            document_changes: rest.document_changes.clone(),
            ..Default::default()
        })
    {
        rest.document_changes = None;
    }
    Ok(Split { local, rest })
}

/// Apply a server's `workspace/applyEdit` to the open editors, forward the
/// rest to the app, and answer the server when nothing is left for the app.
pub fn on_lsp_apply_edit(
    trigger: On<bevy_lsp::LspApplyEditRequested>,
    mut edits: WorkspaceEdits,
    mut lsp_requests: MessageWriter<LspRequest>,
    mut commands: Commands,
) {
    let ev = trigger.event();
    let request = WorkspaceEditRequested {
        entity: ev.entity,
        edit: WorkspaceEdit::default(),
        reply: Some(ev.request_id),
    };
    match edits.apply(ev.entity, &ev.edit) {
        Ok(rest) if is_empty(&rest) => {
            lsp_requests.write(request.respond(true, None).expect("has a reply"));
        }
        Ok(rest) => {
            commands.trigger(WorkspaceEditRequested {
                edit: rest,
                ..request
            });
        }
        Err(err) => {
            lsp_requests.write(
                request
                    .respond(false, Some(err.to_string()))
                    .expect("has a reply"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{
        OptionalVersionedTextDocumentIdentifier, Position, Range as LspRange, TextDocumentEdit,
    };

    fn uri(name: &str) -> Url {
        Url::parse(&format!("file:///tmp/{name}")).unwrap()
    }

    fn edit_at(line: u32, text: &str) -> TextEdit {
        TextEdit {
            range: LspRange::new(Position::new(line, 0), Position::new(line, 1)),
            new_text: text.into(),
        }
    }

    fn doc_edit(name: &str, version: Option<i32>) -> TextDocumentEdit {
        TextDocumentEdit {
            text_document: OptionalVersionedTextDocumentIdentifier {
                uri: uri(name),
                version,
            },
            edits: vec![OneOf::Left(edit_at(0, "x"))],
        }
    }

    #[test]
    fn open_documents_are_taken_and_the_rest_is_left() {
        let open = HashMap::from([(uri("a.rs"), Some(3))]);
        let edit = WorkspaceEdit {
            changes: Some(HashMap::from([
                (uri("a.rs"), vec![edit_at(0, "x")]),
                (uri("b.rs"), vec![edit_at(0, "y")]),
            ])),
            ..Default::default()
        };
        let split = split(&edit, &open).unwrap();
        assert_eq!(split.local[&uri("a.rs")].len(), 1);
        let rest = split.rest.changes.unwrap();
        assert!(rest.contains_key(&uri("b.rs")) && !rest.contains_key(&uri("a.rs")));
    }

    #[test]
    fn nothing_left_is_empty() {
        let open = HashMap::from([(uri("a.rs"), Some(1))]);
        let edit = WorkspaceEdit {
            document_changes: Some(DocumentChanges::Edits(vec![doc_edit("a.rs", Some(1))])),
            ..Default::default()
        };
        assert!(is_empty(&split(&edit, &open).unwrap().rest));
    }

    #[test]
    fn a_stale_version_fails_the_whole_edit() {
        let open = HashMap::from([(uri("a.rs"), Some(2))]);
        let edit = WorkspaceEdit {
            document_changes: Some(DocumentChanges::Edits(vec![doc_edit("a.rs", Some(1))])),
            ..Default::default()
        };
        assert_eq!(
            split(&edit, &open).err(),
            Some(WorkspaceEditError::StaleVersion(uri("a.rs")))
        );
    }

    #[test]
    fn unsent_changes_make_any_versioned_edit_stale() {
        let open = HashMap::from([(uri("a.rs"), None)]);
        let edit = WorkspaceEdit {
            document_changes: Some(DocumentChanges::Edits(vec![doc_edit("a.rs", Some(1))])),
            ..Default::default()
        };
        assert!(split(&edit, &open).is_err());
    }

    #[test]
    fn document_changes_win_over_changes() {
        let open = HashMap::from([(uri("a.rs"), Some(1))]);
        let edit = WorkspaceEdit {
            changes: Some(HashMap::from([(uri("a.rs"), vec![edit_at(0, "x")])])),
            document_changes: Some(DocumentChanges::Edits(vec![doc_edit("a.rs", Some(1))])),
            ..Default::default()
        };
        let split = split(&edit, &open).unwrap();
        assert_eq!(split.local[&uri("a.rs")].len(), 1, "applied once");
        assert!(is_empty(&split.rest));
    }

    #[test]
    fn file_operations_stay_for_the_app() {
        let open = HashMap::from([(uri("a.rs"), Some(1))]);
        let create =
            DocumentChangeOperation::Op(lsp_types::ResourceOp::Create(lsp_types::CreateFile {
                uri: uri("new.rs"),
                options: None,
                annotation_id: None,
            }));
        let edit = WorkspaceEdit {
            document_changes: Some(DocumentChanges::Operations(vec![
                DocumentChangeOperation::Edit(doc_edit("a.rs", None)),
                create,
            ])),
            ..Default::default()
        };
        let split = split(&edit, &open).unwrap();
        assert!(split.local.contains_key(&uri("a.rs")));
        let Some(DocumentChanges::Operations(ops)) = split.rest.document_changes else {
            panic!("the create op is left");
        };
        assert_eq!(ops.len(), 1);
    }
}
