//! SPEC.md 1.6 — time constants and the tick type.
//!
//! Game time in rules is counted in ticks (`u32`), never in floating-point
//! seconds.

/// Simulation runs at 64 Hz (SPEC.md 1.6).
pub const TICK_HZ: u32 = 64;

/// One tick lasts 15.625 ms (SPEC.md 1.6).
pub const TICK_MS: f32 = 15.625;

/// At most 8 ticks are caught up per frame; the rest is dropped and logged
/// (SPEC.md 1.6).
pub const MAX_CATCHUP_TICKS: u32 = 8;

/// Replication is sent at 32 Hz (SPEC.md 1.6).
pub const REPLICATION_HZ: u32 = 32;

/// Game time, counted in ticks (SPEC.md 1.6).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct Tick(pub u32);

impl Tick {
    /// The raw tick count.
    pub fn as_u32(self) -> u32 {
        self.0
    }

    /// The next tick.
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// Ticks spanned from `earlier` to `self`, saturating at zero backwards.
    pub fn until(self, earlier: Self) -> u32 {
        self.0.wrapping_sub(earlier.0)
    }
}
