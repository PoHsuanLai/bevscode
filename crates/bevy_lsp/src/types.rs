//! Strongly-typed identifiers and domain newtypes for LSP protocol traffic.

use std::fmt;
use std::num::NonZeroU64;
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};

use lsp_types::notification::Notification as LspNotificationTrait;
use lsp_types::request::Request as LspRequestTrait;
use lsp_types::*;

static NEXT_OUTBOUND_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

/// Non-zero identifier allocated for a client-to-server LSP request.
///
/// Generated via [`LspRequestId::next`] across all features and editors so
/// concurrent requests sharing one [`crate::LspClient`] cannot collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LspRequestId(pub NonZeroU64);

impl LspRequestId {
    /// Allocate a fresh, monotonically increasing non-zero request ID.
    pub fn next() -> Self {
        loop {
            let raw = NEXT_OUTBOUND_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
            if let Some(nz) = NonZeroU64::new(raw) {
                return Self(nz);
            }
        }
    }

    pub const fn new(id: NonZeroU64) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for LspRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Non-zero identifier allocated for a server-to-client inbound request.
///
/// Distinct from [`LspRequestId`] so outbound client request IDs cannot be
/// confused with inbound server request IDs at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LspInboundRequestId(pub NonZeroU64);

impl LspInboundRequestId {
    pub const fn new(id: NonZeroU64) -> Self {
        Self(id)
    }

    pub(crate) fn next_from(counter: &AtomicU64) -> Self {
        loop {
            let raw = counter.fetch_add(1, Ordering::Relaxed);
            if let Some(nz) = NonZeroU64::new(raw) {
                return Self(nz);
            }
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for LspInboundRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Monotonically increasing document version per LSP `VersionedTextDocumentIdentifier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LspDocumentVersion(pub i32);

impl LspDocumentVersion {
    pub const INITIAL: Self = Self(1);

    pub const fn new(version: i32) -> Self {
        Self(version)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    pub fn advance(&mut self) -> Self {
        self.0 += 1;
        *self
    }
}

impl Default for LspDocumentVersion {
    fn default() -> Self {
        Self::INITIAL
    }
}

impl fmt::Display for LspDocumentVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Language identifier string sent in `textDocument/didOpen` (e.g. `"rust"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LspLanguageId(pub String);

impl LspLanguageId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl From<&str> for LspLanguageId {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl From<String> for LspLanguageId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for LspLanguageId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Deref for LspLanguageId {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Display for LspLanguageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 0-indexed Unicode scalar offset into a `ropey::Rope`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharOffset(pub usize);

impl CharOffset {
    pub const fn new(offset: usize) -> Self {
        Self(offset)
    }

    pub const fn get(self) -> usize {
        self.0
    }
}

impl fmt::Display for CharOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 0-indexed UTF-8 byte offset into a `ropey::Rope`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteOffset(pub usize);

impl ByteOffset {
    pub const fn new(offset: usize) -> Self {
        Self(offset)
    }

    pub const fn get(self) -> usize {
        self.0
    }
}

impl fmt::Display for ByteOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// JSON-RPC / LSP error code returned by the language server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JsonRpcErrorCode(pub i32);

impl JsonRpcErrorCode {
    pub const REQUEST_CANCELLED: Self = Self(-32800);
    pub const CONTENT_MODIFIED: Self = Self(-32801);
    pub const SERVER_CANCELLED: Self = Self(-32802);
    pub const REQUEST_FAILED: Self = Self(-32803);

    pub const fn new(code: i32) -> Self {
        Self(code)
    }

    pub const fn get(self) -> i32 {
        self.0
    }

    pub const fn is_cancellation(self) -> bool {
        self.0 == Self::REQUEST_CANCELLED.0
            || self.0 == Self::CONTENT_MODIFIED.0
            || self.0 == Self::SERVER_CANCELLED.0
    }
}

impl fmt::Display for JsonRpcErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Typed identifier for every LSP client-to-server method supported by `bevy_lsp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LspMethod {
    Initialize,
    CancelRequest,
    Shutdown,
    Exit,
    DidOpen,
    DidChange,
    DidSave,
    DidClose,
    WillSave,
    WillSaveWaitUntil,
    DidChangeConfiguration,
    DidChangeWatchedFiles,
    DidChangeWorkspaceFolders,
    Completion,
    ResolveCompletionItem,
    Hover,
    SignatureHelp,
    GotoDeclaration,
    GotoDefinition,
    GotoTypeDefinition,
    GotoImplementation,
    References,
    DocumentHighlight,
    DocumentSymbol,
    WorkspaceSymbol,
    WorkspaceSymbolResolve,
    FoldingRange,
    SelectionRange,
    CodeAction,
    CodeActionResolve,
    Formatting,
    RangeFormatting,
    OnTypeFormatting,
    ExecuteCommand,
    InlayHint,
    InlayHintResolve,
    DocumentLink,
    DocumentLinkResolve,
    DocumentColor,
    ColorPresentation,
    LinkedEditingRange,
    Moniker,
    PrepareRename,
    Rename,
    PrepareCallHierarchy,
    CallHierarchyIncomingCalls,
    CallHierarchyOutgoingCalls,
    PrepareTypeHierarchy,
    TypeHierarchySupertypes,
    TypeHierarchySubtypes,
    SemanticTokensFull,
    SemanticTokensFullDelta,
    SemanticTokensRange,
    DocumentDiagnostic,
    WorkspaceDiagnostic,
    WorkDoneProgressCancel,
}

impl LspMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Initialize => request::Initialize::METHOD,
            Self::CancelRequest => notification::Cancel::METHOD,
            Self::Shutdown => request::Shutdown::METHOD,
            Self::Exit => notification::Exit::METHOD,
            Self::DidOpen => notification::DidOpenTextDocument::METHOD,
            Self::DidChange => notification::DidChangeTextDocument::METHOD,
            Self::DidSave => notification::DidSaveTextDocument::METHOD,
            Self::DidClose => notification::DidCloseTextDocument::METHOD,
            Self::WillSave => notification::WillSaveTextDocument::METHOD,
            Self::WillSaveWaitUntil => request::WillSaveWaitUntil::METHOD,
            Self::DidChangeConfiguration => notification::DidChangeConfiguration::METHOD,
            Self::DidChangeWatchedFiles => notification::DidChangeWatchedFiles::METHOD,
            Self::DidChangeWorkspaceFolders => notification::DidChangeWorkspaceFolders::METHOD,
            Self::Completion => request::Completion::METHOD,
            Self::ResolveCompletionItem => request::ResolveCompletionItem::METHOD,
            Self::Hover => request::HoverRequest::METHOD,
            Self::SignatureHelp => request::SignatureHelpRequest::METHOD,
            Self::GotoDeclaration => request::GotoDeclaration::METHOD,
            Self::GotoDefinition => request::GotoDefinition::METHOD,
            Self::GotoTypeDefinition => request::GotoTypeDefinition::METHOD,
            Self::GotoImplementation => request::GotoImplementation::METHOD,
            Self::References => request::References::METHOD,
            Self::DocumentHighlight => request::DocumentHighlightRequest::METHOD,
            Self::DocumentSymbol => request::DocumentSymbolRequest::METHOD,
            Self::WorkspaceSymbol => request::WorkspaceSymbolRequest::METHOD,
            Self::WorkspaceSymbolResolve => request::WorkspaceSymbolResolve::METHOD,
            Self::FoldingRange => request::FoldingRangeRequest::METHOD,
            Self::SelectionRange => request::SelectionRangeRequest::METHOD,
            Self::CodeAction => request::CodeActionRequest::METHOD,
            Self::CodeActionResolve => request::CodeActionResolveRequest::METHOD,
            Self::Formatting => request::Formatting::METHOD,
            Self::RangeFormatting => request::RangeFormatting::METHOD,
            Self::OnTypeFormatting => request::OnTypeFormatting::METHOD,
            Self::ExecuteCommand => request::ExecuteCommand::METHOD,
            Self::InlayHint => request::InlayHintRequest::METHOD,
            Self::InlayHintResolve => request::InlayHintResolveRequest::METHOD,
            Self::DocumentLink => request::DocumentLinkRequest::METHOD,
            Self::DocumentLinkResolve => request::DocumentLinkResolve::METHOD,
            Self::DocumentColor => request::DocumentColor::METHOD,
            Self::ColorPresentation => request::ColorPresentationRequest::METHOD,
            Self::LinkedEditingRange => request::LinkedEditingRange::METHOD,
            Self::Moniker => request::MonikerRequest::METHOD,
            Self::PrepareRename => request::PrepareRenameRequest::METHOD,
            Self::Rename => request::Rename::METHOD,
            Self::PrepareCallHierarchy => request::CallHierarchyPrepare::METHOD,
            Self::CallHierarchyIncomingCalls => request::CallHierarchyIncomingCalls::METHOD,
            Self::CallHierarchyOutgoingCalls => request::CallHierarchyOutgoingCalls::METHOD,
            Self::PrepareTypeHierarchy => request::TypeHierarchyPrepare::METHOD,
            Self::TypeHierarchySupertypes => request::TypeHierarchySupertypes::METHOD,
            Self::TypeHierarchySubtypes => request::TypeHierarchySubtypes::METHOD,
            Self::SemanticTokensFull => request::SemanticTokensFullRequest::METHOD,
            Self::SemanticTokensFullDelta => request::SemanticTokensFullDeltaRequest::METHOD,
            Self::SemanticTokensRange => request::SemanticTokensRangeRequest::METHOD,
            Self::DocumentDiagnostic => request::DocumentDiagnosticRequest::METHOD,
            Self::WorkspaceDiagnostic => request::WorkspaceDiagnosticRequest::METHOD,
            Self::WorkDoneProgressCancel => notification::WorkDoneProgressCancel::METHOD,
        }
    }
}

impl fmt::Display for LspMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
