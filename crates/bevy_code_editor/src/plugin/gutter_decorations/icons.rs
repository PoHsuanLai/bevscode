//! Icon atlas: decode the embedded Iconoir icons (pre-baked white PNGs,
//! see `assets/icons/README.md`) into `Image`s and stash their handles in
//! [`IconAtlas`]. Hosts don't deal with asset files: icons are loaded once
//! at PreStartup and consumed by the per-kind sync systems via the atlas
//! resource.

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;

use super::markers::GlyphKind;

const PNG_DOT_FILL: &[u8] = include_bytes!("../../../assets/icons/dot-fill.png");
const PNG_TRIANGLE_RIGHT: &[u8] = include_bytes!("../../../assets/icons/triangle-right.png");
const PNG_X_CIRCLE_FILL: &[u8] = include_bytes!("../../../assets/icons/x-circle-fill.png");
const PNG_ALERT_FILL: &[u8] = include_bytes!("../../../assets/icons/alert-fill.png");
const PNG_INFO: &[u8] = include_bytes!("../../../assets/icons/info.png");
const PNG_LIGHT_BULB: &[u8] = include_bytes!("../../../assets/icons/light-bulb.png");
const PNG_DIFF_REMOVED: &[u8] = include_bytes!("../../../assets/icons/diff-removed.png");
const PNG_CHEVRON_DOWN: &[u8] = include_bytes!("../../../assets/icons/chevron-down.png");

/// Icon handles, populated once at plugin PreStartup.
#[derive(Resource, Default, Clone)]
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
    pub fn handle_for(&self, kind: GlyphKind) -> Handle<Image> {
        match kind {
            GlyphKind::Breakpoint | GlyphKind::Custom => self.breakpoint.clone(),
            GlyphKind::DebugCurrent => self.debug_current.clone(),
            GlyphKind::DiagnosticError => self.diag_error.clone(),
            GlyphKind::DiagnosticWarning => self.diag_warning.clone(),
            GlyphKind::DiagnosticInfo => self.diag_info.clone(),
            GlyphKind::DiagnosticHint => self.diag_hint.clone(),
        }
    }
}

/// Decode one embedded white PNG (tinted by `ImageNode::color`).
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

/// PreStartup: build the [`IconAtlas`] from the bundled Iconoir set.
pub(crate) fn setup_icon_atlas(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let atlas = IconAtlas {
        breakpoint: load_icon(&mut images, PNG_DOT_FILL),
        debug_current: load_icon(&mut images, PNG_TRIANGLE_RIGHT),
        diag_error: load_icon(&mut images, PNG_X_CIRCLE_FILL),
        diag_warning: load_icon(&mut images, PNG_ALERT_FILL),
        diag_info: load_icon(&mut images, PNG_INFO),
        diag_hint: load_icon(&mut images, PNG_LIGHT_BULB),
        diff_removed: load_icon(&mut images, PNG_DIFF_REMOVED),
        chevron_down: load_icon(&mut images, PNG_CHEVRON_DOWN),
    };
    commands.insert_resource(atlas);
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
