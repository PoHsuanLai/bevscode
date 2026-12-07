//! Headless screenshots, for checking examples without a display. With
//! `BEVSCODE_SCREENSHOT=out.png` in the environment, [`default_plugins`]
//! runs the example without winit: the primary `Window` entity still
//! exists (examples size their layout from it), every camera that targets
//! it renders into an image of the window's size instead, and after
//! `BEVSCODE_SCREENSHOT_FRAMES` frames (default 120) Bevy's `Screenshot`
//! captures that image, it is saved as PNG, and the app exits (with an
//! error code if the capture or the write fails). Run
//! the binary with `BEVY_ASSET_ROOT` set to `examples/` (cargo sets the
//! manifest directory; a bare binary looks for assets beside itself).
//!
//! [`default_plugins`]: crate::default_plugins

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::{PluginGroupBuilder, ScheduleRunnerPlugin};
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::{PrimaryWindow, WindowRef};

/// Frames to wait after the capture frame for the screenshot before giving
/// up with an error exit, so a batch run can't hang.
const CAPTURE_DEADLINE: u32 = 600;

/// Where to write the screenshot, from `BEVSCODE_SCREENSHOT`.
pub fn requested() -> Option<PathBuf> {
    std::env::var_os("BEVSCODE_SCREENSHOT").map(PathBuf::from)
}

/// `plugins` as given, or, with `BEVSCODE_SCREENSHOT` set, without winit and
/// with [`HeadlessScreenshotPlugin`]. `plugins` must include
/// `WindowPlugin` with a primary window, whose size the screenshot takes.
pub fn headless_from_env(plugins: impl PluginGroup) -> PluginGroupBuilder {
    let plugins = plugins.build();
    match HeadlessScreenshotPlugin::from_env() {
        Some(screenshot) => plugins
            .disable::<bevy::winit::WinitPlugin>()
            .add(screenshot),
        None => plugins,
    }
}

/// Renders the primary window's cameras into an image and saves it.
pub struct HeadlessScreenshotPlugin {
    /// A PNG path (the image is saved as PNG whatever the extension).
    pub path: PathBuf,
    /// The frame to capture at, at least 1: layout, fonts and syntax trees
    /// settle over the first frames.
    pub frames: u32,
}

impl HeadlessScreenshotPlugin {
    /// From the environment, if a screenshot was requested.
    pub fn from_env() -> Option<Self> {
        let path = requested()?;
        let frames = std::env::var("BEVSCODE_SCREENSHOT_FRAMES")
            .ok()
            .and_then(|f| f.parse().ok())
            .unwrap_or(120);
        Some(Self { path, frames })
    }
}

#[derive(Resource)]
struct Target {
    image: Handle<Image>,
    path: PathBuf,
    frames: u32,
}

impl Plugin for HeadlessScreenshotPlugin {
    fn build(&self, app: &mut App) {
        // The image exists before any camera can be spawned, so every
        // camera is retargeted as its target is set. Its size is the
        // window's logical size: a camera rendering to an image has scale
        // factor 1, and examples lay out in the window's logical pixels.
        let world = app.world_mut();
        let size = world
            .query_filtered::<&Window, With<PrimaryWindow>>()
            .single(world)
            .map(|window| window.resolution.size().round().as_uvec2().max(UVec2::ONE))
            .expect("HeadlessScreenshotPlugin needs WindowPlugin with a primary window");
        let image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
        let image = world.resource_mut::<Assets<Image>>().add(image);
        app.add_plugins(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .insert_resource(Target {
            image,
            path: self.path.clone(),
            frames: self.frames.max(1),
        })
        .add_observer(retarget_camera)
        .add_systems(First, mark_ui_camera)
        .add_systems(Last, capture);
    }
}

/// Point a camera that renders to the primary window at the image, as
/// soon as its target is set, so nothing ever lays out against the window.
fn retarget_camera(
    insert: On<Insert<RenderTarget>>,
    target: Res<Target>,
    primary: Query<Entity, With<PrimaryWindow>>,
    mut cameras: Query<&mut RenderTarget, With<Camera>>,
) {
    let Ok(mut render_target) = cameras.get_mut(insert.entity) else {
        return;
    };
    let to_primary = match &*render_target {
        RenderTarget::Window(WindowRef::Primary) => true,
        RenderTarget::Window(WindowRef::Entity(e)) => primary.contains(*e),
        _ => false,
    };
    if to_primary {
        *render_target = RenderTarget::Image(target.image.clone().into());
    }
}
/// `DefaultUiCamera` only falls back to cameras that target a window, so
/// the highest-order camera rendering into the image is marked
/// `IsDefaultUiCamera`, unless the example already marked one.
fn mark_ui_camera(
    target: Res<Target>,
    cameras: Query<(Entity, &Camera, &RenderTarget)>,
    marked: Query<(), With<IsDefaultUiCamera>>,
    mut commands: Commands,
) {
    if !marked.is_empty() {
        return;
    }
    let ui_camera = cameras
        .iter()
        .filter(|(_, _, render_target)| {
            matches!(render_target, RenderTarget::Image(image) if image.handle == target.image)
        })
        .max_by_key(|(_, camera, _)| camera.order);
    if let Some((entity, ..)) = ui_camera {
        commands.entity(entity).insert(IsDefaultUiCamera);
    }
}

/// Take the screenshot at the chosen frame; exit with an error if it
/// hasn't arrived by the deadline.
fn capture(mut frame: Local<u32>, target: Res<Target>, mut commands: Commands) {
    *frame += 1;
    if *frame == target.frames + CAPTURE_DEADLINE {
        fail(format!("no capture after {CAPTURE_DEADLINE} frames"));
    }
    if *frame != target.frames {
        return;
    }
    let path = target.path.clone();
    commands.spawn(Screenshot::image(target.image.clone())).observe(
        move |captured: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            match save_png(&captured.image, &path) {
                Ok(()) => {
                    info!("screenshot: {}", path.display());
                    exit.write(AppExit::Success);
                }
                Err(err) => fail(format!("{}: {err}", path.display())),
            }
        },
    );
}

/// Exit with status 1 now: examples drop `App::run`'s `AppExit`, so an
/// `AppExit::error()` would still end the process with status 0.
fn fail(message: String) -> ! {
    error!("screenshot failed: {message}");
    std::process::exit(1);
}

/// Save as PNG, creating the directory; unlike `save_to_disk`, report a
/// failure so the exit code can carry it.
fn save_png(image: &Image, path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image
        .clone()
        .try_into_dynamic()
        .map_err(|e| e.to_string())?
        .to_rgba8()
        .save_with_format(
            path,
            bevy::image::ImageFormat::Png
                .as_image_crate_format()
                .ok_or("no PNG support")?,
        )
        .map_err(|e| e.to_string())
}
