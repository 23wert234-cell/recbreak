//! SPEC.md 5.8 — grenades: throw, bounce, frag, flash, smoke. Task WPN-06.
//!
//! The throw leaves the camera along the barrel direction; the grenade
//! is a sphere of 35 mm with its own integration at 64 Hz against
//! `World` and `Door` (restitution 0.35, tangential speed ×0.75 per
//! bounce, stops below 0.3 m/s on a surface within 46° of up). The fuse
//! runs from release: 3.5 s for `frag`, 1.5 s for `flash` and `smoke`
//! (seconds to ticks, 1.12). On the burst tick the effects of 5.8 apply:
//! frag rays to head, chest and pelvis within 8 m with the friendly fire
//! rule of 5.7, flash strength `sat(1.2 − distance/12) · facing` with a
//! duration of `4.5 s · strength`, and a smoke sphere of 4.5 m that grows
//! in 1.0 s, lasts 15 s and fades in 2.0 s.
//!
//! 1.10: every function here is pure in its arguments.
#![forbid(unsafe_code)]

use ufg_core::data::Hitboxes;

use crate::movement::{World, cast_ray, cast_sphere};

/// Grenade kinds (1.12: `frag` 0, `flash` 1, `smoke` 2).
pub const FRAG: u8 = 0;
pub const FLASH: u8 = 1;
pub const SMOKE: u8 = 2;

/// The sphere radius of 5.8, in metres.
pub const GRENADE_RADIUS_M: f32 = 0.035;
/// Gravity, m/s² (5.5, shared with the grenade integration).
pub const GRAVITY_MPS2: f64 = 9.81;
/// The throw speed without `ADS`, m/s (5.8).
pub const THROW_SPEED_MPS: f32 = 14.0;
/// The extra elevation of a normal throw, degrees (5.8).
pub const THROW_UP_DEG: f64 = 8.0;
/// The underhand throw speed with `ADS` held, m/s (5.8).
pub const ADS_SPEED_MPS: f32 = 6.0;
/// The start offset along the barrel direction, metres (5.8).
pub const START_OFFSET_M: f32 = 0.40;
/// Restitution of a bounce (5.8).
const RESTITUTION: f64 = 0.35;
/// The tangential speed kept per bounce (5.8).
const TANGENT_KEEP: f64 = 0.75;
/// Bounces in one tick, at most (5.8).
const MAX_BOUNCES: usize = 3;
/// Below this speed the grenade stops on a surface within 46° of up.
const REST_SPEED_MPS: f64 = 0.3;
/// The surface normal within this many degrees of up counts as "lying"
/// (5.8).
const REST_ANGLE_DEG: f64 = 46.0;
/// The frag fuse, seconds (5.8).
const FRAG_FUSE_S: f64 = 3.5;
/// The flash and smoke fuse, seconds (5.8).
const SHORT_FUSE_S: f64 = 1.5;
/// Frag damage up to this distance, and the distance where it is 0.
const FRAG_DAMAGE: f64 = 120.0;
const FRAG_FULL_M: f64 = 2.0;
const FRAG_ZERO_M: f64 = 8.0;
/// The frag range in metres (5.8).
const FRAG_RANGE_M: f64 = 8.0;
/// The flash range term: `sat(1.2 − distance/12)` (5.8).
const FLASH_RANGE_M: f64 = 12.0;
/// The flash duration base, seconds (5.8).
const FLASH_DURATION_S: f64 = 4.5;
/// The smoke radius, metres, and its timeline in seconds (5.8).
pub const SMOKE_RADIUS_M: f32 = 4.5;
const SMOKE_GROW_S: f64 = 1.0;
const SMOKE_LAST_S: f64 = 15.0;
const SMOKE_FADE_S: f64 = 2.0;

/// Seconds to ticks (1.12): `round(seconds · 64)`, at least 1.
fn secs_to_ticks(seconds: f64) -> u32 {
    (seconds * 64.0).round().max(1.0) as u32
}

/// The fuse of one kind in ticks (5.8).
fn fuse_ticks(kind: u8) -> u32 {
    match kind {
        FRAG => secs_to_ticks(FRAG_FUSE_S),
        _ => secs_to_ticks(SHORT_FUSE_S),
    }
}

/// A thrown grenade (5.8): position, velocity and fuse in ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Grenade {
    pub kind: u8,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub fuse_ticks: u32,
    pub elapsed: u32,
    pub alive: bool,
    /// True once the grenade lies on a surface below the rest speed.
    pub at_rest: bool,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    scale(v, 1.0 / norm(v))
}

fn to3(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn to6(v: [f32; 3]) -> [f64; 3] {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

/// The barrel direction tilted `THROW_UP_DEG` up (5.8): a rotation of
/// `dir` around the horizontal axis perpendicular to it, towards up.
fn tilt_up(dir: [f64; 3]) -> [f64; 3] {
    let up = [0.0, 1.0, 0.0];
    let axis = normalize(sub(cross(dir, up), scale(up, dot(dir, up))));
    if norm(axis) < 1e-9 {
        // Straight up or down: no tilt.
        return dir;
    }
    let a = THROW_UP_DEG.to_radians();
    let (cos, sin) = (a.cos(), a.sin());
    // Rodrigues: v·cos + (axis × v)·sin + axis·(axis·v)·(1 − cos).
    add(
        scale(dir, cos),
        add(
            scale(cross(axis, dir), sin),
            scale(axis, dot(axis, dir) * (1.0 - cos)),
        ),
    )
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The start of one throw (5.8): the camera position plus 0.40 m along
/// the barrel direction, shortened by a sphere cast from the camera
/// position in front of walls. Without `ADS` the direction is tilted
/// 8° up; with `ADS` the throw is underhand at 6 m/s.
pub fn throw_grenade(
    world: &World,
    kind: u8,
    camera: [f32; 3],
    dir: [f32; 3],
    ads: bool,
) -> Grenade {
    let dir_n = normalize(to6(dir));
    let out = if ads { dir_n } else { tilt_up(dir_n) };
    let speed = if ads { ADS_SPEED_MPS } else { THROW_SPEED_MPS };
    let start = add(to6(camera), scale(out, f64::from(START_OFFSET_M)));
    let start = match cast_sphere(
        world,
        camera,
        to3(scale(out, f64::from(START_OFFSET_M))),
        GRENADE_RADIUS_M,
    ) {
        Some(h) => add(
            to6(camera),
            scale(out, f64::from(START_OFFSET_M) * f64::from(h.fraction)),
        ),
        None => start,
    };
    Grenade {
        kind,
        pos: to3(start),
        vel: to3(scale(out, f64::from(speed))),
        fuse_ticks: fuse_ticks(kind),
        elapsed: 0,
        alive: true,
        at_rest: false,
    }
}

/// One tick of the grenade (5.8): `v.y −= 9.81·dt` at 64 Hz, then the
/// move by `v·dt` with at most 3 bounces against `World` and `Door`.
/// The fuse runs from release; on the tick the fuse expires the grenade
/// bursts and the result is returned.
pub fn step_grenade(g: &mut Grenade, world: &World) -> Option<GrenadeBurst> {
    if !g.alive {
        return None;
    }
    let dt = 1.0 / 64.0;
    if !g.at_rest {
        let mut vel = to6(g.vel);
        vel[1] -= GRAVITY_MPS2 * dt;
        let mut seg = scale(vel, dt);
        let mut pos = to6(g.pos);
        let mut bounces = 0;
        loop {
            let len = norm(seg);
            if len <= 1e-9 {
                break;
            }
            match cast_sphere(world, to3(pos), to3(seg), GRENADE_RADIUS_M) {
                Some(h) => {
                    let t = f64::from(h.fraction);
                    pos = add(pos, scale(seg, t));
                    seg = scale(seg, 1.0 - t);
                    bounces += 1;
                    let n = to6(h.normal);
                    let vn = dot(vel, n);
                    if vn < 0.0 {
                        // Restitution on the normal, TANGENT_KEEP on the
                        // tangent (5.8).
                        vel = sub(vel, scale(n, (1.0 + RESTITUTION) * vn));
                        let dn = dot(vel, n);
                        let tangent = sub(vel, scale(n, dn));
                        vel = add(scale(n, dn), scale(tangent, TANGENT_KEEP));
                        let lying = dot(n, [0.0, 1.0, 0.0]) > (REST_ANGLE_DEG.to_radians()).cos();
                        if norm(vel) < REST_SPEED_MPS && lying {
                            vel = [0.0, 0.0, 0.0];
                            g.at_rest = true;
                            break;
                        }
                    }
                    if bounces >= MAX_BOUNCES {
                        break;
                    }
                }
                None => {
                    pos = add(pos, seg);
                    break;
                }
            }
        }
        g.vel = to3(vel);
        g.pos = to3(pos);
    }
    g.elapsed += 1;
    if g.elapsed >= g.fuse_ticks {
        g.alive = false;
        Some(GrenadeBurst {
            kind: g.kind,
            // `pos` is the lowest point of the sphere (the cast stands on
            // it); the burst is at the centre. A ray from the lowest point
            // starts in the floor and hits nobody.
            pos: [g.pos[0], g.pos[1] + GRENADE_RADIUS_M, g.pos[2]],
        })
    } else {
        None
    }
}

/// The burst of one grenade at its explosion point (5.8).
#[derive(Clone, Debug, PartialEq)]
pub struct GrenadeBurst {
    pub kind: u8,
    pub pos: [f32; 3],
}

/// One body for the grenade effects (5.8): its origin on the ground,
/// its facing and its team. `living` excludes the dead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrenadeBody {
    pub slot: u32,
    pub pos: [f32; 3],
    /// Degrees (1.12): 0 north, clockwise from above.
    pub yaw_deg: f32,
    pub team: u8,
    pub living: bool,
}

/// The centre of one hitbox capsule, in body space (5.6: X right, Y up,
/// Z back at yaw 0).
fn capsule_centre(c: &ufg_core::data::Capsule) -> [f64; 3] {
    [
        (c.a[0] + c.b[0]) / 2.0,
        (c.a[1] + c.b[1]) / 2.0,
        (c.a[2] + c.b[2]) / 2.0,
    ]
}

/// A body-space point in world space: `pos + right·x + up·y − forward·z`
/// (1.12: right = (cos yaw, 0, sin yaw), forward = (sin yaw, 0, −cos yaw)).
fn to_world(pos: [f64; 3], yaw_deg: f64, local: [f64; 3]) -> [f64; 3] {
    let a = yaw_deg.to_radians();
    let (cos, sin) = (a.cos(), a.sin());
    [
        pos[0] + cos * local[0] - sin * local[2],
        pos[1] + local[1],
        pos[2] + sin * local[0] + cos * local[2],
    ]
}

/// The view direction of a body (1.12 forward vector, pitch 0).
fn view_dir(yaw_deg: f64) -> [f64; 3] {
    let a = yaw_deg.to_radians();
    [a.sin(), 0.0, -a.cos()]
}

/// One frag damage result (5.8 with 5.7): the damage of one body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FragDamage {
    pub slot: u32,
    pub damage: f32,
}

/// Frag damage (5.8): rays from the burst to head, chest and pelvis of
/// each living body within 8 m; the damage `120` up to 2 m linear to 0
/// at 8 m times the fraction of clear rays. Doors: the ray is blocked
/// by a closed leaf because a closed leaf is a collider. The friendly
/// fire rule (5.7): the thrower always takes damage, others take
/// `ff_pct` (Bomb 1.0, Team Deathmatch 0.0, Zombies 0.0).
pub fn frag_damage(
    burst: &GrenadeBurst,
    bodies: &[GrenadeBody],
    world: &World,
    hitboxes: &Hitboxes,
    thrower: u32,
    ff_pct: f64,
) -> Vec<FragDamage> {
    let origin = to6(burst.pos);
    let mut out = Vec::new();
    if burst.kind != FRAG {
        return out;
    }
    for b in bodies {
        if !b.living {
            continue;
        }
        let pos = to6(b.pos);
        let dist = norm(sub(origin, pos));
        if dist > FRAG_RANGE_M {
            continue;
        }
        let base = if dist <= FRAG_FULL_M {
            FRAG_DAMAGE
        } else {
            FRAG_DAMAGE * (FRAG_ZERO_M - dist) / (FRAG_ZERO_M - FRAG_FULL_M)
        };
        if base <= 0.0 {
            continue;
        }
        let mut clear = 0usize;
        for zone in [0usize, 2, 4] {
            let Some(capsule) = hitboxes.stand.get(zone) else {
                continue;
            };
            let target = to_world(pos, f64::from(b.yaw_deg), capsule_centre(capsule));
            let delta = sub(target, origin);
            let len = norm(delta);
            if len <= 1e-9 {
                clear += 1;
                continue;
            }
            let blocked = cast_ray(world, to3(origin), to3(delta))
                .is_some_and(|h| f64::from(h.fraction) * len < len - 1e-3);
            if !blocked {
                clear += 1;
            }
        }
        let frac = clear as f64 / 3.0;
        let ff = if b.slot == thrower { 1.0 } else { ff_pct };
        let damage = base * frac * ff;
        if damage > 0.0 {
            out.push(FragDamage {
                slot: b.slot,
                damage: damage as f32,
            });
        }
    }
    out
}

/// One flash effect (5.8): the strength and the duration in ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlashEffect {
    pub slot: u32,
    pub strength: f32,
    pub duration_ticks: u32,
}

/// Flash (5.8): every living body gets strength
/// `sat(1.2 − distance/12) · facing`, 0 without line of sight. Facing is
/// 1.0 within 60° of the view direction, 0.5 up to 100°, 0.2 beyond.
/// The duration is `4.5 s · strength` in ticks (1.12).
pub fn flash_effects(
    burst: &GrenadeBurst,
    bodies: &[GrenadeBody],
    world: &World,
) -> Vec<FlashEffect> {
    let origin = to6(burst.pos);
    let mut out = Vec::new();
    if burst.kind != FLASH {
        return out;
    }
    for b in bodies {
        if !b.living {
            continue;
        }
        let pos = to6(b.pos);
        let to_flash = sub(origin, pos);
        let dist = norm(to_flash);
        let sat = (1.2 - dist / FLASH_RANGE_M).clamp(0.0, 1.0);
        if sat <= 0.0 {
            continue;
        }
        let facing = match angle_deg(view_dir(f64::from(b.yaw_deg)), normalize(to_flash)) {
            a if a <= 60.0 => 1.0,
            a if a <= 100.0 => 0.5,
            _ => 0.2,
        };
        // Line of sight from the body's head to the flash.
        let head = hitbox_centre(b, 0);
        let los = !cast_ray(world, head, to3(sub(origin, to6(head))))
            .is_some_and(|h| f64::from(h.fraction) * dist < dist - 1e-3);
        if !los {
            continue;
        }
        let strength = sat * facing;
        if strength <= 0.0 {
            continue;
        }
        out.push(FlashEffect {
            slot: b.slot,
            strength: strength as f32,
            duration_ticks: secs_to_ticks(FLASH_DURATION_S * strength),
        });
    }
    out
}

fn angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let c = dot(a, b).clamp(-1.0, 1.0);
    c.acos().to_degrees()
}

/// The world centre of one hitbox zone of a body (1.12 zone order:
/// head 0, chest 2, pelvis 4).
fn hitbox_centre(b: &GrenadeBody, zone: usize) -> [f32; 3] {
    let hitboxes = ufg_core::data::load_all().ok();
    let local = hitboxes
        .and_then(|all| all.hitboxes.stand.get(zone).map(capsule_centre))
        .unwrap_or([0.0, 1.6, 0.0]);
    to3(to_world(to6(b.pos), f64::from(b.yaw_deg), local))
}

/// One smoke cloud (5.8): the burst point and its age in ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmokeCloud {
    pub pos: [f32; 3],
    pub age_ticks: u32,
}

/// The total life of a cloud in ticks: 15 s plus the 2 s fade (5.8).
pub fn smoke_life_ticks() -> u32 {
    secs_to_ticks(SMOKE_LAST_S + SMOKE_FADE_S)
}

/// The radius of a cloud at its age (5.8): full radius after 1.0 s of
/// growth, none before.
pub fn smoke_radius(cloud: &SmokeCloud) -> f32 {
    let s = f64::from(cloud.age_ticks) / 64.0;
    if s >= SMOKE_GROW_S {
        SMOKE_RADIUS_M
    } else {
        (SMOKE_RADIUS_M as f64 * s / SMOKE_GROW_S) as f32
    }
}

/// One tick of every cloud: the age grows, expired clouds are removed
/// (5.8).
pub fn step_smoke(clouds: &mut Vec<SmokeCloud>) {
    let life = smoke_life_ticks();
    clouds.retain_mut(|c| {
        c.age_ticks += 1;
        c.age_ticks < life
    });
}

/// Whether a smoke cloud blocks the line from `a` to `b` for bot vision
/// (5.8): the segment passes through a living cloud's sphere. Bullets
/// pass; only vision is blocked.
pub fn smoke_blocks(a: [f32; 3], b: [f32; 3], clouds: &[SmokeCloud]) -> bool {
    let pa = to6(a);
    let pb = to6(b);
    let seg = sub(pb, pa);
    let len2 = dot(seg, seg);
    for c in clouds {
        if smoke_radius(c) <= 0.0 {
            continue;
        }
        let to_c = sub(to6(c.pos), pa);
        let t = if len2 <= 1e-12 {
            0.0
        } else {
            dot(to_c, seg) / len2
        };
        let t = t.clamp(0.0, 1.0);
        let closest = norm(sub(to_c, scale(seg, t)));
        if closest < f64::from(smoke_radius(c)) {
            return true;
        }
    }
    false
}
