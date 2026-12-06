//! Syntax colours: tree-sitter capture name → colour.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::LazyLock;

/// Colours for tree-sitter captures, keyed by capture name. A capture
/// without its own entry uses its nearest dotted parent's
/// (`keyword.control.rust` → `keyword.control` → `keyword`), and one with
/// none uses the editor's `TextColor`.
///
/// Optional on the editor: without one, [`SyntaxColors::dark`] or
/// [`SyntaxColors::light`] applies, picked by the editor's background
/// luminance. `Default` is the dark preset, so
/// `SyntaxColors::default().with("keyword", red)` changes one colour;
/// [`SyntaxColors::empty`] starts from nothing.
#[derive(Component, Clone, Debug, PartialEq, Reflect, serde::Serialize, serde::Deserialize)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct SyntaxColors(pub HashMap<String, Color>);

impl Default for SyntaxColors {
    fn default() -> Self {
        Self::dark().clone()
    }
}

static DARK: LazyLock<SyntaxColors> = LazyLock::new(|| {
    let keyword = Color::srgb(0.337, 0.612, 0.839);
    let function = Color::srgb(0.863, 0.863, 0.667);
    let type_name = Color::srgb(0.306, 0.788, 0.690);
    let variable = Color::srgb(0.612, 0.863, 0.996);
    let constant = Color::srgb(0.310, 0.757, 1.0);
    let string = Color::srgb(0.808, 0.569, 0.471);
    let comment = Color::srgb(0.416, 0.600, 0.333);
    let plain = Color::srgb(0.831, 0.831, 0.831);
    let escape = Color::srgb(0.851, 0.486, 0.682);
    SyntaxColors::from_groups(&[
        (
            &["keyword", "conditional", "repeat", "exception", "label"],
            keyword,
        ),
        (&["function", "method"], function),
        (
            &[
                "type",
                "class",
                "interface",
                "struct",
                "enum",
                "namespace",
                "module",
                "constructor",
            ],
            type_name,
        ),
        (
            &[
                "variable",
                "parameter",
                "field",
                "property",
                "attribute",
                "tag",
                "decorator",
            ],
            variable,
        ),
        (&["constant", "boolean", "number", "float"], constant),
        (&["string", "character"], string),
        (&["comment", "note", "warning", "danger"], comment),
        (
            &[
                "operator",
                "punctuation",
                "delimiter",
                "bracket",
                "special",
                "embedded",
                "include",
                "preproc",
            ],
            plain,
        ),
        (&["escape"], escape),
    ])
});

static LIGHT: LazyLock<SyntaxColors> = LazyLock::new(|| {
    let keyword = Color::srgb(0.0, 0.0, 1.0);
    let control = Color::srgb(0.686, 0.0, 0.859);
    let function = Color::srgb(0.475, 0.369, 0.149);
    let type_name = Color::srgb(0.149, 0.498, 0.600);
    let variable = Color::srgb(0.0, 0.063, 0.502);
    let constant = Color::srgb(0.035, 0.525, 0.345);
    let string = Color::srgb(0.639, 0.082, 0.082);
    let comment = Color::srgb(0.0, 0.502, 0.0);
    let plain = Color::srgb(0.0, 0.0, 0.0);
    let escape = Color::srgb(0.933, 0.0, 0.0);
    SyntaxColors::from_groups(&[
        (&["keyword", "label"], keyword),
        (
            &["conditional", "repeat", "exception", "keyword.control"],
            control,
        ),
        (&["function", "method"], function),
        (
            &[
                "type",
                "class",
                "interface",
                "struct",
                "enum",
                "namespace",
                "module",
                "constructor",
            ],
            type_name,
        ),
        (
            &[
                "variable",
                "parameter",
                "field",
                "property",
                "attribute",
                "tag",
                "decorator",
            ],
            variable,
        ),
        (&["constant", "boolean", "number", "float"], constant),
        (&["string", "character"], string),
        (&["comment", "note", "warning", "danger"], comment),
        (
            &[
                "operator",
                "punctuation",
                "delimiter",
                "bracket",
                "special",
                "embedded",
                "include",
                "preproc",
            ],
            plain,
        ),
        (&["escape"], escape),
    ])
});

impl SyntaxColors {
    fn from_groups(groups: &[(&[&str], Color)]) -> Self {
        Self(
            groups
                .iter()
                .flat_map(|(names, color)| names.iter().map(|name| (name.to_string(), *color)))
                .collect(),
        )
    }

    /// No colours: every capture uses the editor's `TextColor`.
    pub fn empty() -> Self {
        Self(HashMap::default())
    }

    /// The preset for dark backgrounds.
    pub fn dark() -> &'static SyntaxColors {
        &DARK
    }

    /// The preset for light backgrounds.
    pub fn light() -> &'static SyntaxColors {
        &LIGHT
    }

    /// The preset suiting `background`.
    pub fn for_background(background: Color) -> &'static SyntaxColors {
        if super::is_light(background) {
            Self::light()
        } else {
            Self::dark()
        }
    }

    /// The colour of `capture`, or of its nearest dotted parent.
    pub fn color_for(&self, capture: &str) -> Option<Color> {
        let mut name = capture;
        loop {
            if let Some(color) = self.0.get(name) {
                return Some(*color);
            }
            name = &name[..name.rfind('.')?];
        }
    }

    /// Set the colour of `capture` (and of its children without their own).
    pub fn with(mut self, capture: impl Into<String>, color: Color) -> Self {
        self.0.insert(capture.into(), color);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_fall_back_to_their_parent() {
        let red = Color::srgb(1.0, 0.0, 0.0);
        let colors = SyntaxColors::empty().with("keyword", red);
        assert_eq!(colors.color_for("keyword.control.rust"), Some(red));
        assert_eq!(colors.color_for("keyword"), Some(red));
        assert_eq!(colors.color_for("string"), None);
    }

    #[test]
    fn the_default_is_the_dark_preset() {
        assert_eq!(&SyntaxColors::default(), SyntaxColors::dark());
    }

    #[test]
    fn the_preset_follows_the_background() {
        assert_eq!(
            SyntaxColors::for_background(Color::WHITE),
            SyntaxColors::light()
        );
        assert_eq!(
            SyntaxColors::for_background(Color::BLACK),
            SyntaxColors::dark()
        );
        // The light preset's control keywords differ from plain keywords.
        let light = SyntaxColors::light();
        assert_ne!(
            light.color_for("keyword.control"),
            light.color_for("keyword")
        );
    }
}
