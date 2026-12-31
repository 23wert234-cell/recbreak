#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Bug #47: input that does not depend on the frame rate.
//!
//! 4.2/13.5: WASD is a 127-scale; mouse counts are summed once per frame in
//! `RunFixedMainLoop`, the first tick of each frame takes the whole sum, and
//! the camera shows the counts no tick has taken. The same 1000 counts over
//! one second give the same view at 30, 64, 144 and 240 fps.

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;
use bevy::input::ButtonState;
use bevy::input::InputPlugin;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseMotion;
use bevy::math::Vec2;
use bevy::math::Vec3;
use bevy::prelude::{KeyCode, Name, Projection, Transform, Window};
use bevy::state::app::AppExtStates;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorGrabMode, CursorOptions};
use ufg::AppState;
use ufg::ConsoleOpen;
use ufg::OverlayState;
use ufg::install_shell;
use ufg_cook::cook::{Kind, Quality, run};
use ufg_core::data::{CAMERA_RON, PLAYER_RON, Section, parse_file};
use ufg_core::tick::TICK_HZ;
use ufg_render::ViewData;
use ufg_render::place_view_camera;
use ufg_render::{CameraMotion, CameraSettings, MousePending, ViewPlayer, WorldCamera};
use ufg_sim::aim::AimState;
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::build_headless_app;

fn data_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cook `testbox` into a fresh temp dir and return its path.
fn cook_testbox() -> std::path::PathBuf {
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-bug47-testbox-{n}"));
    run(
        &Kind::Map,
        Some("testbox"),
        &Quality::Draft,
        &data_dir(),
        &out,
    )
    .expect("cook testbox");
    out
}

/// A headless app with the shell, the input plugin and the assets.
fn headless_app() -> App {
    let mut app = build_headless_app();
    app.add_plugins(InputPlugin);
    app.add_plugins(AssetPlugin::default());
    app.init_asset::<Gltf>();
    install_shell(&mut app);
    app
}

fn send_key(app: &mut App, key: KeyCode, state: ButtonState) {
    app.world_mut()
        .resource_mut::<bevy::ecs::message::Messages<KeyboardInput>>()
        .write(KeyboardInput {
            key_code: key,
            logical_key: Key::Character(String::new().into()),
            state,
            text: None,
            repeat: false,
            window: bevy::ecs::entity::Entity::PLACEHOLDER,
        });
}

/// Bug #47 test 1 (4.2, 4.9): hold `W` for 256 ticks; the distance of the
/// last 64 ticks is 2.60 m ±1 % (walk speed, full stick).
#[test]
fn hold_w_walks_2_6_metres_per_second() {
    let dir = cook_testbox();
    let mut app = headless_app();
    app.init_resource::<ViewPlayer>();
    ufg::offline::install_offline_in(
        &mut app,
        "testbox",
        &dir,
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / f64::from(TICK_HZ)),
    ));

    // One frame advances time by exactly one tick.
    app.update();
    {
        let mut sim = app.world_mut().resource_mut::<MatchSim>();
        sim.player.pos[0] = 18.0;
        sim.player.pos[1] = 0.05;
        sim.player.pos[2] = 16.0;
        sim.aim = AimState {
            view_yaw_deg: 90.0,
            ..Default::default()
        };
    }

    send_key(&mut app, KeyCode::KeyW, ButtonState::Pressed);

    let mut positions = Vec::new();
    for _ in 0..256 {
        app.update();
        positions.push(app.world().resource::<MatchSim>().player.pos);
    }

    let from = positions[positions.len() - 65];
    let to = positions[positions.len() - 1];
    let distance = (Vec3::from_array(to) - Vec3::from_array(from)).length();
    assert!(
        (distance - 2.60).abs() <= 0.026,
        "last 64 ticks: {distance:.4} m, want 2.60 ±0.026"
    );
}

/// Bug #47 test 2 (4.7): the same 1000 mouse counts over one second give
/// the same view at 30, 64, 144 and 240 fps (±0.01°).
#[test]
fn same_mouse_counts_give_same_view_at_any_fps() {
    let dir = cook_testbox();
    fn view_after_counts(dir: &std::path::Path, fps: u32) -> f32 {
        let mut app = headless_app();
        app.init_resource::<ViewPlayer>();
        app.init_resource::<CameraMotion>();
        app.init_resource::<CameraSettings>();
        let mut data = ViewData::default();
        let Ok(Section::Player(player)) = parse_file("player.ron", PLAYER_RON) else {
            panic!("player.ron");
        };
        let Ok(Section::Camera(camera)) = parse_file("camera.ron", CAMERA_RON) else {
            panic!("camera.ron");
        };
        data.player = Some(player);
        data.camera = Some(camera);
        data.ready = true;
        app.insert_resource(data);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / f64::from(fps)),
        ));
        app.world_mut()
            .spawn((WorldCamera, Transform::default(), Projection::default()));
        app.add_systems(bevy::prelude::Update, place_view_camera);
        ufg::offline::install_offline_in(
            &mut app,
            "testbox",
            dir,
            ufg_modes::ModeId::Tdm,
            0,
            "regular",
        )
        .expect("install offline");
        app.finish();
        app.update();
        app.world_mut().resource_mut::<MatchSim>().aim = AimState::default();

        // 1000 counts spread over one second of frames.
        let base = 1000 / fps;
        let extra = 1000 % fps;
        for frame in 0..fps {
            let counts = base as i32 + i32::from(frame < extra);
            app.world_mut()
                .resource_mut::<bevy::ecs::message::Messages<MouseMotion>>()
                .write(MouseMotion {
                    delta: Vec2::new(counts as f32, 0.0),
                });
            app.update();
        }

        let aim = app.world().resource::<ViewPlayer>().aim;
        aim.view_yaw_deg + aim.off_yaw_deg
    }

    let views = [30u32, 64, 144, 240].map(|fps| view_after_counts(&dir, fps));
    let min = views.iter().copied().fold(f32::INFINITY, f32::min);
    let max = views.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max - min <= 0.01,
        "views differ across fps: {views:?} (spread {:.4}°)",
        max - min
    );
    assert!(
        (max - 110.0).abs() <= 0.05,
        "total aim {max:.3}°, want 110.0° (1000 × 0.022° × sensitivity 5.0)"
    );
}

static LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn probe(open: bevy::prelude::Res<ConsoleOpen>) {
    LAST.store(
        ufg::console::game_input_allowed(open),
        std::sync::atomic::Ordering::SeqCst,
    );
}

/// Bug #47 test 3 (13.7): `game_input_allowed` is true while the console is
/// closed and false while it is open, in debug and release alike.
#[test]
fn game_input_allowed_only_follows_the_console() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    app.add_systems(bevy::prelude::Update, probe);
    app.update();
    assert!(
        LAST.load(std::sync::atomic::Ordering::SeqCst),
        "closed console must allow game input"
    );
    app.world_mut().resource_mut::<ConsoleOpen>().0 = true;
    app.update();
    assert!(
        !LAST.load(std::sync::atomic::Ordering::SeqCst),
        "open console must stop game input"
    );
}

/// Bug #47 test 4 (13.5): the pointer is locked and hidden in a match with
/// focus and no console or overlay, free and visible otherwise.
#[test]
fn pointer_follows_the_states() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    let window = app
        .world_mut()
        .spawn((Window::default(), Name::new("test")))
        .id();
    app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
    app.update();

    fn options(app: &App, window: bevy::ecs::entity::Entity) -> CursorOptions {
        app.world()
            .get::<CursorOptions>(window)
            .expect("cursor options")
            .clone()
    }

    // Outside a match: free and visible.
    let free = options(&app, window);
    assert!(free.visible && free.grab_mode == CursorGrabMode::None);

    // In a match: locked and hidden.
    app.insert_state(AppState::InMatch);
    app.update();
    let locked = options(&app, window);
    assert!(!locked.visible && locked.grab_mode == CursorGrabMode::Locked);

    // Console open: free and visible.
    app.world_mut().resource_mut::<ConsoleOpen>().0 = true;
    app.update();
    let free = options(&app, window);
    assert!(free.visible && free.grab_mode == CursorGrabMode::None);

    // Overlay open: free and visible.
    app.world_mut().resource_mut::<ConsoleOpen>().0 = false;
    app.insert_state(OverlayState::Scoreboard);
    app.update();
    let free = options(&app, window);
    assert!(free.visible && free.grab_mode == CursorGrabMode::None);

    // No focus: free and visible.
    app.insert_state(OverlayState::None);
    app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
    app.update();
    let free = options(&app, window);
    assert!(free.visible && free.grab_mode == CursorGrabMode::None);
}

/// Bug #47: the frame sum is taken once per frame — the first tick takes
/// the whole sum, the other ticks of the frame see zero counts.
#[test]
fn first_tick_takes_the_whole_frame_sum() {
    let mut app = build_headless_app();
    app.add_plugins(InputPlugin);
    install_shell(&mut app);
    // A 30 fps frame is two 64 Hz ticks.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / 30.0),
    ));
    // The first frame warms the clock up (its delta is zero), the second
    // frame is a 30 fps frame: two ticks, the first takes the whole sum.
    app.update();
    app.world_mut()
        .resource_mut::<bevy::ecs::message::Messages<MouseMotion>>()
        .write(MouseMotion {
            delta: Vec2::new(100.0, 0.0),
        });
    app.update();

    let pending = app.world().resource::<MousePending>();
    assert_eq!(pending.counts, [100.0, 0.0], "frame sum not accumulated");
    assert_eq!(
        pending.taken,
        [100.0, 0.0],
        "the frame sum was not taken exactly once"
    );
    // The last tick of the frame saw zero counts: its look input is zero.
    let input = app.world().resource::<ufg::input::CurrentInput>().0;
    assert_eq!(input.look_dx, 0, "a later tick saw the frame sum again");
    assert_eq!(input.look_dy, 0);
}
