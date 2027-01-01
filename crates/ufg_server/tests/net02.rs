//! NET-02 tests: SPEC.md 1.5–1.7 — the server App builds, runs headless
//! without a late tick, and exits on the shutdown flag.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::app::FixedMain;
use bevy::prelude::{Res, Resource, Time};
use bevy::time::Fixed;
use ufg_server::{ServerConfig, Shutdown, build_app};
use ufg_sim::plugin::MatchSim;

/// The repo cooked directory (bug #49 pattern): tests cook nothing, CI
/// cooks all maps before nextest.
fn cooked_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked")
}

fn config() -> ServerConfig {
    ServerConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        map: "depot".to_string(),
        mode: ufg_modes::ModeId::Tdm,
        dir: None,
        join: ufg_net::connection::JoinSettings::default(),
        net: None,
    }
}

fn app() -> bevy::app::App {
    // SAFETY: tests are single-threaded here; the variable is process-wide.
    unsafe { std::env::set_var("UFG_COOKED", cooked_dir()) };
    build_app(config()).expect("build_app")
}

/// 1.6: the fixed timestep is 15.625 ms and the simulation runs in it.
#[test]
fn fixed_timestep_and_simulation_runs() {
    let mut app = app();
    let timestep = app.world().resource::<Time<Fixed>>().timestep();
    assert_eq!(timestep, Duration::from_nanos(15_625_000));
    for _ in 0..64 {
        app.world_mut().run_schedule(FixedMain);
    }
    assert_eq!(app.world().resource::<MatchSim>().tick, 64);
}

/// 1.6: one frame runs at most 8 ticks; the rest is dropped. A 300 ms stall
/// holds 19 ticks; without the cap all 19 would run.
#[test]
fn one_frame_runs_at_most_eight_ticks() {
    let mut app = app();
    app.update();
    std::thread::sleep(Duration::from_millis(300));
    app.update();
    let tick = app.world().resource::<MatchSim>().tick;
    assert!(tick >= 8, "the capped frame ran {tick} ticks");
    assert!(tick <= 12, "late tick: {tick} ticks in two frames");
}

/// The shutdown flag (1.5) exits the App on the next frame.
#[test]
fn shutdown_exits_the_app() {
    let mut app = app();
    let flag = app.world().resource::<Shutdown>().0.clone();
    flag.store(true, Ordering::Relaxed);
    let exit = app.run();
    assert_eq!(exit, bevy::app::AppExit::Success);
}

#[derive(Resource)]
struct TicksMirror(Arc<AtomicU64>);

/// 1.7: every tick updates the mirror.
fn mirror(sim: Res<MatchSim>, out: Res<TicksMirror>) {
    out.0.store(sim.tick as u64, Ordering::Relaxed);
}

/// The done-when: the server runs 10 minutes headless without a late tick.
#[test]
fn runs_ten_minutes_headless_without_a_late_tick() {
    let mut app = app();
    let flag = app.world().resource::<Shutdown>().0.clone();
    let ticks = Arc::new(AtomicU64::new(0));
    app.insert_resource(TicksMirror(ticks.clone()));
    app.add_systems(FixedMain, mirror);
    let started = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(600));
        flag.store(true, Ordering::Relaxed);
    });
    let exit = app.run();
    assert_eq!(exit, bevy::app::AppExit::Success);
    let expected = started.elapsed().as_secs_f64() * 64.0;
    let actual = ticks.load(Ordering::Relaxed) as f64;
    assert!(
        actual >= expected * 0.9 && actual <= expected * 1.02,
        "late ticks: ran {actual}, expected about {expected}"
    );
}
