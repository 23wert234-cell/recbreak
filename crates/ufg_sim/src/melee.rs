//! SPEC.md 5.9 — melee. Task WPN-07.
//!
//! A sphere cast of 0.15 m from the camera position along the view
//! direction, against `World`, `Door` and the hitboxes, range 1.6 m.
//! The first hit counts; zones do not matter. Damage 55 with a firearm,
//! 100 with the knife; from behind (within 60° of the target's back)
//! 100 with both.
//!
//! Lag compensation (3.5): the caller passes the hitboxes at the
//! delay-compensated time `N − delay` and excludes the shooter's own
//! body and dead bodies, as for projectiles.
//!
//! 1.10: the function is pure in its arguments.
#![forbid(unsafe_code)]

use ufg_core::data::Capsule;

use crate::movement::{World, cast_sphere};
use crate::projectile::hit_capsules;

/// The melee range, metres (5.9).
pub const MELEE_RANGE_M: f32 = 1.6;
/// The sphere radius of the cast, metres (5.9).
pub const MELEE_SPHERE_RADIUS_M: f32 = 0.15;
/// Damage with a firearm (5.9).
pub const MELEE_DAMAGE: f32 = 55.0;
/// Damage with the knife, and from behind with both (5.9).
pub const KNIFE_DAMAGE: f32 = 100.0;
/// The back window: within this many degrees of the target's back.
pub const BACK_WINDOW_DEG: f64 = 60.0;

/// One target body (5.9): its hitboxes at the delay-compensated time
/// (3.5), its facing and its position. The shooter's own body and dead
/// bodies are excluded by the caller.
#[derive(Clone, Copy)]
pub struct MeleeBody<'a> {
    pub slot: u32,
    /// Capsules in body space (X right, Y up, Z back at yaw 0).
    pub capsules: &'a [Capsule],
    /// Degrees (1.12): 0 north, clockwise from above.
    pub yaw_deg: f32,
    /// The body origin on the ground.
    pub pos: [f32; 3],
}

/// What a melee attack hit (5.9): the body and its damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeleeHit {
    pub slot: u32,
    pub damage: f32,
    /// True when the attack came from behind (5.9).
    pub back: bool,
}

fn to6(v: [f32; 3]) -> [f64; 3] {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

fn to3(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn norm(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

/// One melee attack (5.9): the sphere cast against `World`, `Door` and
/// the hitboxes, range 1.6 m; the first hit counts. The damage is 55
/// with a firearm and 100 with the knife; from behind, 100 with both.
pub fn melee_attack(
    world: &World,
    camera: [f32; 3],
    view_dir: [f32; 3],
    bodies: &[MeleeBody<'_>],
    knife: bool,
) -> Option<MeleeHit> {
    let dir = scale(to6(view_dir), 1.0 / norm(to6(view_dir)));
    let delta = to3(scale(dir, f64::from(MELEE_RANGE_M)));
    let origin = to6(camera);
    let end = add(origin, scale(dir, f64::from(MELEE_RANGE_M)));

    // World and doors in the present (3.5 step 4).
    let world_dist = cast_sphere(world, camera, delta, MELEE_SPHERE_RADIUS_M)
        .map(|h| f64::from(h.fraction) * f64::from(MELEE_RANGE_M));

    // Hitboxes at the delay-compensated time (3.5 step 3). A sphere of
    // radius r against a capsule of radius R touches exactly when its
    // centre line comes within R + r of the capsule axis, so the
    // capsules are widened by the sphere radius. The capsules are in
    // body space (X right, Y up, Z back at yaw 0) and are rotated and
    // moved into world space (1.12).
    let mut body_hit: Option<(f64, &MeleeBody<'_>)> = None;
    for b in bodies {
        let a_rad = f64::from(b.yaw_deg).to_radians();
        let (cos, sin) = (a_rad.cos(), a_rad.sin());
        let wide: Vec<Capsule> = b
            .capsules
            .iter()
            .map(|c| Capsule {
                name: c.name.clone(),
                a: to_world(b.pos, cos, sin, [c.a[0], c.a[1], c.a[2]]).to_vec(),
                b: to_world(b.pos, cos, sin, [c.b[0], c.b[1], c.b[2]]).to_vec(),
                radius: c.radius + f64::from(MELEE_SPHERE_RADIUS_M),
            })
            .collect();
        if let Some((_, t)) = hit_capsules(origin, end, &wide) {
            let dist = t * f64::from(MELEE_RANGE_M);
            if body_hit.is_none_or(|(bt, _)| dist < bt) {
                body_hit = Some((dist, b));
            }
        }
    }

    // The first hit counts (5.9).
    match (world_dist, body_hit) {
        (_, Some((bd, b))) if world_dist.is_none_or(|wd| bd < wd) => {
            let back = is_behind(camera, b);
            let damage = if back || knife {
                KNIFE_DAMAGE
            } else {
                MELEE_DAMAGE
            };
            Some(MeleeHit {
                slot: b.slot,
                damage,
                back,
            })
        }
        _ => None,
    }
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// A body-space point in world space: `pos + right·x + up·y − forward·z`
/// (1.12: right = (cos yaw, 0, sin yaw), forward = (sin yaw, 0, −cos yaw)).
fn to_world(pos: [f32; 3], cos: f64, sin: f64, local: [f64; 3]) -> [f64; 3] {
    let p = to6(pos);
    [
        p[0] + cos * local[0] - sin * local[2],
        p[1] + local[1],
        p[2] + sin * local[0] + cos * local[2],
    ]
}

/// True when the camera is within 60° of the target's back (5.9): the
/// back direction is −forward(yaw) (1.12).
fn is_behind(camera: [f32; 3], b: &MeleeBody<'_>) -> bool {
    let a = f64::from(b.yaw_deg).to_radians();
    let back = [-a.sin(), 0.0, a.cos()]; // −forward
    let to_camera = sub(to6(camera), to6(b.pos));
    let n = norm(to_camera);
    if n <= 1e-9 {
        return false;
    }
    dot(scale(to_camera, 1.0 / n), back) >= (BACK_WINDOW_DEG.to_radians()).cos()
}
