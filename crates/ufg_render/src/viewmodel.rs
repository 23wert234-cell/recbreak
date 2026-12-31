//! SPEC.md 7.4 (First person) and 6.3 (zoom) — the weapon in first
//! person and the sight zoom. Task REN-05.
//!
//! The weapon pose in view space: hip position `(0.11, −0.16, −0.34)` m;
//! the aiming position puts the chosen sight socket on the camera axis at
//! 0.32 m for rifles and 0.45 m for pistols; movement between them
//! follows `ads_t` with smoothstep. Cosmetic weapon motion (position and
//! roll only, never direction): inertia offset up to 12 mm against look
//! speed, step motion 6 mm, roll 2° against strafe, kick back 14 mm per
//! shot returning in 0.09 s, multiplied by 0.35 while aiming.
//!
//! The zoom field of view (6.3): iron and dot use
//! `F' = 2·atan(tan(F/2) / lerp(1, 1.25, ads_t))`; a scope uses 4.0 or
//! 6.0 applied from `ads_t = 0.8` to 1.0, and the scope mask is drawn in
//! the lens pass from `ads_t = 0.9`.
//!
//! 1.10: the functions are pure in their arguments.
#![forbid(unsafe_code)]

use ufg_core::data::Weapon;

/// The hip position of the weapon in view space, metres (7.4).
pub const HIP_POSITION: [f32; 3] = [0.11, -0.16, -0.34];
/// The sight socket on the camera axis while aiming, rifles (7.4).
pub const RIFLE_SIGHT_DISTANCE_M: f32 = 0.32;
/// The sight socket on the camera axis while aiming, pistols (7.4).
pub const PISTOL_SIGHT_DISTANCE_M: f32 = 0.45;
/// The muzzle sits this far below the pivot line, metres (4.6:
/// `pivot + barrel rotation · (0, −0.04, −muzzle_m)`).
pub const MUZZLE_BELOW_PIVOT_M: f32 = 0.04;
/// Cosmetic kick back per shot, metres, and its return time, seconds
/// (7.4).
pub const KICK_BACK_M: f32 = 0.014;
pub const KICK_RETURN_S: f32 = 0.09;
/// Cosmetic motion is multiplied by this while aiming (7.4).
pub const AIM_MOTION_MULTIPLIER: f32 = 0.35;
/// Inertia offset limit against look speed, metres (7.4).
pub const INERTIA_LIMIT_M: f32 = 0.012;
/// Step motion, metres (7.4).
pub const STEP_MOTION_M: f32 = 0.006;
/// Roll against strafe, degrees (7.4).
pub const STRAFE_ROLL_DEG: f32 = 2.0;
/// The zoom multiplier of iron and dot sights (6.3, `data/lens.ron`).
pub const IRON_DOT_MULTIPLIER: f64 = 1.25;
/// The zoom multipliers of the scopes (6.3, `data/lens.ron`).
pub const SCOPE_4X: f64 = 4.0;
pub const SCOPE_6X: f64 = 6.0;
/// The scope zoom ramps from `ads_t = 0.8` (6.3).
pub const SCOPE_ADS_START: f64 = 0.8;
/// The scope mask is drawn from `ads_t = 0.9` (6.3).
pub const SCOPE_MASK_ADS_START: f32 = 0.9;

/// The sight of the held weapon (1.12: iron 0, dot 1, scope 2). The
/// scope multiplier comes from its `sights` entry (6.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sight {
    Iron,
    Dot,
    Scope4,
    Scope6,
}

/// The sight of a weapon from its `sights` entries; `None` when the
/// weapon lists no sight we know.
pub fn sight_of(w: &Weapon) -> Option<Sight> {
    for s in &w.sights {
        match s.as_str() {
            "iron" => return Some(Sight::Iron),
            "dot" => return Some(Sight::Dot),
            "scope 4x" => return Some(Sight::Scope4),
            "scope 6x" => return Some(Sight::Scope6),
            _ => {}
        }
    }
    None
}

/// True for pistols and revolvers (7.4: 0.45 m; all others 0.32 m).
pub fn is_pistol(w: &Weapon) -> bool {
    w.class == "Pistol" || w.class == "Revolver"
}

/// The sight socket on the camera axis while aiming, metres (7.4).
pub fn aim_distance_m(w: &Weapon) -> f32 {
    if is_pistol(w) {
        PISTOL_SIGHT_DISTANCE_M
    } else {
        RIFLE_SIGHT_DISTANCE_M
    }
}

/// Smoothstep, `3t² − 2t³` (7.4: "Movement between them follows `ads_t`
/// with smoothstep").
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weapon position in view space for `ads_t` (7.4): the hip position
/// at `ads_t = 0`, the aiming position at `ads_t = 1` — the sight socket
/// on the camera axis at [`aim_distance_m`] in front of the camera, the
/// weapon [`MUZZLE_BELOW_PIVOT_M`] below it — and smoothstep in between.
pub fn weapon_position(w: &Weapon, ads_t: f32) -> [f32; 3] {
    let t = smoothstep(ads_t);
    let aim = [0.0, -MUZZLE_BELOW_PIVOT_M, -aim_distance_m(w)];
    [
        HIP_POSITION[0] + (aim[0] - HIP_POSITION[0]) * t,
        HIP_POSITION[1] + (aim[1] - HIP_POSITION[1]) * t,
        HIP_POSITION[2] + (aim[2] - HIP_POSITION[2]) * t,
    ]
}

/// The zoomed field of view for the held sight (6.3): iron and dot use
/// `lerp(1, 1.25, ads_t)`; a scope uses 4.0 or 6.0 applied from
/// `ads_t = 0.8` to 1.0.
pub fn zoom_fov_deg(f_deg: f64, sight: Sight, ads_t: f64) -> f64 {
    match sight {
        Sight::Iron | Sight::Dot => crate::lens::iron_dot_zoom_f(f_deg, ads_t, IRON_DOT_MULTIPLIER),
        Sight::Scope4 => crate::lens::scope_zoom_f(f_deg, ads_t, SCOPE_4X, SCOPE_ADS_START),
        Sight::Scope6 => crate::lens::scope_zoom_f(f_deg, ads_t, SCOPE_6X, SCOPE_ADS_START),
    }
}

/// The scope mask strength in the lens pass (6.3: drawn from
/// `ads_t = 0.9`): 0 below, ramping to 1 by `ads_t = 1.0`.
pub fn scope_mask(ads_t: f32) -> f32 {
    ((ads_t - SCOPE_MASK_ADS_START) / (1.0 - SCOPE_MASK_ADS_START)).clamp(0.0, 1.0)
}

/// The cosmetic kick of one shot (7.4): 14 mm back, returning in 0.09 s,
/// multiplied by 0.35 while aiming. `t` is the seconds since the shot.
pub fn kick_offset_m(ads_t: f32, t: f32) -> f32 {
    let mult = if ads_t >= 1.0 {
        AIM_MOTION_MULTIPLIER
    } else {
        1.0
    };
    let decay = (1.0 - t / KICK_RETURN_S).clamp(0.0, 1.0);
    KICK_BACK_M * mult * decay
}

/// The angle between the impact point of a shot at 25 m and the centre
/// of the sight picture, degrees.
///
/// In the aiming pose the sight socket sits on the camera axis (7.4) and
/// the weapon pivot is at the camera (4.6). The shot leaves the muzzle —
/// [`MUZZLE_BELOW_PIVOT_M`] below the camera axis — pitched by the zero
/// angle (5.4), so it crosses the line of sight at 25 m. The impact
/// offset from the sight centre is the launch-line offset plus the drop
/// [`ufg_sim::shot::height_at`] gives at the zero angle; the angle is
/// that offset seen from 25 m.
pub fn impact_angle_at_25m(w: &Weapon) -> f64 {
    let zero = ufg_sim::shot::zero_angle(w) as f64;
    let drop = ufg_sim::shot::height_at(w, zero, 25.0);
    let offset = (drop - f64::from(MUZZLE_BELOW_PIVOT_M)).abs();
    offset.atan2(25.0).to_degrees()
}
