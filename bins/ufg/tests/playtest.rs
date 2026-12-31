//! Play tests: real key and mouse messages through the sandbox of the client
//! (15.7).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseMotion;
use bevy::input::{ButtonState, InputPlugin};
use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ufg_core::data::{CAMERA_RON, PLAYER_RON, Section, parse_file};
use ufg_render::camera::DEFAULT_SENSITIVITY;
use ufg_render::{
    CameraMotion, CameraSettings, ViewData, ViewPlayer, WorldCamera, place_view_camera,
};
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::build_headless_app;
static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Cook `map` into a new temporary directory.
fn cook(map: &str) -> std::path::PathBuf {
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-playtest-{}-{n}", std::process::id()));
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    ufg_cook::cook::run(
        &ufg_cook::cook::Kind::Map,
        Some(map),
        &ufg_cook::cook::Quality::Draft,
        &data,
        &out,
    )
    .expect("cook");
    out
}
fn app(map: &str, fps: u32) -> App {
    let mut a = build_headless_app();
    a.add_plugins(InputPlugin)
        .add_plugins(AssetPlugin::default());
    a.init_asset::<Gltf>();
    ufg::install_shell(&mut a);
    a.init_resource::<ViewPlayer>()
        .init_resource::<CameraMotion>()
        .init_resource::<CameraSettings>();
    let mut d = ViewData::default();
    let Ok(Section::Player(p)) = parse_file("player.ron", PLAYER_RON) else {
        panic!()
    };
    let Ok(Section::Camera(c)) = parse_file("camera.ron", CAMERA_RON) else {
        panic!()
    };
    d.player = Some(p);
    d.camera = Some(c);
    d.ready = true;
    a.insert_resource(d);
    a.world_mut()
        .spawn((WorldCamera, Transform::default(), Projection::default()));
    a.add_systems(Update, place_view_camera);
    let dir = cook(map);
    ufg::offline::install_offline_in(&mut a, map, &dir, ufg_modes::ModeId::Tdm, 0, "regular")
        .unwrap();
    ufg_testkit::headless::no_timeline_wait(&mut a);
    a.finish();
    a.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / fps as f64),
    ));
    for _ in 0..fps / 4 {
        a.update();
    }
    a
}
/// Draw the grenade (select is a press): the player is unarmed, so the
/// view takes the whole movement (4.6). The playtest app collects real
/// keys, so use the Digit4 key, not CurrentInput.
fn draw_grenade(a: &mut App) {
    // Hold the key long enough that at least one fixed tick samples it at
    // every frame rate, then release and wait for holster + draw.
    key(a, KeyCode::Digit4, true);
    for _ in 0..8 {
        a.update();
    }
    key(a, KeyCode::Digit4, false);
    for _ in 0..80 {
        a.update();
    }
}

fn key(a: &mut App, k: KeyCode, down: bool) {
    a.world_mut()
        .resource_mut::<Messages<KeyboardInput>>()
        .write(KeyboardInput {
            key_code: k,
            logical_key: Key::Character(String::new().into()),
            state: if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
}
fn place(a: &mut App, x: f32, z: f32, yaw: f32) {
    let mut s = a.world_mut().resource_mut::<MatchSim>();
    s.player.pos = [x, 0.02, z];
    s.aim.view_yaw_deg = yaw;
}
#[test]
fn door_with_f() {
    for (map, id, x, z) in [
        ("depot", "d03", 4.0, 13.0),
        ("testbox", "b02", 30.5, 19.0),
        ("ward", "w03", 22.0, 19.0),
    ] {
        let mut a = app(map, 64);
        place(&mut a, x, z, 180.0);
        a.update();
        key(&mut a, KeyCode::KeyF, true);
        for _ in 0..6 {
            a.update();
        }
        key(&mut a, KeyCode::KeyF, false);
        for _ in 0..40 {
            a.update();
        }
        let s = a.world().resource::<MatchSim>();
        let i = s.map.doors.iter().position(|d| d.id == id).unwrap();
        let ang = s.door_sims[i].angle_deg();
        let dir = s.door_sims[i].state.dir;
        key(&mut a, KeyCode::KeyW, true);
        for _ in 0..100 {
            a.update();
        }
        key(&mut a, KeyCode::KeyW, false);
        let after = a.world().resource::<MatchSim>().player.pos[2];
        assert!(
            ang > 99.0,
            "{map} {id}: F does not open the door, angle {ang}"
        );
        assert_eq!(
            dir, 1,
            "{map} {id}: the leaf must open away from the player"
        );
        assert!(
            after > z + 2.0,
            "{map} {id}: cannot walk through, z {after}"
        );
    }
}
#[test]
fn crouch_and_jump() {
    for fps in [30u32, 64, 144, 240] {
        let mut a = app("testbox", fps);
        place(&mut a, 18.0, 16.0, 90.0);
        let (mut ok, mut last) = (0, 0.0f32);
        for _ in 0..20 {
            key(&mut a, KeyCode::ControlLeft, true);
            for _ in 0..(fps / 12).max(1) {
                a.update();
            }
            key(&mut a, KeyCode::ControlLeft, false);
            for _ in 0..fps * 5 / 8 + 1 {
                a.update();
            }
            let s = a.world().resource::<MatchSim>().player.stance_t;
            if (s - last).abs() > 0.5 {
                ok += 1;
            }
            last = s;
        }
        // a tap of one frame
        let mut taps = 0;
        let mut a = app("testbox", fps);
        place(&mut a, 18.0, 16.0, 90.0);
        for _ in 0..10 {
            a.world_mut().resource_mut::<MatchSim>().player.stamina = 100.0;
            key(&mut a, KeyCode::Space, true);
            a.update();
            key(&mut a, KeyCode::Space, false);
            let mut top = 0.0f32;
            for _ in 0..fps {
                a.update();
                top = top.max(a.world().resource::<MatchSim>().player.pos[1]);
            }
            if top > 0.3 {
                taps += 1;
            }
        }
        assert_eq!(
            (ok, taps),
            (20, 10),
            "{fps} fps: crouch presses, one-frame jump taps"
        );
    }
}
#[test]
fn view_is_smooth() {
    for fps in [30u32, 64, 144, 240] {
        let mut a = app("testbox", fps);
        place(&mut a, 18.0, 16.0, 90.0);
        for _ in 0..fps / 4 {
            a.update();
        }
        // 4.6: without a weapon in hand the view alone takes the whole
        // movement (`step_look`); draw the grenade so the test runs the
        // unarmed path the comment documents.
        draw_grenade(&mut a);
        let sum = |a: &App| a.world().resource::<ViewPlayer>().aim.view_yaw_deg;
        let base = sum(&a);
        let (mut worst, mut back, mut last, mut n) = (0.0f32, 0, base, 0);
        for _ in 0..fps {
            a.world_mut()
                .resource_mut::<Messages<MouseMotion>>()
                .write(MouseMotion {
                    delta: Vec2::new(10.0, 0.0),
                });
            n += 10;
            a.update();
            let v = sum(&a);
            worst = worst.max((v - base - n as f32 * 0.022 * DEFAULT_SENSITIVITY).abs());
            if v < last - 0.001 {
                back += 1;
            }
            last = v;
        }
        assert!(
            worst < 0.01 && back == 0,
            "{fps} fps: view error {worst} deg, {back} frames back"
        );
    }
}
#[test]
fn slow_fractional_mouse() {
    let mut a = app("testbox", 144);
    place(&mut a, 18.0, 16.0, 90.0);
    a.update();
    let sum = |a: &App| {
        let v = a.world().resource::<MatchSim>().aim;
        v.view_yaw_deg + v.off_yaw_deg
    };
    let base = sum(&a);
    for _ in 0..200 {
        a.world_mut()
            .resource_mut::<Messages<MouseMotion>>()
            .write(MouseMotion {
                delta: Vec2::new(0.5, 0.0),
            });
        a.update();
    }
    // The last move waits for the next 64 Hz tick.
    for _ in 0..4 {
        a.update();
    }
    let got = sum(&a) - base;
    assert!(
        (got - 2.2 * DEFAULT_SENSITIVITY).abs() < 0.01,
        "200 moves of 0.5 counts: {got} deg"
    );
}
#[test]
fn console_stops_walking() {
    let mut a = app("testbox", 64);
    place(&mut a, 10.0, 16.0, 90.0);
    key(&mut a, KeyCode::KeyW, true);
    for _ in 0..64 {
        a.update();
    }
    key(&mut a, KeyCode::F1, true);
    a.update();
    key(&mut a, KeyCode::F1, false);
    key(&mut a, KeyCode::KeyW, false);
    for _ in 0..32 {
        a.update();
    }
    let x = a.world().resource::<MatchSim>().player.pos[0];
    for _ in 0..64 {
        a.update();
    }
    let moved = a.world().resource::<MatchSim>().player.pos[0] - x;
    assert!(moved.abs() < 0.01, "moved {moved} m with the console open");
}

/// 13.7: `sensitivity` changes how far the mouse turns the view, `fov` the
/// setting the lens uses; wrong values change nothing.
#[test]
fn console_changes_mouse_speed_and_field_of_view() {
    let mut a = app("testbox", 64);
    let turn = |a: &mut App| {
        // 4.6: the view plus the offset takes the whole movement; with a
        // weapon the view alone follows the offset (step 3).
        let yaw = |a: &App| {
            let aim = a.world().resource::<MatchSim>().aim;
            aim.view_yaw_deg + aim.off_yaw_deg
        };
        let before = yaw(a);
        a.world_mut()
            .resource_mut::<Messages<MouseMotion>>()
            .write(MouseMotion {
                delta: Vec2::new(500.0, 0.0),
            });
        for _ in 0..4 {
            a.update();
        }
        yaw(a) - before
    };
    let normal = turn(&mut a);
    assert!(
        (normal - 11.0 * DEFAULT_SENSITIVITY).abs() < 0.02,
        "{normal}"
    );
    assert_eq!(
        ufg::console::run_console_line(&mut a, "sensitivity 4"),
        "sensitivity 4"
    );
    let fast = turn(&mut a);
    assert!((fast - 44.0).abs() < 0.02, "{fast}");
    assert!(ufg::console::run_console_line(&mut a, "sensitivity 0").contains("out of range"));
    assert_eq!(
        ufg::console::run_console_line(&mut a, "sensitivity"),
        "sensitivity 4"
    );
    assert_eq!(ufg::console::run_console_line(&mut a, "fov 90"), "fov 90");
    assert!(ufg::console::run_console_line(&mut a, "fov 200").contains("out of range"));
    assert_eq!(a.world().resource::<CameraSettings>().fov_deg, 90.0);
}
