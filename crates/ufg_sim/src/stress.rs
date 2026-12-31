//! SPEC.md 5.3 (Stress) — `Stress.value` on the server, the event
//! increases and the decay. Task DMG-03.
//!
//! `Stress.value` is 0..1 and falls by 0.12 per second. Events raise it:
//! an enemy bullet passing within 1.5 m of the camera, once per bullet,
//! 0.10; a bullet impact within 1.0 m, 0.08; an explosion,
//! `0.6 · sat(1 − distance / 15 m)`; taking damage, 0.30. The value
//! clamps to 0..1. The reload variant at reload start (5.3) is chosen
//! from this value in `weapon::step_weapon`.
//!
//! 1.10: the functions are pure in their arguments.
#![forbid(unsafe_code)]

/// The decay of [`Stress`]: 0.12 per second (5.3 Stress).
pub const DECAY_PER_SECOND: f32 = 0.12;
/// The tick length (1.6).
pub const TICKS_PER_SECOND: f32 = 64.0;
/// An enemy bullet passing within 1.5 m of the camera, once per bullet
/// (5.3 Stress).
pub const NEAR_PASS: f32 = 0.10;
/// A bullet impact within 1.0 m (5.3 Stress).
pub const NEAR_IMPACT: f32 = 0.08;
/// The range of the explosion increase: `0.6 · sat(1 − d / 15 m)`
/// (5.3 Stress).
pub const EXPLOSION_RANGE_M: f32 = 15.0;
pub const EXPLOSION_MAX: f32 = 0.6;
/// Taking damage (5.3 Stress).
pub const DAMAGE: f32 = 0.30;

/// `Stress.value` 0..1 on the server (5.3 Stress).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Stress {
    /// 0..1.
    pub value: f32,
}

impl Stress {
    /// At 0 (5.3).
    pub fn new() -> Self {
        Stress { value: 0.0 }
    }

    /// Adds `delta`, clamped to 0..1 (5.3: `Stress.value` 0..1).
    pub fn add(&mut self, delta: f32) {
        self.value = (self.value + delta).clamp(0.0, 1.0);
    }

    /// Falls by 0.12 per second, `ticks` ticks long (5.3, 1.6), never
    /// below 0.
    pub fn decay(&mut self, ticks: u32) {
        let drop = DECAY_PER_SECOND * (ticks as f32) / TICKS_PER_SECOND;
        self.value = (self.value - drop).max(0.0);
    }

    /// An enemy bullet passes within 1.5 m of the camera, once per
    /// bullet: +0.10 (5.3 Stress).
    pub fn bullet_near_pass(&mut self) {
        self.add(NEAR_PASS);
    }

    /// A bullet impacts within 1.0 m: +0.08; farther away, nothing
    /// (5.3 Stress).
    pub fn bullet_impact(&mut self, distance_m: f32) {
        if distance_m <= 1.0 {
            self.add(NEAR_IMPACT);
        }
    }

    /// An explosion at `distance_m`: `0.6 · sat(1 − distance / 15 m)`
    /// (5.3 Stress), `sat` clamping the factor to 0..1.
    pub fn explosion(&mut self, distance_m: f32) {
        let factor = (1.0 - distance_m / EXPLOSION_RANGE_M).clamp(0.0, 1.0);
        self.add(EXPLOSION_MAX * factor);
    }

    /// Taking damage: +0.30 (5.3 Stress).
    pub fn took_damage(&mut self) {
        self.add(DAMAGE);
    }
}
