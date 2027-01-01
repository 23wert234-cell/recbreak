//! NET-05: prediction, quantised state, rollback and correction (3.4).
//!
//! 15.1 "Prediction": ufg_net headless, client + server for 60 s per
//! profile; rollbacks per minute at most 2 (lan, good), 10 (average),
//! 40 (bad). The client predicts the quantised state, the server
//! replicates it, and the client reconciles; this test runs the whole
//! loop on every 3.10 profile and counts the rollbacks. The client walks
//! forward the whole match, so the prediction reconciles against a
//! moving server state, not a standing one.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use bevy::app::App;
use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ufg::AppState;
use ufg::install_shell;
use ufg::install_window_parts;
use ufg::offline::install_offline_in_net;
use ufg_core::input::PlayerInput;
use ufg_modes::ModeId;
use ufg_net::prediction::NetProfile;
use ufg_testkit::headless::build_headless_app;

static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cook `testbox` into a fresh temp dir (net03 pattern).
fn repo_cooked_dir() -> std::path::PathBuf {
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-net05-testbox-{n}"));
    ufg_cook::cook::run(
        &ufg_cook::cook::Kind::Map,
        Some("testbox"),
        &ufg_cook::cook::Quality::Draft,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
        &out,
    )
    .expect("cook testbox");
    out
}

fn current_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

/// A headless app with the full client and one cooked map on one network
/// profile, like `main.rs --map testbox --net-sim <profile>` minus the
/// window (net03 pattern).
fn headless_app(profile: NetProfile) -> App {
    let dir = repo_cooked_dir();
    // SAFETY: tests are single-threaded here; the variable is
    // process-wide. The embedded server thread reads the cooked directory
    // from it.
    unsafe { std::env::set_var("UFG_COOKED", &dir) };
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin {
        file_path: dir.to_string_lossy().into_owned(),
        ..AssetPlugin::default()
    });
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins(bevy::gltf::GltfPlugin::default());
    app.add_plugins(bevy::scene::ScenePlugin);
    app.add_plugins(bevy::world_serialization::WorldSerializationPlugin);
    app.add_plugins(bevy::mesh::MeshPlugin);
    app.add_plugins(bevy::camera::CameraPlugin);
    app.add_plugins(bevy::gizmos::GizmoPlugin);
    app.add_plugins(bevy::light::LightPlugin);
    app.init_asset::<bevy::shader::Shader>();
    app.add_plugins(bevy::pbr::PbrPlugin::default());
    install_shell(&mut app);
    install_window_parts(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 64.0,
    )));
    install_offline_in_net(
        &mut app,
        "testbox",
        &dir,
        ModeId::Tdm,
        0,
        "regular",
        Some(profile),
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    // Walk forward the whole match through the same native input buffer
    // that the real client uses.
    app.add_systems(
        FixedPreUpdate,
        drive_input
            .after(ufg::input::collect_input)
            .before(ufg::offline::push_action_state)
            .run_if(in_state(AppState::InMatch)),
    );
    app.finish();
    app
}

/// Every tick: move forward at full stick (3.2) once the server has had the
/// prediction horizon to receive the first inputs.
fn drive_input(sim: Res<ufg_sim::plugin::MatchSim>, mut current: ResMut<ufg::input::CurrentInput>) {
    current.0 = if sim.tick >= 16 {
        PlayerInput {
            move_x: 127,
            move_y: 0,
            ..PlayerInput::default()
        }
    } else {
        PlayerInput::default()
    };
}

/// 15.1 "Prediction": rollbacks per minute within the 3.10 profile
/// limits, over 60 s of game time on every profile.
#[test]
fn prediction_rollbacks_within_limits() {
    // (profile, rollbacks per minute limit)
    let limits = [("lan", 2u32), ("good", 2), ("average", 10), ("bad", 40)];
    for (name, limit) in limits {
        let profile = NetProfile::by_name(name).expect("profile");
        let mut app = headless_app(profile);

        // Run to InMatch, then 60 s of game time (3840 ticks).
        let mut ticks = 0;
        while current_state(&app) != AppState::InMatch && ticks < 64 * 3 {
            app.update();
            // The embedded server runs on wall-clock time. Pace the manual
            // client so both sides simulate the same ticks.
            std::thread::sleep(Duration::from_secs_f64(1.0 / 64.0));
            ticks += 1;
        }
        assert_eq!(
            current_state(&app),
            AppState::InMatch,
            "{}: never reached InMatch in {ticks} ticks",
            profile.name
        );
        // Measure the 60 s match, not the connection warmup before InMatch.
        app.world_mut()
            .resource_mut::<ufg_net::prediction::PredictionState>()
            .stats
            .reset();
        let start_pos = app
            .world()
            .resource::<ufg_sim::plugin::MatchSim>()
            .player
            .pos;
        for _ in 0..64 * 60 {
            app.update();
            std::thread::sleep(Duration::from_secs_f64(1.0 / 64.0));
        }

        // The server replicates the quantised state: the client must
        // hold it, and the simulation must actually have moved.
        let replicated = app
            .world()
            .iter_entities()
            .filter(|e| e.get::<ufg_core::state::MotorState>().is_some())
            .count();
        assert!(
            replicated >= 1,
            "{}: no replicated MotorState on the client",
            profile.name
        );
        let end_pos = app
            .world()
            .resource::<ufg_sim::plugin::MatchSim>()
            .player
            .pos;
        let moved: f32 = start_pos
            .iter()
            .zip(end_pos)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            .sqrt();
        assert!(
            moved > 1.0,
            "{}: player moved only {moved:.2} m walking for 60 s",
            profile.name
        );

        // 60 s of game time is one minute of game time; the per-minute
        // rate is the raw count.
        let rollbacks = app
            .world()
            .resource::<ufg_net::prediction::PredictionState>()
            .stats
            .count();
        assert!(
            rollbacks <= limit,
            "{}: {rollbacks} rollbacks in 60 s, limit {limit}",
            profile.name
        );
    }
}
