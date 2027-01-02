//! SPEC.md 3.5 — the interpolation delay reported by Lightyear's input.
//!
//! The sender computes this after `SyncSet`, immediately before an
//! `InputMessage` is sent; the receiver stores it in `InterpolationDelay`.

use bevy::prelude::*;
use lightyear::core::time::PositiveTickDelta;
use lightyear::prelude::{InterpolationTimeline, LocalTimeline, NetworkTimeline};

/// A human shot retains at most this many ticks of hitbox delay.
pub const MAX_SHOT_DELAY: f32 = 16.0;

/// The exact native calculation stamped into an input message.
pub fn reported_interpolation_ticks(
    fixed_time: &Time<Fixed>,
    local_timeline: &LocalTimeline,
    interpolation_timeline: &InterpolationTimeline,
) -> f32 {
    let delay = local_timeline.instant(fixed_time) - interpolation_timeline.now();
    if delay.is_negative() {
        return 0.0;
    }
    let reported: PositiveTickDelta = delay.into();
    let mut total = reported.tick_diff() as f32;
    if !reported.overstep().value().is_zero() {
        // A positive tick delta stores the fraction towards the next tick.
        total += 1.0 - reported.overstep().to_f32();
    }
    total.max(0.0)
}

/// The delay used by a human weapon: the reported sub-tick value, capped.
pub fn shot_delay_ticks(
    fixed_time: &Time<Fixed>,
    local_timeline: &LocalTimeline,
    interpolation_timeline: &InterpolationTimeline,
) -> f32 {
    reported_interpolation_ticks(fixed_time, local_timeline, interpolation_timeline)
        .min(MAX_SHOT_DELAY)
}
