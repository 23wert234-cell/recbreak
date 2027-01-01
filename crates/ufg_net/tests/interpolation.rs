//! NET-06: the shared protocol enables delayed interpolation on continuous
//! replicated state, with a 31.25 ms server send interval and ratio 2.0.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use bevy::{MinimalPlugins, app::App, state::app::StatesPlugin};
use lightyear::core::tick::TickDuration;
use lightyear::prelude::client::ClientPlugins;
use lightyear::prelude::*;
use ufg_core::state::{AimState, DoorState, GrenadeState, MotorState};
use ufg_net::protocol::register_protocol;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins(StatesPlugin);
    register_protocol(&mut app);
    app.add_plugins(ClientPlugins {
        tick_duration: Duration::from_secs_f64(1.0 / 64.0),
    });
    ufg_net::protocol::configure_interpolation(&mut app);
    app
}

/// The configured snapshot interval is exactly two simulation ticks at the
/// fixed protocol rate: `2 * (1 / 64) s = 31.25 ms`. With ratio 2 its
/// configured interpolation base delay is exactly 62.5 ms, before the separate
/// additive jitter margin.
#[test]
fn configuration_matches_protocol_delay() {
    let app = app();
    let config = app.world().get_resource::<InterpolationConfig>().unwrap();
    assert_eq!(config.min_delay, Duration::ZERO);
    assert_eq!(config.send_interval_ratio, 2.0);
    assert_eq!(config.sync.jitter_multiple, 4u8);
    assert_eq!(config.sync.jitter_margin, 1.0);
    let tick_duration = app.world().get_resource::<TickDuration>().unwrap();
    assert_eq!(tick_duration.as_secs_f64(), 1.0 / 64.0);
    // Server snapshots are sent once every two fixed ticks (31.25 ms).
    let send_ns = tick_duration.as_nanos() as u64 * 2;
    assert_eq!(send_ns, 31_250_000);
    let min_ns = config.min_delay.as_nanos() as u64;
    let base_delay =
        Duration::from_nanos(min_ns.max((send_ns as f32 * config.send_interval_ratio) as u64));
    assert_eq!(base_delay.as_nanos(), 62_500_000);
}

/// These rules use the real component Ease implementations. Discrete door
/// state deliberately has no interpolation rule: its open direction and tick
/// must remain exact, while DoorSim animates the local leaf continuously (12.1).
#[test]
fn continuous_components_are_interpolated_and_discrete_door_is_not() {
    let app = app();
    let registry = app.world().get_resource::<InterpolationRegistry>().unwrap();
    assert!(registry.interpolated::<MotorState>());
    assert!(registry.interpolated::<AimState>());
    assert!(registry.interpolated::<GrenadeState>());
    assert!(!registry.interpolated::<DoorState>());
}
