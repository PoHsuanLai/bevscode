//! Design tokens for the editor, markdown and terminal views, in Feathers' open
//! [`ThemeToken`] namespace (`bevscode.*` beside `feathers.*`).
//!
//! A token the theme has sets that colour on every themed widget. A token
//! it lacks leaves the colour to the widget: a decoration colour goes back
//! to being derived from the text and background, and the rest go back to
//! the widget's defaults. [`extend_dark_theme`](crate::extend_dark_theme)
//! adds the ones a dark theme needs.
//!
//! Tokens are read in the widget's surface context: Feathers'
//! [`ThemeContext`](bevy::feathers::theme::ThemeContext), propagated from
//! containers, picks the theme's overrides for that surface.

use bevy::feathers::theme::ThemeToken;

// Editor surface

/// Editor background.
pub const EDITOR_BG: ThemeToken = ThemeToken::new_static("bevscode.editor.bg");
/// Editor text without a syntax colour.
pub const EDITOR_TEXT: ThemeToken = ThemeToken::new_static("bevscode.editor.text");
/// Caret.
pub const EDITOR_CARET: ThemeToken = ThemeToken::new_static("bevscode.editor.caret");
/// Selection background.
pub const EDITOR_SELECTION: ThemeToken = ThemeToken::new_static("bevscode.editor.selection");

// Editor decorations (derived from text and background when absent)

/// Line numbers and fold chevrons.
pub const EDITOR_LINE_NUMBERS: ThemeToken = ThemeToken::new_static("bevscode.editor.line_numbers");
/// The caret line's number.
pub const EDITOR_LINE_NUMBERS_ACTIVE: ThemeToken =
    ThemeToken::new_static("bevscode.editor.line_numbers.active");
/// The line between gutter and text.
pub const EDITOR_SEPARATOR: ThemeToken = ThemeToken::new_static("bevscode.editor.separator");
/// Indent guides.
pub const EDITOR_INDENT_GUIDE: ThemeToken = ThemeToken::new_static("bevscode.editor.indent_guide");
/// The matched bracket pair.
pub const EDITOR_BRACKET_MATCH: ThemeToken =
    ThemeToken::new_static("bevscode.editor.bracket_match");
/// The band behind the caret's line.
pub const EDITOR_LINE_HIGHLIGHT: ThemeToken =
    ThemeToken::new_static("bevscode.editor.line_highlight");
/// The band across a folded region's visible line.
pub const EDITOR_FOLD_BG: ThemeToken = ThemeToken::new_static("bevscode.editor.fold.bg");
/// Whitespace markers.
pub const EDITOR_WHITESPACE: ThemeToken = ThemeToken::new_static("bevscode.editor.whitespace");
/// Link underline.
pub const EDITOR_LINK: ThemeToken = ThemeToken::new_static("bevscode.editor.link");

// Diagnostics (squiggles, gutter icons and bars)

/// Errors.
pub const DIAGNOSTIC_ERROR: ThemeToken = ThemeToken::new_static("bevscode.diagnostic.error");
/// Warnings.
pub const DIAGNOSTIC_WARNING: ThemeToken = ThemeToken::new_static("bevscode.diagnostic.warning");
/// Information.
pub const DIAGNOSTIC_INFO: ThemeToken = ThemeToken::new_static("bevscode.diagnostic.info");
/// Hints.
pub const DIAGNOSTIC_HINT: ThemeToken = ThemeToken::new_static("bevscode.diagnostic.hint");

// Syntax (editor captures and markdown code blocks)

/// Keywords.
pub const SYNTAX_KEYWORD: ThemeToken = ThemeToken::new_static("bevscode.syntax.keyword");
/// Control-flow keywords (`if`, `while`, `return`, ...). Editor only:
/// markdown code blocks colour them as keywords.
pub const SYNTAX_CONTROL: ThemeToken = ThemeToken::new_static("bevscode.syntax.control");
/// Functions and methods.
pub const SYNTAX_FUNCTION: ThemeToken = ThemeToken::new_static("bevscode.syntax.function");
/// Types, modules and namespaces.
pub const SYNTAX_TYPE: ThemeToken = ThemeToken::new_static("bevscode.syntax.type");
/// Constructors.
pub const SYNTAX_CONSTRUCTOR: ThemeToken = ThemeToken::new_static("bevscode.syntax.constructor");
/// Variables, parameters, fields and attributes.
pub const SYNTAX_VARIABLE: ThemeToken = ThemeToken::new_static("bevscode.syntax.variable");
/// Properties.
pub const SYNTAX_PROPERTY: ThemeToken = ThemeToken::new_static("bevscode.syntax.property");
/// Constants, booleans and numbers.
pub const SYNTAX_CONSTANT: ThemeToken = ThemeToken::new_static("bevscode.syntax.constant");
/// Strings and characters.
pub const SYNTAX_STRING: ThemeToken = ThemeToken::new_static("bevscode.syntax.string");
/// Escape sequences.
pub const SYNTAX_ESCAPE: ThemeToken = ThemeToken::new_static("bevscode.syntax.escape");
/// Comments.
pub const SYNTAX_COMMENT: ThemeToken = ThemeToken::new_static("bevscode.syntax.comment");
/// Operators.
pub const SYNTAX_OPERATOR: ThemeToken = ThemeToken::new_static("bevscode.syntax.operator");
/// Punctuation, delimiters and brackets.
pub const SYNTAX_PUNCTUATION: ThemeToken = ThemeToken::new_static("bevscode.syntax.punctuation");
/// Labels.
pub const SYNTAX_LABEL: ThemeToken = ThemeToken::new_static("bevscode.syntax.label");
/// Embedded code, includes and preprocessor directives.
pub const SYNTAX_EMBEDDED: ThemeToken = ThemeToken::new_static("bevscode.syntax.embedded");

/// Each syntax token with the editor captures it colours. A capture's
/// dotted children without their own entry follow it
/// (`keyword` → `keyword.return`). The groups match the editor's presets,
/// so a theme with one token keeps the preset's other distinctions.
pub const SYNTAX_CAPTURES: &[(ThemeToken, &[&str])] = &[
    (SYNTAX_KEYWORD, &["keyword"]),
    (
        SYNTAX_CONTROL,
        &["keyword.control", "conditional", "repeat", "exception"],
    ),
    (SYNTAX_FUNCTION, &["function", "method"]),
    (
        SYNTAX_TYPE,
        &[
            "type",
            "class",
            "interface",
            "struct",
            "enum",
            "namespace",
            "module",
        ],
    ),
    (SYNTAX_CONSTRUCTOR, &["constructor"]),
    (
        SYNTAX_VARIABLE,
        &[
            "variable",
            "parameter",
            "field",
            "attribute",
            "tag",
            "decorator",
        ],
    ),
    (SYNTAX_PROPERTY, &["property"]),
    (SYNTAX_CONSTANT, &["constant", "boolean", "number", "float"]),
    (SYNTAX_STRING, &["string", "character"]),
    (SYNTAX_ESCAPE, &["escape", "string.escape"]),
    (SYNTAX_COMMENT, &["comment", "note", "warning", "danger"]),
    (SYNTAX_OPERATOR, &["operator"]),
    (SYNTAX_PUNCTUATION, &["punctuation", "delimiter", "bracket"]),
    (SYNTAX_LABEL, &["label"]),
    (
        SYNTAX_EMBEDDED,
        &["embedded", "include", "preproc", "special"],
    ),
];

// Markdown

/// Markdown text.
pub const MARKDOWN_TEXT: ThemeToken = ThemeToken::new_static("bevscode.markdown.text");
/// Link text.
pub const MARKDOWN_LINK: ThemeToken = ThemeToken::new_static("bevscode.markdown.link");
/// Code-block and table-header background.
pub const MARKDOWN_CODE_BG: ThemeToken = ThemeToken::new_static("bevscode.markdown.code.bg");
/// Code-block and table border.
pub const MARKDOWN_CODE_BORDER: ThemeToken =
    ThemeToken::new_static("bevscode.markdown.code.border");
/// Background behind inline code.
pub const MARKDOWN_INLINE_CODE_BG: ThemeToken =
    ThemeToken::new_static("bevscode.markdown.inline_code.bg");
/// Block-quote bar.
pub const MARKDOWN_BLOCKQUOTE_BORDER: ThemeToken =
    ThemeToken::new_static("bevscode.markdown.blockquote.border");
/// Horizontal rules.
pub const MARKDOWN_RULE: ThemeToken = ThemeToken::new_static("bevscode.markdown.rule");

// Terminal

/// Terminal background (its node and the cells with a default background).
pub const TERMINAL_BG: ThemeToken = ThemeToken::new_static("bevscode.terminal.bg");
/// Terminal text with the default foreground.
pub const TERMINAL_TEXT: ThemeToken = ThemeToken::new_static("bevscode.terminal.text");
/// Terminal caret.
pub const TERMINAL_CARET: ThemeToken = ThemeToken::new_static("bevscode.terminal.caret");
/// Terminal selection background.
pub const TERMINAL_SELECTION: ThemeToken = ThemeToken::new_static("bevscode.terminal.selection");
/// The 16 ANSI colours, in palette order: black, red, green, yellow, blue,
/// magenta, cyan, white, then the bright eight.
pub const TERMINAL_ANSI: [ThemeToken; 16] = [
    ThemeToken::new_static("bevscode.terminal.ansi.black"),
    ThemeToken::new_static("bevscode.terminal.ansi.red"),
    ThemeToken::new_static("bevscode.terminal.ansi.green"),
    ThemeToken::new_static("bevscode.terminal.ansi.yellow"),
    ThemeToken::new_static("bevscode.terminal.ansi.blue"),
    ThemeToken::new_static("bevscode.terminal.ansi.magenta"),
    ThemeToken::new_static("bevscode.terminal.ansi.cyan"),
    ThemeToken::new_static("bevscode.terminal.ansi.white"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_black"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_red"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_green"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_yellow"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_blue"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_magenta"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_cyan"),
    ThemeToken::new_static("bevscode.terminal.ansi.bright_white"),
];
