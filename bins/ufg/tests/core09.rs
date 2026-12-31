//! CORE-09 (SPEC.md 1.13, 1.14, 13.7): the sandbox boots from the cooked
//! files, scripted input walks D01 through the open door d01 into D02, and
//! the three console commands answer one line each.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;

use ufg_core::input::PlayerInput;
use ufg_render::visibility::{room_at, room_boxes};
use ufg_sim::aim::AimState;
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::{build_headless_app, run_fixed_updates};

/// The cooked directory of this repository; the cooker must have run.
fn cooked_dir() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked");
    assert!(
        dir.join("maps/depot/map.bin").is_file(),
        "run `cargo run -p ufg-cook -- map --id depot` first"
    );
    dir
}

/// A headless App with the asset server (the sandbox loads a `Gltf` handle).
fn headless_with_assets() -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin::default());
    app.init_asset::<Gltf>();
    app
}

/// SPEC.md 1.14: scripted input walks from D01 through d01 into D02.
#[test]
fn scripted_input_walks_from_d01_to_d02() {
    let mut app = headless_with_assets();
    ufg::offline::install_offline_in(
        &mut app,
        "depot",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();

    // Start just inside D01 facing the open door d01 (wall at x = 12, z = 5).
    {
        let mut sim = app.world_mut().resource_mut::<MatchSim>();
        sim.player.pos = [10.0, 0.05, 5.0];
        sim.aim = AimState {
            view_yaw_deg: 90.0,
            ..AimState::default()
        };
    }

    // Hold forward for five seconds of ticks: 6 m to the door, through it.
    // `move_y` is a 127-scale axis (4.2: `stick = raw / 127`); `send_input`
    // carries it to the simulation every tick.
    app.world_mut().resource_mut::<ufg::input::CurrentInput>().0 = PlayerInput {
        move_y: 127,
        ..PlayerInput::default()
    };
    run_fixed_updates(&mut app, 320);

    let sim = app.world().resource::<MatchSim>();
    let pos = sim.player.pos;
    assert!(pos[0] > 12.5, "player did not pass the door: {pos:?}");

    // room_at reports D02 (SPEC.md 6.7 room lookup).
    let layout = ufg_map::load("depot").expect("depot layout");
    let rooms = room_boxes(&layout);
    let here = room_at(&rooms, bevy::math::Vec3::from_array(pos)).expect("inside a room");
    assert_eq!(rooms[here as usize].id, "D02");
}

/// SPEC.md 13.7: the three commands answer one line each.
#[test]
fn console_commands_answer_one_line() {
    let mut app = headless_with_assets();
    // Bug #49: the console comes from the shell, not the sandbox.
    ufg::console::install_console(&mut app);
    ufg::offline::install_offline_in(
        &mut app,
        "depot",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();

    assert_eq!(
        ufg::run_console_line(&mut app, "map depot"),
        "map depot loaded"
    );
    assert_eq!(
        ufg::run_console_line(&mut app, "timescale 2"),
        "timescale 2"
    );
    assert_eq!(
        ufg::run_console_line(&mut app, "timescale 5"),
        "timescale <0.1 to 4>: value out of range"
    );
    let on = ufg::run_console_line(&mut app, "show_rooms");
    assert!(on.starts_with("show_rooms on, room D01"), "{on}");
    assert_eq!(
        ufg::run_console_line(&mut app, "show_rooms"),
        "show_rooms off"
    );
    assert_eq!(
        ufg::run_console_line(&mut app, "bogus"),
        "unknown command: bogus"
    );

    let log = app.world().resource::<ufg::ConsoleLog>();
    assert_eq!(log.0.len(), 6);
}

/// The walk also works through the console path: `map depot` reloads the
/// same map and the player is back at the spawn.
#[test]
fn map_command_reloads_the_map() {
    let mut app = headless_with_assets();
    // Bug #49: the console comes from the shell, not the sandbox.
    ufg::console::install_console(&mut app);
    ufg::offline::install_offline_in(
        &mut app,
        "depot",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    app.world_mut().resource_mut::<MatchSim>().player.pos = [10.0, 0.05, 5.0];
    assert_eq!(
        ufg::run_console_line(&mut app, "map depot"),
        "map depot loaded"
    );
    let sim = app.world().resource::<MatchSim>();
    assert_ne!(
        sim.player.pos,
        [10.0, 0.05, 5.0],
        "the player was not respawned"
    );
}
