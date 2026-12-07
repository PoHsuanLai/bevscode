pub use crate::highlight::{highlight_ranges, overlay_highlights, HighlightRange, HighlightSpans};
pub use crate::language::TreeSitterGrammar;
pub use crate::pipeline::{
    byte_to_point, ParseSource, ParseSourceComp, Parsing, SyntaxTree, SyntaxTreeUpdated,
};
pub use crate::plugin::{SyntaxParseSystems, TreeSitterPlugin};
pub use crate::tree_sitter::TreeSitterProvider;
