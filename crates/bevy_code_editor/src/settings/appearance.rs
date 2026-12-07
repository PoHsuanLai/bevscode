//! The editor's colours, as Bevy components with derived defaults.
//!
//! - Background and default text colour are Bevy's [`BackgroundColor`] and
//!   [`TextColor`] on the editor entity.
//! - Caret and selection are `bevy_instanced_text`'s `TextCursorColor` /
//!   `TextSelectionColor` (Bevy's `TextCursorStyle` wins when present).
//! - The editor's own decorations (gutter, guides, whitespace,
//!   bracket match, fold band, links) are [`EditorDecorationColors`]. Each
//!   field left `None` is derived from the text and background colours, so
//!   changing those two restyles a light or dark editor consistently.
//! - Syntax colours are [`SyntaxColors`](super::SyntaxColors); without one,
//!   a dark or light preset is picked by the background's luminance.

use bevy::color::{Mix, Oklaba};
use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy::text::TextColor;

/// The editor background the `CodeEditor` marker requires.
pub const DEFAULT_BACKGROUND: Color = Color::srgb(9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0);
/// The default text colour the `CodeEditor` marker requires.
pub const DEFAULT_FOREGROUND: Color = Color::srgb(250.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0);
/// The caret colour the `CodeEditor` marker requires.
pub const DEFAULT_CARET: Color = Color::srgb(0.682, 0.686, 0.678);
/// The selection colour the `CodeEditor` marker requires.
pub const DEFAULT_SELECTION: Color = Color::srgba(0.149, 0.310, 0.471, 1.0);

/// Colours of the editor's decorations. `None` (the default) derives the
/// colour from the editor's [`TextColor`] and [`BackgroundColor`]; see
/// [`DecorationPalette`].
#[derive(
    Component, Clone, Debug, Default, PartialEq, Reflect, serde::Serialize, serde::Deserialize,
)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct EditorDecorationColors {
    /// Line numbers and fold chevrons.
    pub line_numbers: Option<Color>,
    /// The caret line's number.
    pub line_numbers_active: Option<Color>,
    /// The line between gutter and text. Unset, it's the background: no
    /// line, as in VS Code, Zed and CodeMirror, but the 1 px column still
    /// covers whatever is behind the gutter's row.
    pub separator: Option<Color>,
    /// Indent guides, and rulers without their own colour.
    pub indent_guide: Option<Color>,
    /// The matched bracket pair's box and underline.
    pub bracket_match: Option<Color>,
    /// The band behind the caret's line (`CursorLine::render_line_highlight`).
    pub line_highlight: Option<Color>,
    /// Band across the visible line of a folded region.
    pub fold_background: Option<Color>,
    /// Whitespace markers.
    pub whitespace: Option<Color>,
    /// Link underline. Hue-bearing, so its default is a fixed blue rather
    /// than a mix.
    pub link: Option<Color>,
}

/// [`EditorDecorationColors`] with every colour resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecorationPalette {
    pub line_numbers: Color,
    pub line_numbers_active: Color,
    pub separator: Color,
    pub indent_guide: Color,
    pub bracket_match: Color,
    pub line_highlight: Color,
    pub fold_background: Color,
    pub whitespace: Color,
    pub link: Color,
}

/// The default link underline colour.
pub const DEFAULT_LINK: Color = Color::srgba(0.29, 0.56, 0.89, 0.6);

/// `t` of the way from `background` to `foreground`, mixed perceptually.
pub fn mix(background: Color, foreground: Color, t: f32) -> Color {
    Oklaba::from(background)
        .mix(&Oklaba::from(foreground), t)
        .into()
}

/// A translucent colour that, drawn over `background`, is as light as
/// [`mix`]`(background, foreground, t)`: `t` of the way to `foreground`.
///
/// Bevy blends in linear light, so a plain `t` alpha looks several times
/// stronger on a dark background than it does in CSS or other editors (5%
/// white over near-black shows as about 25% grey). The strength is solved on
/// luminance instead; the hue stays `foreground`'s, so for a coloured
/// `foreground` the result is as light as the Oklab mix but not exactly its
/// colour.
///
/// A faint tint would then need an alpha under 1%, which text renderers
/// round away or discard, so below [`MIN_TINT_ALPHA`] the colour moves
/// toward `background` and the alpha stays at the minimum. Over
/// `background` that draws the same; over anything else (a selection, a
/// transparent editor) it pulls that a quarter of the way to `background`.
pub fn tint(background: Color, foreground: Color, t: f32) -> Color {
    let luminance = |c: LinearRgba| 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
    let (under, over) = (LinearRgba::from(background), LinearRgba::from(foreground));
    let (bg, fg) = (luminance(under), luminance(over));
    let target = luminance(LinearRgba::from(mix(background, foreground, t)));
    let strength = if (fg - bg).abs() < 1e-4 {
        t
    } else {
        ((target - bg) / (fg - bg)).clamp(0.0, 1.0)
    } * over.alpha;
    if strength >= MIN_TINT_ALPHA {
        return foreground.with_alpha(strength);
    }
    let k = strength / MIN_TINT_ALPHA;
    let channel = |u: f32, o: f32| u + (o - u) * k;
    LinearRgba::new(
        channel(under.red, over.red),
        channel(under.green, over.green),
        channel(under.blue, over.blue),
        MIN_TINT_ALPHA,
    )
    .into()
}

/// The least alpha [`tint`] gives: well above the 8-bit rounding and the 1%
/// discard of `bevy_instanced_text`'s quads.
pub const MIN_TINT_ALPHA: f32 = 0.25;

impl EditorDecorationColors {
    /// Resolve every colour against the editor's text and background.
    pub fn resolve(&self, foreground: Color, background: Color) -> DecorationPalette {
        let tint = |t: f32| tint(background, foreground, t);
        DecorationPalette {
            line_numbers: self
                .line_numbers
                .unwrap_or_else(|| mix(background, foreground, 0.5)),
            line_numbers_active: self
                .line_numbers_active
                .unwrap_or_else(|| mix(background, foreground, 0.9)),
            separator: self.separator.unwrap_or(background),
            indent_guide: self
                .indent_guide
                .unwrap_or_else(|| mix(background, foreground, 0.15)),
            bracket_match: self.bracket_match.unwrap_or_else(|| tint(0.2)),
            line_highlight: self.line_highlight.unwrap_or_else(|| tint(0.05)),
            fold_background: self.fold_background.unwrap_or_else(|| tint(0.08)),
            whitespace: self.whitespace.unwrap_or_else(|| tint(0.25)),
            link: self.link.unwrap_or(DEFAULT_LINK),
        }
    }
}

/// Whether `background` reads as light (so dark text and the light syntax
/// preset suit it): its Oklab lightness is above 0.6, about a 50% grey.
pub fn is_light(background: Color) -> bool {
    Oklaba::from(background).lightness > 0.6
}

/// An editor's colours, for systems that draw with them.
#[derive(QueryData)]
pub struct EditorColors {
    pub text: Ref<'static, TextColor>,
    pub background: Ref<'static, BackgroundColor>,
    pub decorations: Ref<'static, EditorDecorationColors>,
}

impl EditorColorsItem<'_, '_> {
    /// The decoration colours, resolved.
    pub fn palette(&self) -> DecorationPalette {
        self.decorations.resolve(self.text.0, self.background.0)
    }

    /// Whether any colour the palette derives from changed since the
    /// system last ran.
    pub fn changed(&self) -> bool {
        self.text.is_changed() || self.background.is_changed() || self.decorations.is_changed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_colours_follow_text_and_background() {
        let dark = EditorDecorationColors::default().resolve(Color::WHITE, Color::BLACK);
        let light = EditorDecorationColors::default().resolve(Color::BLACK, Color::WHITE);
        assert!(dark.line_numbers.luminance() > Color::BLACK.luminance());
        assert!(light.line_numbers.luminance() < Color::WHITE.luminance());
        assert!(dark.line_numbers_active.luminance() > dark.line_numbers.luminance());
        assert!(light.line_numbers_active.luminance() < light.line_numbers.luminance());
    }

    #[test]
    fn light_greys_count_as_light() {
        assert!(is_light(Color::srgb(0.73, 0.73, 0.73)));
        assert!(is_light(Color::hsl(0.0, 0.0, 0.6)));
        assert!(!is_light(Color::srgb(0.3, 0.3, 0.3)));
        assert!(!is_light(DEFAULT_BACKGROUND));
    }

    #[test]
    fn set_colours_win() {
        let red = Color::srgb(1.0, 0.0, 0.0);
        let colors = EditorDecorationColors {
            separator: Some(red),
            ..default()
        };
        assert_eq!(colors.resolve(Color::WHITE, Color::BLACK).separator, red);
    }

    /// No line between gutter and text unless one is set, and no hole
    /// either: the column is the editor's background, opaque.
    #[test]
    fn the_separator_is_the_background_by_default() {
        let palette =
            EditorDecorationColors::default().resolve(DEFAULT_FOREGROUND, DEFAULT_BACKGROUND);
        assert_eq!(palette.separator, DEFAULT_BACKGROUND);
    }

    /// What Bevy draws: `over` alpha-blended onto `under` in linear light.
    fn drawn(under: Color, over: Color) -> Color {
        let (u, o) = (LinearRgba::from(under), LinearRgba::from(over));
        let a = o.alpha;
        Color::LinearRgba(LinearRgba::rgb(
            o.red * a + u.red * (1.0 - a),
            o.green * a + u.green * (1.0 - a),
            o.blue * a + u.blue * (1.0 - a),
        ))
    }

    /// A tint drawn by Bevy looks like the perceptual mix it stands for:
    /// the caret line's band over near-black was a 5% alpha that showed as
    /// a 25% grey (`#404040` on `#09090b`).
    #[test]
    fn a_tint_draws_as_its_perceptual_mix() {
        for (background, foreground) in [
            (DEFAULT_BACKGROUND, DEFAULT_FOREGROUND),
            (Color::srgb(0.16, 0.16, 0.18), Color::srgb(0.9, 0.9, 0.9)),
            (Color::WHITE, Color::BLACK),
        ] {
            for t in [0.05, 0.08, 0.2, 0.5] {
                let shown = drawn(background, tint(background, foreground, t)).to_srgba();
                let meant = mix(background, foreground, t).to_srgba();
                assert!(
                    (shown.red - meant.red).abs() < 0.02,
                    "{t} over {background:?}: {shown:?} vs {meant:?}"
                );
            }
        }
        // A coloured foreground keeps its hue; the lightness still matches.
        let luminance = |c: Color| {
            let c = LinearRgba::from(c);
            0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue
        };
        let surface = Color::srgb(0.12, 0.12, 0.13);
        let accent = Color::srgb(0.2, 0.45, 0.9);
        for t in [0.05, 0.35] {
            let shown = luminance(drawn(surface, tint(surface, accent, t)));
            let meant = luminance(mix(surface, accent, t));
            assert!((shown - meant).abs() < 1e-3, "{t}: {shown} vs {meant}");
        }
        let band = EditorDecorationColors::default()
            .resolve(DEFAULT_FOREGROUND, DEFAULT_BACKGROUND)
            .line_highlight;
        let shown = drawn(DEFAULT_BACKGROUND, band).to_srgba();
        assert!(shown.red < 0.12, "{shown:?}");
        // Drawn at all: the text renderer discards alphas under 1%.
        assert!(band.alpha() >= MIN_TINT_ALPHA, "{band:?}");
    }
}
