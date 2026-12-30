//! Play tests: real key and mouse messages through the sandbox of the client
//! (15.7). They need the cooked files of `depot` and `testbox`.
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
use ufg_render::{
    CameraMotion, CameraSettings, ViewData, ViewPlayer, WorldCamera, place_view_camera,
};
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::build_headless_app;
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
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked");
    ufg::sandbox::install_sandbox_in(&mut a, map, &dir).unwrap();
    a.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / fps as f64),
    ));
    for _ in 0..fps / 4 {
        a.update();
    }
    a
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
    for (map, id, x, z) in [("depot", "d03", 4.0, 13.0), ("testbox", "b02", 30.5, 19.0)] {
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
