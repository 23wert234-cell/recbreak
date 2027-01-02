//! SPEC.md 5.6 — hitboxes. Task DMG-01.
//!
//! 15 capsules per body, computed by a pure function from `MotorState`
//! and `AimState`. No skeletal animation runs on the server.
//!
//! Coordinates in body space at yaw 0: X right, Y up, Z back. The
//! stand and crouch capsules come from `hitboxes.ron` (the table of
//! 5.6); the left side mirrors X in the data. The four steps of 5.6:
//!
//! 1. Interpolate standing and crouched values with `stance_t`.
//! 2. Rotate neck, head, chest and arms around the pelvis centre:
//!    pitch by 0.6 × view pitch, limited to ±40°.
//! 3. Shift by lean: chest and arms 0.16 m, neck 0.24 m, head 0.32 m
//!    at full lean.
//! 4. Rotate by view yaw and add the body position.
//!
//! 1.10: the function is pure in its arguments.
#![forbid(unsafe_code)]

use ufg_core::data::{Capsule, Hitboxes};

use crate::aim::AimState;
use crate::movement::MotorState;

/// The factor of the view pitch (5.6 step 2).
pub const PITCH_FACTOR: f32 = 0.6;
/// The pitch limit around the pelvis centre, degrees (5.6 step 2).
pub const PITCH_LIMIT_DEG: f32 = 40.0;

/// The lean shift of each capsule at full lean, metres (5.6 step 3),
/// in file order: chest and arms 0.16, neck 0.24, head 0.32.
const LEAN_SHIFT_M: [f64; 15] = [
    0.32, 0.24, 0.16, 0.0, 0.0, 0.16, 0.16, 0.16, 0.16, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
];

/// True for the capsules that step 2 rotates: neck, head, chest and
/// arms, in file order (0 head, 1 neck, 2 chest, 5–8 arms).
fn pitch_rotated(index: usize) -> bool {
    matches!(index, 0 | 1 | 2 | 5 | 6 | 7 | 8)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn lerp3(a: &[f64], b: &[f64], t: f64) -> [f64; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

/// The capsule count required by 5.6 and stored by the history (3.5).
pub const HITBOX_COUNT: usize = 15;

/// Fill fifteen existing named capsules with the world-space geometry from
/// `MotorState` and `AimState`. No computation allocates; callers that record
/// the hot path reuse their buffers instead of cloning a new `Vec<Capsule>`.
pub fn fill_body_hitboxes(motor: &MotorState, aim: &AimState, hb: &Hitboxes, out: &mut [Capsule]) {
    assert_eq!(out.len(), HITBOX_COUNT);
    let t = f64::from(motor.stance_t);
    let stand = &hb.stand;
    let crouch = &hb.crouch;

    // Step 1: interpolate standing and crouched values.
    let mut body = [([0.0; 3], [0.0; 3], 0.0); HITBOX_COUNT];
    for i in 0..HITBOX_COUNT {
        // These fixed data slots are validated by the core data tests (5.6).
        let s = &stand[i];
        let c = &crouch[i];
        body[i] = (
            lerp3(&s.a, &c.a, t),
            lerp3(&s.b, &c.b, t),
            lerp(s.radius, c.radius, t),
        );
    }

    // Step 2: rotate neck, head, chest and arms around the pelvis
    // centre: pitch by 0.6 × view pitch, limited to ±40° (1.12:
    // `Quat::from_rotation_x(pitch)`; +X right, +Y up, +Z back).
    let pitch_deg = (PITCH_FACTOR * aim.view_pitch_deg).clamp(-PITCH_LIMIT_DEG, PITCH_LIMIT_DEG);
    let theta = f64::from(pitch_deg).to_radians();
    let (cos_p, sin_p) = (theta.cos(), theta.sin());
    let centre = midpoint(&body[4].0, &body[4].1); // the pelvis capsule

    // Steps 3 and 4 in one pass: shift by lean, rotate by view yaw,
    // add the body position (1.12: `Quat::from_rotation_y(-yaw)`).
    let yaw = f64::from(aim.view_yaw_deg).to_radians();
    let (cos_y, sin_y) = (yaw.cos(), yaw.sin());
    let lean = f64::from(motor.lean);
    let pos = [
        f64::from(motor.pos[0]),
        f64::from(motor.pos[1]),
        f64::from(motor.pos[2]),
    ];

    for i in 0..HITBOX_COUNT {
        let capsule = &mut out[i];
        let (a, b, radius) = body[i];
        let (a, b) = if pitch_rotated(i) {
            (
                add_centre(&rotate_x(&sub(&a, &centre), cos_p, sin_p), &centre),
                add_centre(&rotate_x(&sub(&b, &centre), cos_p, sin_p), &centre),
            )
        } else {
            (a, b)
        };
        let shift = LEAN_SHIFT_M[i] * lean;
        let shifted = |v: [f64; 3]| [v[0] + shift, v[1], v[2]];
        let (a, b) = (shifted(a), shifted(b));
        // to_world: pos + right·x + up·y − forward·z (1.12).
        let to_world = |v: [f64; 3]| {
            [
                pos[0] + cos_y * v[0] - sin_y * v[2],
                pos[1] + v[1],
                pos[2] + sin_y * v[0] + cos_y * v[2],
            ]
        };
        capsule.a.clear();
        capsule.b.clear();
        capsule.a.extend_from_slice(&to_world(a));
        capsule.b.extend_from_slice(&to_world(b));
        capsule.radius = radius;
    }
}

/// The 15 hitbox capsules of one body in world space (5.6), from the
/// `MotorState` (position, `stance_t`, lean) and the `AimState` (view
/// yaw and pitch).
pub fn body_hitboxes(motor: &MotorState, aim: &AimState, hb: &Hitboxes) -> Vec<Capsule> {
    let mut boxes = hb
        .stand
        .iter()
        .take(HITBOX_COUNT)
        .map(|capsule| Capsule {
            name: capsule.name.clone(),
            a: Vec::new(),
            b: Vec::new(),
            radius: 0.0,
        })
        .collect::<Vec<_>>();
    fill_body_hitboxes(motor, aim, hb, &mut boxes);
    boxes
}

fn midpoint(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [
        (a[0] + b[0]) / 2.0,
        (a[1] + b[1]) / 2.0,
        (a[2] + b[2]) / 2.0,
    ]
}

fn sub(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add_centre(v: &[f64; 3], c: &[f64; 3]) -> [f64; 3] {
    [v[0] + c[0], v[1] + c[1], v[2] + c[2]]
}

/// `Quat::from_rotation_x(theta)` on a vector (1.12): the rotation
/// around +X that takes +Y towards +Z for positive angles.
fn rotate_x(v: &[f64; 3], cos: f64, sin: f64) -> [f64; 3] {
    [v[0], v[1] * cos - v[2] * sin, v[1] * sin + v[2] * cos]
}
