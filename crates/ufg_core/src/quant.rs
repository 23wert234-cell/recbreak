//! SPEC.md 3.3 — quantised simulation types.
//!
//! At the end of every tick both client and server write results back through
//! these types so both continue from identical values: position in 1/1024 m,
//! velocity in 1/256 m/s, angles in units of 360/65536 degrees. Quantising
//! rounds to the nearest unit, so the round-trip error never reaches one unit.

/// Position unit: 1/1024 m (SPEC.md 3.3, `[i32;3]` in 1/1024 m).
pub const POS_UNIT_M: f32 = 1.0 / 1024.0;

/// Velocity unit: 1/256 m/s (SPEC.md 3.3, `[i16;3]` in 1/256 m/s).
pub const VEL_UNIT_M_S: f32 = 1.0 / 256.0;

/// Angle unit: 360/65536 degrees (SPEC.md 3.3, `unit 360/65536 degrees`).
pub const ANGLE_UNIT_DEG: f32 = 360.0 / 65536.0;

/// Position in 1/1024 m. Saturates at the `i32` ends (±2 097 151 m).
pub fn quantise_pos_m(value_m: f32) -> i32 {
    (value_m * 1024.0).round() as i32
}

/// Position from 1/1024 m.
pub fn dequantise_pos_m(quantised: i32) -> f32 {
    quantised as f32 * POS_UNIT_M
}

/// Velocity in 1/256 m/s. Saturates at the `i16` ends (±127.75 m/s).
pub fn quantise_vel_m_s(value_m_s: f32) -> i16 {
    (value_m_s * 256.0).round().clamp(-32768.0, 32767.0) as i16
}

/// Velocity from 1/256 m/s.
pub fn dequantise_vel_m_s(quantised: i16) -> f32 {
    quantised as f32 * VEL_UNIT_M_S
}

/// Yaw in 360/65536 degrees, wrapped into `0..360` (SPEC.md 3.3, `view_yaw u16`).
pub fn quantise_angle_deg(value_deg: f32) -> u16 {
    let wrapped = value_deg.rem_euclid(360.0);
    (wrapped / ANGLE_UNIT_DEG).round() as u16
}

/// Yaw from 360/65536 degrees, in `0..360`.
pub fn dequantise_angle_deg(quantised: u16) -> f32 {
    quantised as f32 * ANGLE_UNIT_DEG
}

/// Signed angle (pitch, off-axes) in 360/65536 degrees (SPEC.md 3.3, `i16`).
pub fn quantise_signed_angle_deg(value_deg: f32) -> i16 {
    (value_deg / ANGLE_UNIT_DEG)
        .round()
        .clamp(-32768.0, 32767.0) as i16
}

/// Signed angle from 360/65536 degrees.
pub fn dequantise_signed_angle_deg(quantised: i16) -> f32 {
    quantised as f32 * ANGLE_UNIT_DEG
}

/// Position `[i32;3]` in 1/1024 m.
pub fn quantise_pos(value: [f32; 3]) -> [i32; 3] {
    [
        quantise_pos_m(value[0]),
        quantise_pos_m(value[1]),
        quantise_pos_m(value[2]),
    ]
}

/// Velocity `[i16;3]` in 1/256 m/s.
pub fn quantise_vel(value: [f32; 3]) -> [i16; 3] {
    [
        quantise_vel_m_s(value[0]),
        quantise_vel_m_s(value[1]),
        quantise_vel_m_s(value[2]),
    ]
}
