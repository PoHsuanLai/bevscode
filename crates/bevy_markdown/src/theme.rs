//! Theme components controlling markdown rendering.
//!
//! Sizes come from the view's own `TextFont` (the body font and size) and
//! `LineHeight`: headings are multiples of that size ([`HEADING_SCALES`]),
//! and gaps are `Val::Em`, so one `font_size` scales the whole document.
//! [`MarkdownFonts`] adds the faces the body font doesn't cover, and
//! the view's `TextColor` the colours, from which [`MarkdownColors`] and
//! [`CodeColors`] derive what isn't set. Each is `#[require]`d by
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
/// code, and optional `bold`/`italic`/`bold_italic` faces. Without them,
/// bold and italic runs keep the body font with `TextFont::weight` and
/// `style` set, which a font family or variable font resolves; a single
/// static face draws them regular.
#[derive(Component, Clone, Debug, Default)]
pub struct MarkdownFonts {
    /// Bevy's default font (a monospace subset of Fira Mono) by default.
    pub mono: FontSource,
    pub bold: Option<Handle<Font>>,
    pub italic: Option<Handle<Font>>,
    pub bold_italic: Option<Handle<Font>>,
}

/// Colours of a view's decorations. `None` (the default) derives the
/// colour from the view's `TextColor`, so a view restyles from one colour
/// and reads on a light or dark host alike; see [`MarkdownPalette`].
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct MarkdownColors {
    /// Link text. Hue-bearing, so its default is a blue for the text's
    /// lightness rather than a tint.
    pub link: Option<Color>,
    /// Code-block and table-header background.
    pub code_bg: Option<Color>,
    /// Code-block and table border; transparent by default, so code blocks
    /// have none.
    pub code_border: Option<Color>,
    /// Background behind inline code.
    pub inline_code_bg: Option<Color>,
    pub blockquote_border: Option<Color>,
    /// Horizontal rules.
    pub hr: Option<Color>,
}

/// [`MarkdownColors`] with every colour resolved against the text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkdownPalette {
    pub text: Color,
    pub link: Color,
    pub code_bg: Color,
    pub code_border: Color,
    pub inline_code_bg: Color,
    pub blockquote_border: Color,
    pub hr: Color,
}

/// Whether `text` is light text, meant for a dark background: its Oklab
/// lightness is above 0.6, about a 50% grey. Alpha is ignored. (The editor
/// asks the opposite question of its background, with the same threshold.)
pub fn is_light_text(text: Color) -> bool {
    bevy::color::Oklaba::from(text).lightness > 0.6
}

impl MarkdownColors {
    /// Resolve every colour against the view's text colour. Derived tints
    /// scale with the text's alpha, so fading the text fades them too.
    pub fn resolve(&self, text: Color) -> MarkdownPalette {
        let tint = |alpha: f32| text.with_alpha(text.alpha() * alpha);
        let link = if is_light_text(text) {
            Color::srgb(0.40, 0.70, 1.00)
        } else {
            Color::srgb(0.05, 0.36, 0.80)
        };
        MarkdownPalette {
            text,
            link: self.link.unwrap_or(link),
            code_bg: self.code_bg.unwrap_or_else(|| tint(0.07)),
            code_border: self.code_border.unwrap_or(Color::NONE),
            inline_code_bg: self.inline_code_bg.unwrap_or_else(|| tint(0.12)),
            blockquote_border: self.blockquote_border.unwrap_or_else(|| tint(0.35)),
            hr: self.hr.unwrap_or_else(|| tint(0.2)),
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
    pub colors: MarkdownPalette,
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

    /// The face for a run's style (headings bold), at `scale`: a face
    /// handle from [`MarkdownFonts`] when there is one, used as is; what no
    /// handle covers is asked of the font with `TextFont` weight / style, so
    /// a font family or variable font picks its bold or italic face.
    pub(crate) fn face(&self, style: InlineStyle, heading: bool, scale: f32) -> TextFont {
        let fonts = self.fonts;
        let bold = style.bold || heading;
        // The face handle chosen, and whether it is already bold / italic:
        // what it doesn't cover is asked of the font with weight / style.
        let (handle, has_bold, has_italic) = match (bold, style.italic) {
            (true, true) => {
                if let Some(h) = fonts.bold_italic.clone() {
                    (Some(h), true, true)
                } else if let Some(h) = fonts.bold.clone() {
                    (Some(h), true, false)
                } else {
                    (fonts.italic.clone(), false, fonts.italic.is_some())
                }
            }
            (true, false) => (fonts.bold.clone(), fonts.bold.is_some(), false),
            (false, true) => (fonts.italic.clone(), false, fonts.italic.is_some()),
            (false, false) => (None, false, false),
        };
        let mut font = match handle {
            Some(handle) => self.font(FontSource::Handle(handle), scale),
            None => self.body(scale),
        };
        if bold && !has_bold {
            font.weight = FontWeight::BOLD;
        }
        if style.italic && !has_italic {
            font.style = FontStyle::Italic;
        }
        font
    }
}
