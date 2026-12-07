//! Running bevscode's examples and app without a display, for checking
//! them by eye and by script.
//!
//! - `BEVSCODE_SCREENSHOT=out.png` (and `BEVSCODE_SCREENSHOT_FRAMES`, default
//!   120): save one frame and exit ([`HeadlessScreenshotPlugin`]).
//! - `BEVSCODE_SCRIPT=tour.txt` (and `BEVSCODE_SCRIPT_OUT`): play a script of
//!   keys, pointer input, waits and shots, then exit ([`ScriptPlugin`]).
//!
//! [`headless_from_env`] reads both. Run a binary with `BEVY_ASSET_ROOT`
//! set to its crate's directory when its assets aren't beside it (cargo
//! sets the manifest directory; a bare binary looks beside itself).

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;

mod keys;
pub mod screenshot;
pub mod script;

pub use screenshot::{requested, HeadlessRenderPlugin, HeadlessScreenshotPlugin, HeadlessTarget};
pub use script::{Script, ScriptConditions, ScriptConditionsAppExt, ScriptPlugin};

/// `plugins` as given, or without winit and with a script
/// (`BEVSCODE_SCRIPT`) or a screenshot (`BEVSCODE_SCREENSHOT`) when the
/// environment asks for one. `plugins` must include `WindowPlugin` with a
/// primary window, whose size the frames take.
///
/// Going headless is said on stderr, so a variable left exported from an
/// earlier run doesn't silently turn an app windowless.
pub fn headless_from_env(plugins: impl PluginGroup) -> PluginGroupBuilder {
    let plugins = plugins.build();
    if let Some(script) = ScriptPlugin::from_env() {
        eprintln!("BEVSCODE_SCRIPT is set: running headless, playing the script");
        return plugins
            .disable::<bevy::winit::WinitPlugin>()
            .add(HeadlessRenderPlugin)
            .add(script);
    }
    match HeadlessScreenshotPlugin::from_env() {
        Some(screenshot) => {
            eprintln!("BEVSCODE_SCREENSHOT is set: running headless, saving a frame");
            plugins
                .disable::<bevy::winit::WinitPlugin>()
                .add(screenshot)
        }
        None => plugins,
    }
}
