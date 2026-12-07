//! Draws the editor's gutter nodes: an icon image on each `GutterIcon`, and
//! a chevron on each `GutterFoldChevron` that turns when its fold toggles.
//!
//! The icons are Iconoir icons (MIT; `assets/icons/LICENSE-ICONOIR`) baked
//! to white PNGs, embedded in the crate and tinted with each node's colour.
//! Hosts don't copy asset files.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::curve::{Curve, EaseFunction, EasingCurve};
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::ui::{Checked, UiTransform};
use bevy_code_editor::plugin::{GlyphKind, GutterFoldChevron, GutterIcon, GutterIconKind};

const PNG_DOT_FILL: &[u8] = include_bytes!("../assets/icons/dot-fill.png");
const PNG_TRIANGLE_RIGHT: &[u8] = include_bytes!("../assets/icons/triangle-right.png");
const PNG_X_CIRCLE_FILL: &[u8] = include_bytes!("../assets/icons/x-circle-fill.png");
const PNG_ALERT_FILL: &[u8] = include_bytes!("../assets/icons/alert-fill.png");
const PNG_INFO: &[u8] = include_bytes!("../assets/icons/info.png");
const PNG_LIGHT_BULB: &[u8] = include_bytes!("../assets/icons/light-bulb.png");
const PNG_DIFF_REMOVED: &[u8] = include_bytes!("../assets/icons/diff-removed.png");
const PNG_CHEVRON_DOWN: &[u8] = include_bytes!("../assets/icons/chevron-down.png");

/// The gutter's icon images, decoded the first frame the app has image
/// assets. Public so a host can draw its own gutter nodes with them.
#[derive(Resource, Default, Clone, Debug)]
pub struct IconAtlas {
    pub breakpoint: Handle<Image>,
    pub debug_current: Handle<Image>,
    pub diag_error: Handle<Image>,
    pub diag_warning: Handle<Image>,
    pub diag_info: Handle<Image>,
    pub diag_hint: Handle<Image>,
    pub diff_removed: Handle<Image>,
    pub chevron_down: Handle<Image>,
}

impl IconAtlas {
    /// The image for a gutter icon.
    pub fn handle_for(&self, kind: GutterIconKind) -> Handle<Image> {
        match kind {
            GutterIconKind::Glyph(GlyphKind::Breakpoint | GlyphKind::Custom) => {
                self.breakpoint.clone()
            }
            GutterIconKind::Glyph(GlyphKind::DebugCurrent) => self.debug_current.clone(),
            GutterIconKind::Glyph(GlyphKind::DiagnosticError) => self.diag_error.clone(),
            GutterIconKind::Glyph(GlyphKind::DiagnosticWarning) => self.diag_warning.clone(),
            GutterIconKind::Glyph(GlyphKind::DiagnosticInfo) => self.diag_info.clone(),
            GutterIconKind::Glyph(GlyphKind::DiagnosticHint) => self.diag_hint.clone(),
            GutterIconKind::Deleted => self.diff_removed.clone(),
        }
    }
}

/// Decodes one embedded white PNG.
fn load_icon(images: &mut Assets<Image>, bytes: &[u8]) -> Handle<Image> {
    let image = Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::default(),
    )
    .expect("embedded gutter icon is a valid PNG");
    images.add(image)
}

pub(crate) fn setup_icon_atlas(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(IconAtlas {
        breakpoint: load_icon(&mut images, PNG_DOT_FILL),
        debug_current: load_icon(&mut images, PNG_TRIANGLE_RIGHT),
        diag_error: load_icon(&mut images, PNG_X_CIRCLE_FILL),
        diag_warning: load_icon(&mut images, PNG_ALERT_FILL),
        diag_info: load_icon(&mut images, PNG_INFO),
        diag_hint: load_icon(&mut images, PNG_LIGHT_BULB),
        diff_removed: load_icon(&mut images, PNG_DIFF_REMOVED),
        chevron_down: load_icon(&mut images, PNG_CHEVRON_DOWN),
    });
}

/// Gives each changed `GutterIcon` its image and tint (all of them when the
/// atlas arrives).
pub(crate) fn draw_gutter_icons(
    atlas: Res<IconAtlas>,
    mut icons: Query<(Entity, Ref<GutterIcon>, Option<&mut ImageNode>)>,
    mut commands: Commands,
) {
    for (entity, icon, image) in &mut icons {
        if !(icon.is_changed() || atlas.is_changed()) {
            continue;
        }
        let handle = atlas.handle_for(icon.kind);
        match image {
            Some(mut image) => {
                if image.image != handle {
                    image.image = handle;
                }
                if image.color != icon.color {
                    image.color = icon.color;
                }
            }
            None => {
                commands
                    .entity(entity)
                    .insert(ImageNode::new(handle).with_color(icon.color));
            }
        }
    }
}

/// How long a chevron takes to turn.
pub const CHEVRON_TURN: Duration = Duration::from_millis(120);

/// A chevron's turn: 0 points down (expanded), −π/2 right (folded). Eases
/// from `start` to `target`; a new target mid-turn starts from where the
/// chevron is. A toggle moved to another line (the gutter reuses toggles
/// as it scrolls) snaps to that line's state instead of turning.
#[derive(Component, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct ChevronTurn {
    start: f32,
    current: f32,
    target: f32,
    elapsed: f32,
    /// The line the toggle showed when the turn last settled or started.
    line: usize,
}

/// Settled, pointing down.
impl Default for ChevronTurn {
    fn default() -> Self {
        Self::at(0.0, 0)
    }
}

impl ChevronTurn {
    fn at(angle: f32, line: usize) -> Self {
        Self {
            start: angle,
            current: angle,
            target: angle,
            elapsed: CHEVRON_TURN.as_secs_f32(),
            line,
        }
    }

    /// The angle now, in radians.
    pub fn angle(&self) -> f32 {
        self.current
    }
}

fn angle_for(expanded: bool) -> f32 {
    if expanded {
        0.0
    } else {
        -FRAC_PI_2
    }
}

type ToggleItem = (
    Entity,
    Ref<'static, GutterFoldChevron>,
    Has<Checked>,
    Has<ChevronTurn>,
    Option<&'static mut ImageNode>,
);

/// Gives each new or recoloured fold toggle its chevron, already turned
/// to its state.
pub(crate) fn draw_fold_chevrons(
    atlas: Res<IconAtlas>,
    mut toggles: Query<ToggleItem>,
    mut commands: Commands,
) {
    for (entity, toggle, expanded, turning, image) in &mut toggles {
        if !(toggle.is_changed() || atlas.is_changed()) {
            continue;
        }
        match image {
            Some(mut image) => {
                if image.color != toggle.color {
                    image.color = toggle.color;
                }
                if image.image != atlas.chevron_down {
                    image.image = atlas.chevron_down.clone();
                }
            }
            None => {
                commands
                    .entity(entity)
                    .insert(ImageNode::new(atlas.chevron_down.clone()).with_color(toggle.color));
            }
        }
        // Keyed on the turn, not the image: a toggle that came with its own
        // `ImageNode` still turns.
        if !turning {
            let angle = angle_for(expanded);
            commands.entity(entity).insert((
                ChevronTurn::at(angle, toggle.line),
                UiTransform::from_rotation(Rot2::radians(angle)),
            ));
        }
    }
}

/// Turns each chevron toward its toggle's state (`Checked` = expanded,
/// pointing down) along a cubic ease-out over [`CHEVRON_TURN`]; snaps when
/// the toggle now shows another line.
pub(crate) fn turn_fold_chevrons(
    time: Res<Time>,
    mut chevrons: Query<(
        &GutterFoldChevron,
        &mut ChevronTurn,
        &mut UiTransform,
        Has<Checked>,
    )>,
) {
    let duration = CHEVRON_TURN.as_secs_f32();
    for (toggle, mut turn, mut transform, expanded) in &mut chevrons {
        let target = angle_for(expanded);
        if turn.line != toggle.line {
            *turn = ChevronTurn::at(target, toggle.line);
            transform.rotation = Rot2::radians(target);
            continue;
        }
        if (turn.target - target).abs() > f32::EPSILON {
            turn.start = turn.current;
            turn.target = target;
            turn.elapsed = 0.0;
        }
        if turn.elapsed >= duration {
            continue;
        }
        turn.elapsed = (turn.elapsed + time.delta_secs()).min(duration);
        let t = turn.elapsed / duration;
        turn.current =
            EasingCurve::new(turn.start, turn.target, EaseFunction::CubicOut).sample_clamped(t);
        transform.rotation = Rot2::radians(turn.current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every embedded icon decodes to a white 96 px square (tinted by
    /// `ImageNode::color`).
    #[test]
    fn embedded_icons_decode() {
        let mut images = Assets::<Image>::default();
        for bytes in [
            PNG_DOT_FILL,
            PNG_TRIANGLE_RIGHT,
            PNG_X_CIRCLE_FILL,
            PNG_ALERT_FILL,
            PNG_INFO,
            PNG_LIGHT_BULB,
            PNG_DIFF_REMOVED,
            PNG_CHEVRON_DOWN,
        ] {
            let handle = load_icon(&mut images, bytes);
            let image = images.get(&handle).unwrap();
            assert_eq!(image.size(), UVec2::splat(96));
            let data = image.data.as_ref().unwrap();
            let opaque: Vec<&[u8]> = data.chunks(4).filter(|px| px[3] == 255).collect();
            assert!(!opaque.is_empty());
            assert!(opaque.iter().all(|px| px[..3] == [255, 255, 255]));
        }
    }
}
