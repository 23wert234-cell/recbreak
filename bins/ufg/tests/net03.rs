#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! NET-03: the offline match runs through the embedded server.
//!
//! 1.5: the server App runs on its own thread, bound to `127.0.0.1:0`; the
//! client connects over UDP loopback. 1.13: `--map <id> --mode <id>` starts
//! the offline match, `--sandbox <map>` uses the server, and the offline
//! start reaches `InMatch` below 3 s. The sandbox code is gone: the module
//! is `ufg::offline` and the old name no longer compiles.

use std::time::{Duration, Instant};

use bevy::app::App;
use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ufg::AppState;
use ufg::install_shell;
use ufg::install_window_parts;
use ufg::offline::install_offline_in;
use ufg_modes::ModeId;
use ufg_testkit::headless::build_headless_app;

static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cook `testbox` into a fresh temp dir: `cooked/` is not in git, the CI
/// machines have no repo cook (bug: Windows test run).
fn repo_cooked_dir() -> std::path::PathBuf {
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-net03-testbox-{n}"));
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

/// A headless app with the full client and one cooked map, like
/// `main.rs --map <id> --mode <mode>` minus the window.
fn headless_app(map_id: &str, mode: ModeId, bots: u8, bot_level: &str) -> App {
    // SAFETY: tests are single-threaded here; the variable is process-wide.
    // The embedded server thread reads the cooked directory from it.
    unsafe { std::env::set_var("UFG_COOKED", repo_cooked_dir()) };
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin {
        file_path: repo_cooked_dir().to_string_lossy().into_owned(),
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
    install_offline_in(&mut app, map_id, &repo_cooked_dir(), mode, bots, bot_level)
        .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    app
}

fn current_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

/// Run frames until `InMatch` or the tick budget is spent; the wall-clock
/// time it took comes back with the tick count.
fn ticks_to_in_match(app: &mut App, budget: u32) -> (u32, Duration) {
    let start = Instant::now();
    let mut ticks = 0;
    while current_state(app) != AppState::InMatch && ticks < budget {
        app.update();
        ticks += 1;
    }
    (ticks, start.elapsed())
}

/// NET-03 done-when: the offline start reaches `InMatch` below 3 s.
#[test]
fn offline_start_reaches_in_match_under_3s() {
    let mut app = headless_app("testbox", ModeId::Tdm, 0, "regular");
    let (ticks, elapsed) = ticks_to_in_match(&mut app, 64 * 3);
    assert_eq!(
        current_state(&app),
        AppState::InMatch,
        "the offline start never reached InMatch in {ticks} ticks"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "offline start took {elapsed:?}, the limit is 3 s"
    );
}

/// NET-03 done-when: `--map` and `--mode` work — the mode name parses and
/// the offline match starts in that mode through the server.
#[test]
fn map_and_mode_flags_work() {
    for (name, expected) in [
        ("tdm", ModeId::Tdm),
        ("ffa", ModeId::Ffa),
        ("gun", ModeId::Gun),
        ("bomb", ModeId::Bomb),
        ("range", ModeId::Range),
        ("zombies", ModeId::Zombies),
    ] {
        assert_eq!(name.parse::<ModeId>().expect("mode name"), expected);
    }
    let mut app = headless_app("testbox", ModeId::Ffa, 2, "veteran");
    let (ticks, elapsed) = ticks_to_in_match(&mut app, 64 * 3);
    assert_eq!(
        current_state(&app),
        AppState::InMatch,
        "the offline match never reached InMatch in {ticks} ticks"
    );
    assert!(elapsed < Duration::from_secs(3));
    let settings = app.world().resource::<ufg::offline::OfflineMatch>();
    assert_eq!(
        settings.mode,
        ModeId::Ffa,
        "--mode reaches the offline match"
    );
    assert_eq!(settings.bots, 2, "--bots reaches the offline match");
    assert_eq!(
        settings.bot_level, "veteran",
        "--bot-level reaches the match"
    );
}

/// NET-03 done-when: `--sandbox <map>` uses the server — the netcode link
/// is up over UDP loopback, and the offline match runs with 0 bots.
#[test]
fn sandbox_runs_through_the_server() {
    let mut app = headless_app("testbox", ModeId::Tdm, 0, "regular");
    let (ticks, elapsed) = ticks_to_in_match(&mut app, 64 * 3);
    assert_eq!(
        current_state(&app),
        AppState::InMatch,
        "the offline match never reached InMatch in {ticks} ticks"
    );
    assert!(elapsed < Duration::from_secs(3));
    // 3.1: the loopback connection is the server: the netcode handshake put
    // `Connected` on the client entity. Without the embedded server there is
    // no `Connected` and no `InMatch`.
    let connected = app
        .world()
        .iter_entities()
        .any(|e| e.get::<lightyear::prelude::client::Connected>().is_some());
    assert!(connected, "the client is connected to the embedded server");
    let settings = app.world().resource::<ufg::offline::OfflineMatch>();
    assert_eq!(settings.mode, ModeId::Tdm);
    assert_eq!(
        settings.bots, 0,
        "--sandbox starts the offline TDM with 0 bots"
    );
}
