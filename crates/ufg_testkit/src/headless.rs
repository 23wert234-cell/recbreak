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

/// Stop the lightyear timeline sync from pacing a hand-stepped App.
///
/// A test steps the App with `app.update()` and manual time, far ahead of
/// the real-time embedded server. lightyear then slows the client clock
/// (prediction-window wait and speed control), so one update is not one
/// tick. In the test the sync has nothing to pace: widen the prediction
/// window and let the controller never adjust the speed. The game itself
/// keeps the defaults (3.4, 3.10).
pub fn no_timeline_wait(app: &mut App) {
    let mut delay = lightyear::prelude::client::InputDelayConfig::no_input_delay();
    delay.maximum_predicted_ticks = 16;
    // `LocalTimeline` starts at zero while the remote estimate does not. The
    // error margin is added to the initial resynchronization objective, so a
    // huge margin would shift the local clock far ahead of the server and
    // invalidate its input tick windows. Keep the test clock close to its peer.
    let cfg = lightyear::prelude::InputTimelineConfig::default()
        .with_sync_config(lightyear::prelude::SyncConfig {
            error_margin: 0.0,
            max_error_margin: 0.0,
            consecutive_errors_threshold: u8::MAX,
            speedup_factor: 1.0,
            ..Default::default()
        })
        .with_input_delay(delay);
    app.insert_resource(cfg);
}
