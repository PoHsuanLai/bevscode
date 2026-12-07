//! Diagnostics as a provider-agnostic model (design D15).
//!
//! An editor's [`Diagnostics`] are its problems: a char range, a
//! [`Severity`], a message and where it came from. Whoever finds problems
//! fills them: the LSP adapter for a language server, or a host's own linter
//! or compiler output. The editor draws them (a squiggle under the range,
//! an icon and a bar in the gutter, tinted by [`DiagnosticColors`]) and
//! nothing here knows about LSP.
//!
//! Ranges are char offsets into the editor's buffer at the time they were
//! set; edits move them with the text they're on
//! ([`crate::char_offsets`]) until the provider replaces them (the LSP
//! adapter clears its own as soon as the text changes, until the server
//! publishes again).

use std::ops::Range;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// How bad a [`Diagnostic`] is. Ordered from least to most severe, so the
/// worst of several is their `max`.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Reflect,
    Serialize,
    Deserialize,
)]
#[reflect(Debug, Default, PartialEq, Hash)]
pub enum Severity {
    #[default]
    Hint,
    Information,
    Warning,
    Error,
}

/// One problem in an editor's text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect, Serialize, Deserialize)]
#[reflect(Debug, Default, PartialEq)]
pub struct Diagnostic {
    /// Char offsets into the buffer. An empty range marks a point; it is
    /// drawn under its line's text.
    pub range: Range<usize>,
    pub severity: Severity,
    pub message: String,
    /// Who reported it (`rustc`, `clippy`, a linter's name).
    pub source: Option<String>,
    /// The reporter's code for it (`E0308`).
    pub code: Option<String>,
}

/// An editor's diagnostics. Replace the list to update them; the views
/// redraw when it changes.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Deref, DerefMut, Reflect)]
#[reflect(Component, Debug, Default, PartialEq)]
pub struct Diagnostics(pub Vec<Diagnostic>);

/// Colours of diagnostics by [`Severity`]: their squiggles, gutter icons
/// and bars.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct DiagnosticColors {
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub hint: Color,
}

impl Default for DiagnosticColors {
    fn default() -> Self {
        Self {
            error: Color::srgb_u8(245, 90, 90),
            warning: Color::srgb(0.918, 0.706, 0.282),
            info: Color::srgb(0.349, 0.706, 0.929),
            hint: Color::srgb(0.631, 0.631, 0.671),
        }
    }
}

impl DiagnosticColors {
    /// The colour for `severity`.
    pub fn of(&self, severity: Severity) -> Color {
        match severity {
            Severity::Error => self.error,
            Severity::Warning => self.warning,
            Severity::Information => self.info,
            Severity::Hint => self.hint,
        }
    }
}

/// Registers the model and schedules its views: the squiggles (with the
/// other decoration layers) and the gutter's icons and bars.
pub struct DiagnosticsPlugin;

impl Plugin for DiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<Severity>()
            .register_type::<Diagnostic>()
            .register_type::<Diagnostics>()
            .register_type::<DiagnosticColors>()
            .add_observer(crate::char_offsets::shift_models_on_edit)
            .add_systems(
                PostUpdate,
                crate::plugin::diagnostic_underlines::update_diagnostic_underlines
                    .in_set(crate::display_map::DecorationSystems),
            )
            .add_systems(
                Update,
                crate::plugin::gutter_decorations::sync_diagnostic_glyphs
                    .in_set(crate::plugin::ApplyStateSet),
            );
    }
}
