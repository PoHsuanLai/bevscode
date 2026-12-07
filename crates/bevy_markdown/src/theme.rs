//! Theme components controlling markdown rendering.
//!
//! Sizes come from the view's own `TextFont` (the body font and size) and
//! `LineHeight`: headings are multiples of that size ([`HEADING_SCALES`]),
//! and gaps are `Val::Em`, so one `font_size` scales the whole document.
//! [`MarkdownFonts`] adds the faces the body font doesn't cover, and
//! [`MarkdownColors`] the colours. Each is `#[require]`d by
//! [`crate::Markdown`] and defaults on its own.

use bevy::prelude::*;
use bevy::text::LineHeight;

use crate::highlight::CodeColors;
use crate::parse::InlineStyle;

/// H1 to H6 sizes, as multiples of the view's `TextFont::font_size`.
pub const HEADING_SCALES: [f32; 6] = [2.0, 1.5, 1.25, 1.0, 0.9, 0.85];

/// The view's line height when it has no `LineHeight`.
pub const DEFAULT_LINE_HEIGHT: LineHeight = LineHeight::RelativeToFont(1.4);

/// Inline code size, as a multiple of the surrounding text's.
pub const INLINE_CODE_SCALE: f32 = 0.92;

/// Faces beyond the body font (the view's `TextFont::font`): `mono` for
/// code, and optional `bold`/`italic`/`bold_italic` faces, falling back to
/// the body font when `None`.
#[derive(Component, Clone, Debug, Default)]
pub struct MarkdownFonts {
    /// Bevy's default font (a monospace subset of Fira Mono) by default.
    pub mono: FontSource,
    pub bold: Option<Handle<Font>>,
    pub italic: Option<Handle<Font>>,
    pub bold_italic: Option<Handle<Font>>,
}

#[derive(Component, Clone, Debug)]
pub struct MarkdownColors {
    pub text: Color,
    pub link: Color,
    pub code_bg: Color,
    /// `Color::NONE` (default) draws no border around code blocks.
    pub code_border: Color,
    pub inline_code_bg: Color,
    pub blockquote_border: Color,
    pub hr: Color,
}

impl Default for MarkdownColors {
    fn default() -> Self {
        Self {
            text: Color::srgb(0.90, 0.90, 0.92),
            link: Color::srgb(0.40, 0.70, 1.00),
            code_bg: Color::srgba(0.10, 0.11, 0.14, 0.85),
            code_border: Color::NONE,
            inline_code_bg: Color::srgba(0.18, 0.20, 0.24, 0.85),
            blockquote_border: Color::srgb(0.45, 0.48, 0.55),
            hr: Color::srgb(0.30, 0.32, 0.38),
        }
    }
}

/// A view's theme, borrowed together for
/// [`spawn_markdown`](crate::spawn_markdown).
#[derive(Clone, Copy)]
pub struct MarkdownTheme<'a> {
    /// The body font and size: the view's `TextFont`.
    pub text: &'a TextFont,
    /// The view's `LineHeight`.
    pub line_height: LineHeight,
    pub fonts: &'a MarkdownFonts,
    pub colors: &'a MarkdownColors,
    pub code: &'a CodeColors,
}

impl MarkdownTheme<'_> {
    /// The body font, `scale` times the body size, with `source` as face.
    pub(crate) fn font(&self, source: FontSource, scale: f32) -> TextFont {
        TextFont {
            font: source,
            font_size: self.text.font_size * scale,
            ..self.text.clone()
        }
    }

    /// The body face at `scale` times the body size.
    pub(crate) fn body(&self, scale: f32) -> TextFont {
        self.font(self.text.font.clone(), scale)
    }

    /// The code face at `scale` times the body size.
    pub(crate) fn mono(&self, scale: f32) -> TextFont {
        self.font(self.fonts.mono.clone(), scale)
    }

    /// The face for a run's style (headings bold), at `scale`.
    pub(crate) fn face(&self, style: InlineStyle, heading: bool, scale: f32) -> TextFont {
        let fonts = self.fonts;
        let bold = style.bold || heading;
        let handle = match (bold, style.italic) {
            (true, true) => fonts
                .bold_italic
                .clone()
                .or_else(|| fonts.bold.clone())
                .or_else(|| fonts.italic.clone()),
            (true, false) => fonts.bold.clone(),
            (false, true) => fonts.italic.clone(),
            (false, false) => None,
        };
        match handle {
            Some(handle) => self.font(FontSource::Handle(handle), scale),
            None => self.body(scale),
        }
    }
}
