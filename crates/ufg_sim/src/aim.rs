//! SPEC.md 4.6 — free aim, sway and the weapon near walls. The view and
//! the barrel are separate directions; the mouse moves the barrel first
//! and the view follows at an interpolated rate. All angles in degrees,
//! simulation in `f32` (1.12). The quantised view follow rounds the moved
//! amount to whole units of 360/65536 degrees (4.6, `ANGLE_UNIT_DEG`).
use ufg_core::data::Player;
use ufg_core::quant::ANGLE_UNIT_DEG;
use ufg_core::rng;

use crate::movement::{World, camera_position, free_length_world_and_doors};

/// The one-tick step, 1.6 (SPEC 1.6).
pub const DT: f32 = 1.0 / 64.0;

/// 4.6: view and barrel offset, in degrees. The barrel direction is
/// view + offset (+ sway + recoil, added by the caller).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AimState {
    pub view_yaw_deg: f32,
    pub view_pitch_deg: f32,
    pub off_yaw_deg: f32,
    pub off_pitch_deg: f32,
}

/// 4.6 step 1 to 4: `off += delta`; the elliptical limit; the quantised
/// view follow; the pitch limits. `ads_t` interpolates the limits and
/// the follow rate. `dt` is the tick length in seconds.
pub fn step_aim(
    state: &AimState,
    delta_deg: [f32; 2],
    ads_t: f32,
    dt: f32,
    cfg: &Player,
) -> AimState {
    let fa = &cfg.free_aim;
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let lx = lerp(
        fa.offset_limit_hip[0],
        fa.offset_limit_aiming[0],
        ads_t as f64,
    );
    let ly = lerp(
        fa.offset_limit_hip[1],
        fa.offset_limit_aiming[1],
        ads_t as f64,
    );
    let rate = lerp(
        fa.view_follow_rate_hip,
        fa.view_follow_rate_aiming,
        ads_t as f64,
    );

    // 1: off += delta
    let mut off = [
        state.off_yaw_deg as f64 + delta_deg[0] as f64,
        state.off_pitch_deg as f64 + delta_deg[1] as f64,
    ];
    let mut view = [state.view_yaw_deg as f64, state.view_pitch_deg as f64];

    // 2: the elliptical limit
    let e = (off[0] / lx).powi(2) + (off[1] / ly).powi(2);
    if e > 1.0 {
        let ed = e.sqrt();
        let clamped = [off[0] / ed, off[1] / ed];
        view[0] += off[0] - clamped[0];
        view[1] += off[1] - clamped[1];
        off = clamped;
    }

    // 3: the quantised view follow
    let s = 1.0 - (-rate * dt as f64).exp();
    let moved = [off[0] * s, off[1] * s];
    let unit = ANGLE_UNIT_DEG as f64;
    let q = [(moved[0] / unit).round(), (moved[1] / unit).round()];
    let stepped = [q[0] * unit, q[1] * unit];
    view[0] += stepped[0];
    view[1] += stepped[1];
    off[0] -= stepped[0];
    off[1] -= stepped[1];

    // 4: the view pitch limit
    view[1] = view[1].clamp(-fa.view_pitch_limit, fa.view_pitch_limit);

    AimState {
        view_yaw_deg: view[0] as f32,
        view_pitch_deg: view[1] as f32,
        off_yaw_deg: off[0] as f32,
        off_pitch_deg: off[1] as f32,
    }
}

/// 4.6 sway: the yaw and pitch offset in degrees, in `f64`. `t = tick /
/// 64`; `p0..p3` are the four draws of the `SWAY` stream (1.9, purpose
/// 4, one per slot), each · 2π. `A` is the interpolated base amplitude
/// times the crouch, speed, stamina and stress multipliers.
pub fn sway_deg(
    match_seed: u64,
    slot: u32,
    tick: u32,
    ads_t: f32,
    stance_t: f32,
    speed_m_s: f32,
    stamina: f32,
    stress: f32,
    cfg: &Player,
) -> [f64; 2] {
    let fa = &cfg.free_aim;
    let draws = rng::draw_u32(match_seed, 4, slot, 0, 4);
    let tau = std::f64::consts::TAU;
    let mut p = [0.0f64; 4];
    for i in 0..4 {
        // 1.9: (x >> 8) as f32 / 16777216.0, each · 2π.
        p[i] = ((draws[i] >> 8) as f32 / 16777216.0) as f64 * tau;
    }
    let t = tick as f64 / 64.0;
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;

    let mut a = lerp(
        fa.sway_amplitude_hip,
        fa.sway_amplitude_aiming,
        ads_t as f64,
    );
    a *= lerp(1.0, fa.sway_crouch_still_multiplier, stance_t as f64);
    a *= 1.0 + speed_m_s as f64 / 2.6;
    let stamina = stamina as f64;
    if stamina < fa.sway_stamina_threshold {
        a *= 1.0 + (fa.sway_stamina_threshold - stamina) / 20.0;
    }
    a *= 1.0 + stress as f64;

    let f = &fa.sway_frequencies;
    let yaw = a
        * ((std::f64::consts::TAU * f[0] * t + p[0]).sin()
            + 0.5 * (std::f64::consts::TAU * f[1] * t + p[1]).sin());
    let pitch = a
        * ((std::f64::consts::TAU * f[2] * t + p[2]).sin()
            + 0.5 * (std::f64::consts::TAU * f[3] * t + p[3]).sin());
    [yaw, pitch]
}

/// The barrel direction: view + offset + sway + recoil, with the barrel pitch
/// limited to ±85 (4.6 step 4). Returns (yaw, pitch) in degrees.
pub fn barrel_dir_deg(aim: &AimState, sway: [f64; 2], recoil: [f32; 2], cfg: &Player) -> [f32; 2] {
    let yaw = aim.view_yaw_deg as f64 + aim.off_yaw_deg as f64 + sway[0] + recoil[0] as f64;
    let pitch = (aim.view_pitch_deg as f64 + aim.off_pitch_deg as f64 + sway[1] + recoil[1] as f64)
        .clamp(
            -cfg.free_aim.barrel_pitch_limit,
            cfg.free_aim.barrel_pitch_limit,
        );
    [yaw as f32, pitch as f32]
}

/// The forward vector of a (yaw, pitch) direction, 1.12.
pub fn forward_of(yaw_deg: f32, pitch_deg: f32) -> [f32; 3] {
    let y = yaw_deg.to_radians();
    let p = pitch_deg.to_radians();
    [y.sin() * p.cos(), p.sin(), -y.cos() * p.cos()]
}

/// 4.6: the shoulder point — the camera position + `(0.16, −0.18, 0.05)`
/// m in a frame that has only the view yaw (right, up, back).
pub fn shoulder_point(camera_pos: [f32; 3], view_yaw_deg: f32) -> [f32; 3] {
    let y = view_yaw_deg.to_radians();
    let right = [y.cos(), 0.0, y.sin()];
    let back = [-y.sin(), 0.0, y.cos()];
    let mut p = camera_pos;
    for i in 0..3 {
        p[i] += 0.16 * right[i] + 0.05 * back[i];
    }
    p[1] += -0.18;
    p
}

/// 4.6: the weapon pivot, `lerp(shoulder point, camera position,
/// smoothstep(ads_t))`.
pub fn weapon_pivot(shoulder: [f32; 3], camera_pos: [f32; 3], ads_t: f32) -> [f32; 3] {
    let t = ads_t.clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    let mut p = [0.0; 3];
    for i in 0..3 {
        p[i] = shoulder[i] + (camera_pos[i] - shoulder[i]) * s;
    }
    p
}

/// 4.6: the muzzle — pivot + barrel rotation · `(0, −0.04, −muzzle_m)`.
pub fn muzzle_position(pivot: [f32; 3], barrel: [f32; 2], muzzle_m: f32) -> [f32; 3] {
    let fwd = forward_of(barrel[0], barrel[1]);
    // The local up axis: the derivative of `forward_of` over pitch, which
    // is orthogonal to it and equals (0, 1, 0) at zero pitch.
    let y = barrel[0].to_radians();
    let p = barrel[1].to_radians();
    let up = [-y.sin() * p.sin(), p.cos(), y.cos() * p.sin()];
    let mut p = pivot;
    for i in 0..3 {
        p[i] += -0.04 * up[i] + muzzle_m * fwd[i];
    }
    p
}

/// 4.6: the result of the wall check. `free_m` is the distance the
/// sphere cast travelled; `retracted_m` the blocked length moved back,
/// capped at 0.25 m; `over_max` means the weapon tilts and cannot fire;
/// `tilt_t` is 0..1 of the 0.15 s tilt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WallRetraction {
    pub free_m: f32,
    pub retracted_m: f32,
    pub over_max: bool,
    pub tilt_t: f32,
    pub can_fire: bool,
}

/// 4.6 weapon near walls: sphere cast (radius `wall_check_radius`) from
/// the shoulder point along the barrel for `muzzle_m`, against `World`
/// and `Door`. The weapon moves back by the blocked length, up to
/// `wall_retraction_max`; more blocked than that tilts it up
/// `wall_tilt_deg` over `wall_tilt_time` and it cannot fire. `prev_tilt_t`
/// carries the tilt between ticks.
pub fn wall_retraction(
    shoulder: [f32; 3],
    barrel: [f32; 2],
    muzzle_m: f32,
    world: &World,
    cfg: &Player,
    prev_tilt_t: f32,
    dt: f32,
) -> WallRetraction {
    let fa = &cfg.free_aim;
    let dir = forward_of(barrel[0], barrel[1]);
    let delta = [dir[0] * muzzle_m, dir[1] * muzzle_m, dir[2] * muzzle_m];
    let free_m = free_length_world_and_doors(world, shoulder, delta, fa.wall_check_radius as f32);
    let blocked = (muzzle_m - free_m).max(0.0);
    let max = fa.wall_retraction_max as f32;
    let retracted_m = blocked.min(max);
    let over_max = blocked > max;
    let rate = dt / fa.wall_tilt_time as f32;
    let tilt_t = if over_max {
        (prev_tilt_t + rate).min(1.0)
    } else {
        (prev_tilt_t - rate).max(0.0)
    };
    WallRetraction {
        free_m,
        retracted_m,
        over_max,
        tilt_t,
        can_fire: !over_max,
    }
}

/// 4.7 camera position + 4.6 shoulder, pivot and wall check in one call:
/// the game path. `recoil` and `sway` are added to the barrel direction.
#[allow(clippy::too_many_arguments)]
pub fn step_aim_full(
    aim: &AimState,
    delta_deg: [f32; 2],
    ads_t: f32,
    recoil: [f32; 2],
    sway: [f64; 2],
    motor_pos: [f32; 3],
    stance_t: f32,
    lean: f32,
    view_yaw_deg: f32,
    muzzle_m: f32,
    world: &World,
    cfg: &Player,
    prev_tilt_t: f32,
) -> (AimState, WallRetraction, [f32; 3], [f32; 3], [f32; 3]) {
    let aim = step_aim(aim, delta_deg, ads_t, DT, cfg);
    let camera = camera_position(motor_pos, stance_t, view_yaw_deg, lean, cfg);
    let shoulder = shoulder_point(camera, view_yaw_deg);
    let pivot = weapon_pivot(shoulder, camera, ads_t);
    let barrel = barrel_dir_deg(&aim, sway, recoil, cfg);
    let wall = wall_retraction(shoulder, barrel, muzzle_m, world, cfg, prev_tilt_t, DT);
    (aim, wall, camera, shoulder, pivot)
}
