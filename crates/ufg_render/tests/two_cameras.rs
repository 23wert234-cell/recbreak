//! REN-01 image tests (SPEC.md 6.1): the two-camera structure, the render
//! scale and the test cube with a checker texture. Needs a GPU: run under
//! `xvfb-run` (CI does this; the plain `nextest` run skips them).
//!
//! Each test drives the real winit event loop (`App::run`), like the game
//! does: the window surface only exists once winit creates the window, and
//! the screenshot readback runs on the render thread.
//!
//! The render thread catches up at different speeds on different machines,
//! so the screenshots are taken on a schedule and the observer keeps only
//! frames that actually show the cube; the test never depends on one exact
//! frame number.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use bevy::camera::RenderTarget;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::winit::WinitPlugin;
use ufg_render::{RenderPlugin, RenderScale, WorldCamera, testscene};

/// Screenshot images, shared with the run so the test can read them after
/// [`App::run`] moves the app away.
#[derive(Resource)]
struct Captured(Arc<Mutex<Vec<Image>>>);

/// First frame a screenshot is taken on, and how often. The render thread
/// needs a few frames to compile shaders and draw the cube; taking shots on
/// a schedule and keeping the ones that show the cube avoids depending on
/// one exact frame.
const CAPTURE_START: u64 = 20;
const CAPTURE_EVERY: u64 = 5;
const CAPTURE_END: u64 = 260;
/// The frame the render scale changes (the second capture round sees the
/// larger world image).
const BUMP_FRAME: u64 = 120;

fn base_app(scale: f32) -> (App, Arc<Mutex<Vec<Image>>>) {
    let captured: Arc<Mutex<Vec<Image>>> = Arc::new(Mutex::new(Vec::new()));
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    resolution: (320, 180).into(),
                    ..default()
                }),
                ..default()
            })
            // The test harness runs tests on worker threads; winit needs the
            // event loop allowed off the main thread (bevy_winit docs, Linux only).
            .set(WinitPlugin {
                run_on_any_thread: true,
            }),
    );
    app.add_plugins(RenderPlugin);
    app.insert_resource(RenderScale(scale));
    app.insert_resource(Captured(captured.clone()));
    app.add_systems(
        Startup,
        |mut commands: Commands,
         mut images: ResMut<Assets<Image>>,
         mut meshes: ResMut<Assets<Mesh>>,
         mut materials: ResMut<Assets<StandardMaterial>>| {
            testscene::spawn_test_scene(&mut commands, &mut images, &mut meshes, &mut materials);
        },
    );
    (app, captured)
}

/// Takes the world-image and window screenshots on a schedule. The observer
/// keeps only frames that show the cube, so the captured list holds real
/// frames, not empty ones.
fn capture_round(
    mut commands: Commands,
    captured: Res<Captured>,
    cameras: Query<&RenderTarget, With<WorldCamera>>,
    mut frames: Local<'_, u64>,
) {
    *frames += 1;
    if *frames < CAPTURE_START || *frames > CAPTURE_END || !frames.is_multiple_of(CAPTURE_EVERY) {
        return;
    }
    let target = cameras
        .single()
        .expect("one world camera")
        .as_image()
        .expect("image target")
        .clone();
    for s in [Screenshot::image(target), Screenshot::primary_window()] {
        let out = captured.0.clone();
        commands
            .spawn(s)
            .observe(move |captured: On<ScreenshotCaptured>| {
                let image = captured.image.clone();
                if shows_cube(&image) {
                    out.lock().expect("lock").push(image);
                }
            });
    }
}

/// Changes the render scale mid-run so a later capture round sees the larger
/// world image (SPEC.md 6.1: the image size follows the scale).
fn bump_scale(mut scale: ResMut<RenderScale>, mut frames: Local<'_, u64>) {
    *frames += 1;
    if *frames == BUMP_FRAME {
        scale.0 = 1.5;
    }
}

/// Exits the winit runner after the capture window closes.
fn auto_exit(mut frames: Local<'_, u64>, mut exit: MessageWriter<AppExit>) {
    *frames += 1;
    if *frames > CAPTURE_END + 10 {
        exit.write(AppExit::Success);
    }
}

fn pixel(image: &Image, x: u32, y: u32) -> u32 {
    let data = image.data.as_ref().expect("screenshot has no data");
    let format = image.texture_descriptor.format;
    let (r, g, b) = match format {
        TextureFormat::Rgba8UnormSrgb => (0, 1, 2),
        TextureFormat::Bgra8UnormSrgb => (2, 1, 0),
        other => panic!("unexpected screenshot format {other:?}"),
    };
    let i = (y * image.texture_descriptor.size.width + x) as usize * 4;
    (data[i + r] as u32 + data[i + g] as u32 + data[i + b] as u32) / 3
}

/// True when the centre of the image shows contrast (the cube), so an empty
/// or clear frame is not kept. The cube is centred, so the centre region is
/// inside it whenever it is drawn.
fn shows_cube(image: &Image) -> bool {
    let (w, h) = (
        image.texture_descriptor.size.width,
        image.texture_descriptor.size.height,
    );
    let cx = w / 2;
    let cy = h / 2;
    let mut max = 0;
    let mut min = u32::MAX;
    for dy in 0..30 {
        for dx in 0..30 {
            let v = pixel(image, cx + dx - 15, cy + dy - 15);
            max = max.max(v);
            min = min.min(v);
        }
    }
    max.saturating_sub(min) >= 100
}

/// The checker cube is visible through a camera: the central 20 × 20 box is
/// inside the cube at every scale, and it shows both a light and a dark
/// cell (light 255, dark 0; the cube centre sits on a cell boundary).
fn checker_visible(image: &Image) -> bool {
    let (w, h) = (
        image.texture_descriptor.size.width,
        image.texture_descriptor.size.height,
    );
    let cx = w / 2;
    let cy = h / 2;
    let mut max = 0;
    let mut min = u32::MAX;
    for dy in 0..20 {
        for dx in 0..20 {
            let v = pixel(image, cx + dx - 10, cy + dy - 10);
            max = max.max(v);
            min = min.min(v);
        }
    }
    max >= 200 && min <= 60
}

fn run(app: &mut App, captured: &Arc<Mutex<Vec<Image>>>) -> Vec<Image> {
    let code = app.run();
    assert_eq!(code, AppExit::Success, "app exited");
    captured.lock().expect("lock").clone()
}

fn find(images: &[Image], w: u32, h: u32) -> Option<&Image> {
    images
        .iter()
        .find(|i| i.texture_descriptor.size.width == w && i.texture_descriptor.size.height == h)
}

/// Scale 0.5 to 1.5 changes only sharpness (SPEC.md 6.1, REN-01 done-when):
/// the world image size follows the scale, and the checker cube stays visible
/// through the camera at both scales.
#[test]
#[ignore]
fn scale_changes_only_sharpness() {
    let (mut app, captured) = base_app(0.5);
    app.add_systems(Update, capture_round);
    app.add_systems(Update, bump_scale);
    app.add_systems(Update, auto_exit);
    let images = run(&mut app, &captured);
    // World image at scale 0.5 (before the bump) and at scale 1.5 (after).
    let small = find(&images, 160, 90).expect("world image at scale 0.5 (160x90)");
    let large = find(&images, 480, 270).expect("world image at scale 1.5 (480x270)");
    assert!(checker_visible(small), "cube visible at scale 0.5");
    assert!(checker_visible(large), "cube visible at scale 1.5");
    // The window shows the cube at window resolution.
    let window = find(&images, 320, 180).expect("window screenshot (320x180)");
    assert!(checker_visible(window), "cube visible through the window");
}

/// The test cube with a checker texture shows through both cameras
/// (SPEC.md 6.1, REN-01 done-when): the world image and the window show it.
#[test]
#[ignore]
fn checker_cube_through_both_cameras() {
    let (mut app, captured) = base_app(1.0);
    app.add_systems(Update, capture_round);
    app.add_systems(Update, auto_exit);
    let images = run(&mut app, &captured);
    assert!(!images.is_empty(), "at least one real frame captured");
    for image in &images {
        assert!(checker_visible(image), "checker cube through camera");
    }
}
