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
}
