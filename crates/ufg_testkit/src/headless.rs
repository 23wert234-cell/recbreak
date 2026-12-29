//! Headless App builder (SPEC.md 1.5 "Processes and Apps": headless Apps run
//! without a window; 1.6: fixed timestep at `TICK_HZ`).
//!
//! No window, no rendering, no audio: the minimum plugin set plus the fixed
//! timestep at `TICK_HZ`. Tests drive ticks with [`run_fixed_updates`].

use bevy::app::{App, FixedMain, PluginGroup, ScheduleRunnerPlugin};
use bevy::prelude::{Fixed, MinimalPlugins, Time};
use ufg_core::tick::TICK_HZ;

/// No-op system whose only job is to make `add_systems` create the
/// `FixedMain` schedule when no other system has been added to it.
fn ensure_fixed_main() {}

/// Build a headless App: minimal plugins, fixed timestep at `TICK_HZ`, and a
/// schedule runner that exits after one pass (tests drive ticks themselves).
pub fn build_headless_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_once()));
    // `MainSchedulePlugin` comes with the minimal plugin set, so `FixedMain`
    // already exists; `run_fixed_updates` runs every fixed label.
    app.insert_resource(Time::<Fixed>::from_hz(TICK_HZ as f64));
    app
}

/// Run `ticks` fixed updates directly, without the runner loop. Runs the
/// whole [`FixedMain`] schedule so that every fixed label — including the
/// per-tick input collection in `FixedPreUpdate` — runs each tick.
pub fn run_fixed_updates(app: &mut App, ticks: u32) {
    // `add_systems` creates the schedule if it does not exist yet.
    app.add_systems(FixedMain, ensure_fixed_main);
    for _ in 0..ticks {
        app.world_mut().run_schedule(FixedMain);
    }
}
