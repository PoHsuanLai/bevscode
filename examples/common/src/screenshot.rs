//! Headless screenshots, for checking examples without a display. With
//! `BEVSCODE_SCREENSHOT=out.png` in the environment, [`default_plugins`]
//! runs the example without winit: the primary `Window` entity still
//! exists (examples size their layout from it), every camera that targets
//! it renders into an image of the window's size instead, and after
//! `BEVSCODE_SCREENSHOT_FRAMES` frames (default 120) Bevy's `Screenshot`
//! captures that image, `save_to_disk` writes it, and the app exits. Run
//! the binary with `BEVY_ASSET_ROOT` set to `examples/` (cargo sets the
//! manifest directory; a bare binary looks for assets beside itself).
//!
//! [`default_plugins`]: crate::default_plugins

use std::path::PathBuf;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{save_to_disk, Screenshot, ScreenshotCaptured};
use bevy::window::{PrimaryWindow, WindowRef};

/// Where to write the screenshot, from `BEVSCODE_SCREENSHOT`.
pub fn requested() -> Option<PathBuf> {
    std::env::var_os("BEVSCODE_SCREENSHOT").map(PathBuf::from)
}

/// Renders the primary window's cameras into an image and saves it.
pub struct HeadlessScreenshotPlugin {
    pub path: PathBuf,
    /// The frame to capture at: layout, fonts and syntax trees settle over
    /// the first frames.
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
        app.add_plugins(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .insert_resource(PendingTarget {
            path: self.path.clone(),
            frames: self.frames,
        })
        .add_systems(PreStartup, make_target)
        .add_observer(retarget_camera)
        .add_systems(First, mark_ui_camera)
        .add_systems(Last, capture);
    }
}

#[derive(Resource)]
struct PendingTarget {
    path: PathBuf,
    frames: u32,
}

fn make_target(
    pending: Res<PendingTarget>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let size = window.physical_size().max(UVec2::ONE);
    let image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    commands.insert_resource(Target {
        image: images.add(image),
        path: pending.path.clone(),
        frames: pending.frames,
    });
}

/// Point a camera that renders to the primary window at the image, as
/// soon as its target is set, so nothing ever lays out against the window.
fn retarget_camera(
    insert: On<Insert<RenderTarget>>,
    target: Option<Res<Target>>,
    primary: Query<Entity, With<PrimaryWindow>>,
    mut cameras: Query<&mut RenderTarget, With<Camera>>,
) {
    let (Some(target), Ok(mut render_target)) = (target, cameras.get_mut(insert.entity)) else {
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

fn capture(mut frame: Local<u32>, target: Res<Target>, mut commands: Commands) {
    *frame += 1;
    if *frame != target.frames {
        return;
    }
    let path = target.path.clone();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    info!("screenshot: {}", path.display());
    commands
        .spawn(Screenshot::image(target.image.clone()))
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
