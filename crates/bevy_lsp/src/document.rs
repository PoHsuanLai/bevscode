//! LSP document identifier — protocol-level state per open document.

use bevy_ecs::prelude::*;
use lsp_types::{TextDocumentContentChangeEvent, Url};

use crate::types::{LspDocumentVersion, LspLanguageId};

/// One open LSP document. [`crate::LspPlugin`] auto-sends
/// `textDocument/didChange` on mutation via Bevy change detection.
#[derive(Component, Debug, Clone)]
pub struct LspDocument {
    pub uri: Url,
    pub language_id: LspLanguageId,
    version: LspDocumentVersion,
    pub(crate) pending_changes: Vec<TextDocumentContentChangeEvent>,
}

impl LspDocument {
    pub fn new(uri: Url, language_id: impl Into<LspLanguageId>) -> Self {
        Self {
            uri,
            version: LspDocumentVersion::INITIAL,
            language_id: language_id.into(),
            pending_changes: Vec::new(),
        }
    }

    pub fn push_change(&mut self, change: TextDocumentContentChangeEvent) {
        self.pending_changes.push(change);
    }

    pub fn push_full_sync(&mut self, text: String) {
        self.pending_changes.clear();
        self.pending_changes.push(TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text,
        });
    }

    pub fn version(&self) -> LspDocumentVersion {
        self.version
    }

    /// Whether changes are queued that the server hasn't been sent yet: the
    /// text is then ahead of [`Self::version`].
    pub fn has_pending_changes(&self) -> bool {
        !self.pending_changes.is_empty()
    }

    pub(crate) fn take_changes(
        &mut self,
    ) -> Option<(LspDocumentVersion, Vec<TextDocumentContentChangeEvent>)> {
        if self.pending_changes.is_empty() {
            return None;
        }
        let next_version = self.version.advance();
        Some((next_version, std::mem::take(&mut self.pending_changes)))
    }

    /// Write the changes waiting in the document as its `didChange` now,
    /// rather than at [`crate::LspSystems::FlushDocumentChanges`]. Requests
    /// go out in the order they're written, so a request written before
    /// that set runs (in `PostUpdate`, say, or an observer) would otherwise
    /// reach the server ahead of the edits it's about. `entity` is the
    /// document's; `document_of` its link to a shared client, if any.
    /// Returns whether there was anything to send.
    pub fn send_changes(
        &mut self,
        entity: Entity,
        document_of: Option<&crate::LspDocumentOf>,
        requests: &mut MessageWriter<crate::LspRequest>,
    ) -> bool {
        let Some((version, changes)) = self.take_changes() else {
            return false;
        };
        requests.write(crate::LspRequest::direct(
            document_of.map_or(entity, |link| link.0),
            crate::LspOutbound::DidChange {
                uri: self.uri.clone(),
                version,
                changes,
            },
        ));
        true
    }
}
