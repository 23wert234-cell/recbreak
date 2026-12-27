//! SPEC.md 3.3 — trigonometry and exponentials for simulation.
//!
//! Simulation math goes through the `libm` crate, never the platform math
//! library, so both systems compute identical values.

/// Degrees to radians.
pub const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;

pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

pub fn tan(x: f32) -> f32 {
    libm::tanf(x)
}

pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}
