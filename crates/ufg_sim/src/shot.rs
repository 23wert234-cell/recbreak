//! SPEC 5.4 — firing a shot: the origin, the direction with the cone,
//! the zeroing angle and the recoil spring. Simulation in `f32` (1.12).
//!
//! The recoil state is quantised as the spec writes it: `x` in 1/1024
//! degree, `v` in 1/16 degree per second.

use ufg_core::data::{AllData, Weapon};
use ufg_core::rng;

use crate::movement::{World, free_length_world_and_doors};

/// 5.4: the recoil spring constant, rad/s.
pub const OMEGA: f64 = 18.0;

/// 5.4 RecoilState: angle `x` and rate `v` for pitch and yaw. `x` in
/// 1/1024 degree, `v` in 1/16 degree per second.
#[derive(
    bevy::ecs::component::Component,
    Clone,
    Copy,
    PartialEq,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct RecoilState {
    pub x: [i16; 2],
    pub v: [i16; 2],
}

/// One shot into the recoil spring (5.4). `r` is uniform in −1..1 from
/// the RECOIL stream; `stance_mult` is the stance multiplier
/// ([`kick_multiplier`]); `view` is the view angle in degrees and gets
/// the climb share of the kick. A single shot peaks at `K · (1 − climb)`
/// after 1/ω seconds and returns.
pub fn apply_shot(
    state: &mut RecoilState,
    w: &Weapon,
    r: f32,
    stance_mult: f32,
    view: &mut [f32; 2],
) {
    let kp = w.kick_pitch_deg * stance_mult as f64;
    let ky = w.kick_yaw_deg * stance_mult as f64;
    let climb = w.climb_share;
    let rf = r as f64;
    let vp = kp * (1.0 - climb) * OMEGA * std::f64::consts::E;
    let vy = rf * ky * (1.0 - climb) * OMEGA * std::f64::consts::E;
    state.v[0] += (vp * 16.0).round() as i16;
    state.v[1] += (vy * 16.0).round() as i16;
    view[0] += (rf * ky * climb) as f32;
    view[1] += (kp * climb) as f32;
}

/// One tick of the recoil spring (5.4): `a = v + ω·x; E = exp(−ω·dt);
/// x' = (x + a·dt)·E; v' = (v − a·ω·dt)·E`.
pub fn step_recoil(state: &mut RecoilState, dt: f64) {
    for i in 0..2 {
        let x = state.x[i] as f64 / 1024.0;
        let v = state.v[i] as f64 / 16.0;
        let a = v + OMEGA * x;
        let e = (-OMEGA * dt).exp();
        let nx = (x + a * dt) * e;
        let nv = (v - a * OMEGA * dt) * e;
        state.x[i] = (nx * 1024.0)
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        state.v[i] = (nv * 16.0)
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
    }
}

/// 5.4: "Crouched and still: kick ×0.8. Hip: kick ×1.25." `stance_t` is
/// 0 hip to 1 crouched; `speed` in m/s.
pub fn kick_multiplier(stance_t: f32, speed: f32) -> f32 {
    if stance_t >= 1.0 && speed <= 0.0 {
        0.8
    } else {
        1.25 + (1.0 - 1.25) * stance_t
    }
}

/// The height of a projectile at `range` metres along a shot leaving the
/// muzzle at `angle_deg`, with the 5.5 drag and gravity formulas:
/// `v1 = v0 · exp(−k·|v0|·sub_dt)`, `v1.y −= 9.81·sub_dt`, the step goes
/// from `p` to `p + (v0 + v1)/2·sub_dt`. Sub-steps are at most 8 m.
pub fn height_at(w: &Weapon, angle_deg: f64, range: f64) -> f64 {
    let v0 = w.muzzle_speed;
    let a = angle_deg.to_radians();
    let mut vel = [v0 * a.cos(), v0 * a.sin(), 0.0];
    let mut pos = [0.0; 3];
    let sub_dt = 1.0 / v0;
    let mut prev_x = 0.0;
    let mut prev_y = 0.0;
    while pos[0] < range {
        let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
        let e = (-w.drag_k * speed * sub_dt).exp();
        let v1 = [vel[0] * e, vel[1] * e - 9.81 * sub_dt, vel[2] * e];
        prev_x = pos[0];
        prev_y = pos[1];
        pos[0] += (vel[0] + v1[0]) * 0.5 * sub_dt;
        pos[1] += (vel[1] + v1[1]) * 0.5 * sub_dt;
        pos[2] += (vel[2] + v1[2]) * 0.5 * sub_dt;
        vel = v1;
    }
    let t = (range - prev_x) / (pos[0] - prev_x);
    prev_y + (pos[1] - prev_y) * t
}

/// 5.4 Zero: the one angle per weapon, computed at start-up, so that a
/// projectile that leaves the muzzle in the aiming pose crosses the line
/// of sight at 25 m with drag and gravity. Found by bisection on
/// [`height_at`]; added to the barrel pitch of every shot, aimed or not.
pub fn zero_angle(w: &Weapon) -> f32 {
    // The muzzle leaves 0.04 m below the line of sight (4.6), so the
    // projectile has to climb by that much on its way to 25 m.
    let mut lo = -0.5_f64;
    let mut hi = 0.5_f64;
    for _ in 0..60 {
        let mid = (lo + hi) * 0.5;
        if height_at(w, mid, 25.0) > MUZZLE_BELOW_PIVOT_M {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    ((lo + hi) * 0.5) as f32
}

/// One angle per weapon, in the weapon order of 1.12.
pub fn zero_angles(all: &AllData) -> Vec<f32> {
    all.weapons.iter().map(zero_angle).collect()
}

/// 5.4 step 3: the cone points, one per pellet, angular offsets
/// `[yaw, pitch]` in degrees. Uniform over the disc of radius
/// `lerp(cone_hip_deg, cone_aiming_deg, ads_t)`; the stream is
/// `(match_seed, SHOT, slot, shot counter)` (1.9).
pub fn cone_offsets(
    w: &Weapon,
    ads_t: f32,
    match_seed: u64,
    slot: u32,
    shot_counter: u32,
) -> Vec<[f32; 2]> {
    let pellets = w.pellets.unwrap_or(1).max(1) as usize;
    let radius = (w.cone_hip_deg + (w.cone_aiming_deg - w.cone_hip_deg) * ads_t as f64) as f32;
    let draws = rng::draw_u32(match_seed, 1, slot, shot_counter, 2 * pellets);
    let unit = |x: u32| (x >> 8) as f32 / 16777216.0;
    draws
        .chunks(2)
        .map(|pair| {
            let r = radius * unit(pair[0]).max(0.0).sqrt();
            let phi = 2.0 * std::f32::consts::PI * unit(pair[1]);
            [r * phi.cos(), r * phi.sin()]
        })
        .collect()
}

/// The forward vector of a (yaw, pitch) direction, the 4.6 convention.
fn forward_of(yaw_deg: f32, pitch_deg: f32) -> [f32; 3] {
    let y = yaw_deg.to_radians();
    let p = pitch_deg.to_radians();
    [y.sin() * p.cos(), p.sin(), -y.cos() * p.cos()]
}

/// 4.6: the muzzle sits this far below the pivot line, metres.
pub const MUZZLE_BELOW_PIVOT_M: f64 = 0.04;

/// 4.6 "Shoulder point", metres: right, up, back of the camera position in
/// a frame that has only the view yaw.
const SHOULDER_M: [f32; 3] = [0.16, -0.18, 0.05];

/// 4.6 weapon pivot: `lerp(shoulder point, camera, smoothstep(ads_t))`.
pub fn weapon_pivot(camera: [f32; 3], view_yaw_deg: f32, ads_t: f32) -> [f32; 3] {
    let t = ads_t.clamp(0.0, 1.0);
    let hip = 1.0 - t * t * (3.0 - 2.0 * t);
    let forward = forward_of(view_yaw_deg, 0.0);
    let right = forward_of(view_yaw_deg + 90.0, 0.0);
    [
        camera[0] + (right[0] * SHOULDER_M[0] - forward[0] * SHOULDER_M[2]) * hip,
        camera[1] + SHOULDER_M[1] * hip,
        camera[2] + (right[2] * SHOULDER_M[0] - forward[2] * SHOULDER_M[2]) * hip,
    ]
}

/// 4.6 muzzle: pivot + barrel rotation · `(0, −0.04, −muzzle_m)`.
pub fn muzzle_position(pivot: [f32; 3], barrel_deg: [f32; 2], muzzle_m: f32) -> [f32; 3] {
    let forward = forward_of(barrel_deg[0], barrel_deg[1]);
    let up = forward_of(barrel_deg[0], barrel_deg[1] + 90.0);
    let down = MUZZLE_BELOW_PIVOT_M as f32;
    std::array::from_fn(|i| pivot[i] + forward[i] * muzzle_m - up[i] * down)
}

/// 5.4 step 3: the shot direction — the barrel direction plus one cone
/// point. `offset` is a [`cone_offsets`] entry.
pub fn shot_direction(barrel_deg: [f32; 2], offset: [f32; 2]) -> [f32; 3] {
    forward_of(barrel_deg[0] + offset[0], barrel_deg[1] + offset[1])
}

/// 5.4 step 2 and "Blocked line to the muzzle": the origin is the
/// muzzle; if a ray from the camera position to the muzzle against
/// `World` and `Door` hits, the shot starts at the camera position.
pub fn shot_origin(camera_pos: [f32; 3], muzzle: [f32; 3], world: &World) -> [f32; 3] {
    let delta = [
        muzzle[0] - camera_pos[0],
        muzzle[1] - camera_pos[1],
        muzzle[2] - camera_pos[2],
    ];
    let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let free = free_length_world_and_doors(world, camera_pos, delta, 0.04);
    if free < len { camera_pos } else { muzzle }
}
