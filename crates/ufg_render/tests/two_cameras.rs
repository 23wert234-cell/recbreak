//! REN-01 image tests (SPEC.md 6.1): the two-camera structure, the render
//! scale and the test cube with a checker texture. Needs a GPU: run under
//! `xvfb-run` (CI does this; the plain `nextest` run skips them).
//!
//! Each test drives the real winit event loop (`App::run`), like the game
//! does: the window surface only exists once winit creates the window, and
//! the screenshot readback runs on the render thread.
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

/// How many screenshots [`auto_exit`] waits for before exiting.
#[derive(Resource)]
struct Wanted(usize);

fn base_app(scale: f32, wanted: usize) -> (App, Arc<Mutex<Vec<Image>>>) {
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
    app.insert_resource(Wanted(wanted));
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

/// Spawns the world-image and window screenshots once, after the world
/// camera exists and the render thread has caught up.
fn capture_first(
    mut commands: Commands,
    captured: Res<Captured>,
    cameras: Query<&RenderTarget, With<WorldCamera>>,
    mut frames: Local<'_, u64>,
) {
    *frames += 1;
    if *frames != 30 {
        return;
    }
    spawn_pair(&mut commands, &captured, &cameras);
}

/// A second capture round (used after the render scale changes).
fn capture_second(
    mut commands: Commands,
    captured: Res<Captured>,
    cameras: Query<&RenderTarget, With<WorldCamera>>,
    mut frames: Local<'_, u64>,
) {
    *frames += 1;
    if *frames != 90 {
        return;
    }
    spawn_pair(&mut commands, &captured, &cameras);
}

fn spawn_pair(
    commands: &mut Commands,
    captured: &Res<Captured>,
    cameras: &Query<&RenderTarget, With<WorldCamera>>,
) {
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
                out.lock().expect("lock").push(captured.image.clone());
            });
    }
}

/// Changes the render scale mid-run so the second capture round sees the
/// larger world image (SPEC.md 6.1: the image size follows the scale).
fn bump_scale(mut scale: ResMut<RenderScale>, mut frames: Local<'_, u64>) {
    *frames += 1;
    if *frames == 60 {
        scale.0 = 1.5;
    }
}

/// Exits the winit runner as soon as every wanted screenshot is in, or after
/// a generous frame budget.
fn auto_exit(
    mut frames: Local<'_, u64>,
    mut exit: MessageWriter<AppExit>,
    captured: Res<Captured>,
    wanted: Res<Wanted>,
) {
    *frames += 1;
    let done = captured.0.lock().expect("lock").len() >= wanted.0;
    if done || *frames >= 600 {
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

/// Scale 0.5 to 1.5 changes only sharpness (SPEC.md 6.1, REN-01 done-when):
/// one app, the render scale changed mid-run; the world image size follows
/// the scale and the checker cube stays visible through the camera at both.
#[test]
#[ignore]
fn scale_changes_only_sharpness() {
    let (mut app, captured) = base_app(0.5, 4);
    app.add_systems(Update, capture_first);
    app.add_systems(Update, bump_scale);
    app.add_systems(Update, capture_second);
    app.add_systems(Update, auto_exit);
    let images = run(&mut app, &captured);
    assert_eq!(
        images.len(),
        4,
        "two world images and two window screenshots"
    );
    let small = images
        .iter()
        .find(|i| i.texture_descriptor.size.width == 160 && i.texture_descriptor.size.height == 90)
        .expect("world image at scale 0.5");
    let large = images
        .iter()
        .find(|i| i.texture_descriptor.size.width == 480 && i.texture_descriptor.size.height == 270)
        .expect("world image at scale 1.5");
    assert!(checker_visible(small), "cube visible at scale 0.5");
    assert!(checker_visible(large), "cube visible at scale 1.5");
    // The window shows the cube at window resolution at both scales.
    let windows: Vec<&Image> = images
        .iter()
        .filter(|i| {
            i.texture_descriptor.size.width == 320 && i.texture_descriptor.size.height == 180
        })
        .collect();
    assert_eq!(windows.len(), 2, "one window screenshot per round");
    for window in windows {
        assert!(checker_visible(window), "cube visible through the window");
    }
}

/// The test cube with a checker texture shows through both cameras
/// (SPEC.md 6.1, REN-01 done-when): the world image and the window show it.
#[test]
#[ignore]
fn checker_cube_through_both_cameras() {
    let (mut app, captured) = base_app(1.0, 2);
    app.add_systems(Update, capture_first);
    app.add_systems(Update, auto_exit);
    let images = run(&mut app, &captured);
    assert_eq!(images.len(), 2, "world image and window screenshots");
    for image in &images {
        let (w, h) = (
            image.texture_descriptor.size.width,
            image.texture_descriptor.size.height,
        );
        let mut lo = u32::MAX;
        let mut hi = 0;
        for y in 0..h {
            for x in 0..w {
                let v = pixel(image, x, y);
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        eprintln!(
            "{w}x{h} fmt {:?} min {lo} max {hi}",
            image.texture_descriptor.format
        );
    }
    for image in &images {
        assert!(checker_visible(image), "checker cube through camera");
    }
}
