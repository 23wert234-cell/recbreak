//! SPEC 5.5 — projectiles with drag, drop and sub-steps. Simulation in
//! `f32` (1.12); the drag and gravity formulas are evaluated per sub-step:
//! `v1 = v0 · exp(−k·|v0|·sub_dt)`, `v1.y −= 9.81·sub_dt`, the step goes
//! from `p` to `p + (v0 + v1)/2·sub_dt` and the new velocity is `v1`.
//!
//! World geometry and doors are tested in the present; player hitboxes
//! are tested at the delay-compensated time (3.5): the caller interpolates
//! the capsules to `N − delay` and passes them in [`BodyHitboxes`].

use ufg_core::data::{Capsule, Surface};

use crate::movement::{World, cast_ray, cast_wall};

/// Gravity, m/s² (5.5).
pub const GRAVITY: f64 = 9.81;
/// The maximum number of live projectiles; the oldest is removed first.
pub const MAX_PROJECTILES: usize = 512;

/// One live projectile (5.4 step 4: position, velocity, damage,
/// penetration, `delay`, shooter, weapon).
#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub drag_k: f64,
    pub damage: f32,
    /// Remaining penetration, in the units of 5.5 step 2 (`cost` sums
    /// mm · resistance per mm).
    pub penetration: f32,
    /// 5.5 step 3: the weapon's penetration the projectile started
    /// with; the speed factor uses it.
    pub initial_penetration: f32,
    /// 01-architecture 1.9: the projectile number of the match; the
    /// `PENETRATION` stream's entity id.
    pub net_id: u32,
    /// The lag-compensation delay in ticks (3.5), retaining any sub-tick
    /// fraction reported by the client: hitboxes are tested at `N − delay`,
    /// the world in the present.
    pub delay_ticks: f32,
    pub shooter: u32,
    pub weapon: u8,
    pub travelled: f32,
    pub penetrations: u32,
    pub alive: bool,
}

/// A body's hitbox capsules in world space, already interpolated to the
/// delay-compensated time (3.5 step 3). The shooter's own body and dead
/// bodies are excluded by the caller.
#[derive(Clone, Copy)]
pub struct BodyHitboxes<'a> {
    pub slot: u32,
    pub capsules: &'a [Capsule],
}

/// What a step hit, in order of distance (5.5 step 2).
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    /// A `World` or `Door` collider; `point` and `normal` in world space.
    World {
        point: [f32; 3],
        normal: [f32; 3],
        /// The surface index of the collider (1.12).
        surface: u8,
        id: Option<String>,
    },
    /// A player hitbox capsule.
    Hitbox {
        slot: u32,
        capsule: String,
        point: [f32; 3],
    },
}

/// 5.5: 1 to 4 equal sub-steps so that no step is longer than 8 m.
pub fn sub_step_count(speed: f32, dt: f32) -> usize {
    let n = (speed * dt / 8.0).ceil() as usize;
    n.clamp(1, 4)
}

/// The closest points of two segments. Returns the parameters `t` (on
/// `p0→p1`) and `u` (on `a→b`) of the closest pair, clamped to 0..1.
fn closest_segments(p0: [f64; 3], p1: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let d1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let d2 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let r = [p0[0] - a[0], p0[1] - a[1], p0[2] - a[2]];
    let a00 = dot(d1, d1);
    let a01 = dot(d1, d2);
    let a11 = dot(d2, d2);
    let b0 = dot(d1, r);
    let b1 = dot(d2, r);
    let denom = a00 * a11 - a01 * a01;
    let (t, u) = if denom > 1e-12 {
        ((a01 * b1 - a11 * b0) / denom, (a00 * b1 - a01 * b0) / denom)
    } else {
        // Parallel: fix t on the first segment, then project.
        let t = if a00 > 1e-12 { -b0 / a00 } else { 0.0 };
        let r2 = [r[0] + t * d1[0], r[1] + t * d1[1], r[2] + t * d1[2]];
        let u = if a11 > 1e-12 { dot(r2, d2) / a11 } else { 0.0 };
        (t, u)
    };
    (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The nearest hit of the segment `p0→p1` against one body's capsules,
/// the point of the hit on the projectile segment. Shared with the
/// melee cast (5.9), which widens the capsules by the sphere radius.
pub fn hit_capsules(p0: [f64; 3], p1: [f64; 3], capsules: &[Capsule]) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, c) in capsules.iter().enumerate() {
        let a = [c.a[0], c.a[1], c.a[2]];
        let b = [c.b[0], c.b[1], c.b[2]];
        let (t, u) = closest_segments(p0, p1, a, b);
        let pt0 = lerp3(p0, p1, t);
        let pt1 = lerp3(a, b, u);
        let d = sub3(pt0, pt1);
        if dot(d, d) <= c.radius * c.radius {
            match best {
                Some((_, bt)) if bt <= t => {}
                _ => best = Some((i, t)),
            }
        }
    }
    best
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// One tick of one projectile (5.5): 1 to 4 equal sub-steps, each at
/// most 8 m. In every sub-step the velocity gets the drag factor and
/// gravity, the step goes from `p` to `p + (v0 + v1)/2·sub_dt`, and the
/// step is cast against `World` and `Door` and tested against the
/// hitboxes, hits handled in order of distance. A world hit penetrates
/// (5.5 step 1–3) or stops the projectile. Returns the hits, in order
/// of distance. `None` for `world` skips the geometry cast and the
/// room-box check. `seed` is the match seed; `surfaces` is the 5.5
/// table in file order (1.12).
pub fn step_projectile(
    p: &mut Projectile,
    dt: f32,
    world: Option<&World>,
    bodies: &[BodyHitboxes<'_>],
    seed: u64,
    surfaces: &[Surface],
) -> Vec<Hit> {
    let mut hits = Vec::new();
    let n = sub_step_count(speed_of(p), dt);
    let sub_dt = dt as f64 / n as f64;
    for _ in 0..n {
        if !p.alive {
            break;
        }
        let v0 = [p.vel[0] as f64, p.vel[1] as f64, p.vel[2] as f64];
        let speed = norm(v0);
        let e = (-p.drag_k * speed * sub_dt).exp();
        let v1 = [v0[0] * e, v0[1] * e - GRAVITY * sub_dt, v0[2] * e];
        let mid = [
            (v0[0] + v1[0]) * 0.5 * sub_dt,
            (v0[1] + v1[1]) * 0.5 * sub_dt,
            (v0[2] + v1[2]) * 0.5 * sub_dt,
        ];
        let p0 = [p.pos[0] as f64, p.pos[1] as f64, p.pos[2] as f64];
        p.travelled += norm(mid) as f32;

        // After a hit the rest of the step continues with the new
        // direction and speed (5.5), so the sub-step is walked segment
        // by segment.
        let mut base = p0;
        let mut seg = mid;
        let mut cur_vel = v1;
        let mut stopped = false;
        let mut guard = 0;
        while guard < 8 {
            guard += 1;
            let len = norm(seg);
            if len <= 1e-9 || !p.alive {
                break;
            }
            let base3 = to3(base);
            let seg3 = to3(seg);

            // World and doors in the present (3.5 step 4).
            let mut world_hit: Option<(f64, Hit)> = None;
            if let Some(w) = world
                && let Some(h) = cast_ray(w, base3, seg3)
            {
                let point = add3(base, scale(seg, h.fraction as f64));
                world_hit = Some((
                    h.fraction as f64,
                    Hit::World {
                        point: to3(point),
                        normal: h.normal,
                        surface: h.surface,
                        id: h.id,
                    },
                ));
            }
            // Player hitboxes at the delay-compensated time (3.5 step 3).
            let end = add3(base, seg);
            let mut body_hit: Option<(f64, Hit)> = None;
            for b in bodies {
                if b.slot == p.shooter {
                    continue;
                }
                if let Some((i, t)) = hit_capsules(base, end, b.capsules) {
                    let better = match &body_hit {
                        Some((bt, _)) => t < *bt,
                        None => true,
                    };
                    if better {
                        body_hit = Some((
                            t,
                            Hit::Hitbox {
                                slot: b.slot,
                                capsule: b.capsules[i].name.clone(),
                                point: to3(lerp3(base, end, t)),
                            },
                        ));
                    }
                }
            }

            // Handle hits in order of distance (5.5 step 2).
            let mut ordered: Vec<(f64, Hit)> = Vec::new();
            if let Some(h) = world_hit {
                ordered.push(h);
            }
            if let Some(h) = body_hit {
                ordered.push(h);
            }
            ordered.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (_, h) in &ordered {
                hits.push(h.clone());
            }
            if let Some((_, Hit::World { point, .. })) = ordered.first() {
                // 5.5 step 1–2: the wall behind the hit and its cost.
                let wall = world.and_then(|w| cast_wall(w, base3, seg3));
                let cost = wall.as_ref().map(|w| {
                    w.solids.iter().fold(0.0, |acc, (s, mm)| {
                        acc + surfaces
                            .get(*s as usize)
                            .map(|f| f.resistance_per_mm * mm)
                            .unwrap_or(0.0)
                    })
                });
                let stops = match &wall {
                    None => true,
                    Some(w) => {
                        // The 1 mm tolerance covers the f32 cast noise in
                        // the measured thickness; the smallest margin in
                        // the 5.5 table is 5 units.
                        w.thickness_m > 0.6
                            || cost.is_none_or(|c| c + 1e-3 >= f64::from(p.penetration))
                    }
                };
                if !stops {
                    // 5.5 step 3: continue from the exit with the new
                    // direction and speed. The stream `PENETRATION`
                    // (purpose 3, 1.9) gives the two draws; the counter
                    // is the penetrations so far.
                    let draws = ufg_core::rng::draw_u32(seed, 3, p.net_id, p.penetrations, 2);
                    let u0 = to_unit(draws[0]);
                    let u1 = to_unit(draws[1]);
                    let last = wall
                        .as_ref()
                        .and_then(|w| w.solids.last())
                        .map(|(s, _)| *s)
                        .unwrap_or(0);
                    let dev = surfaces
                        .get(last as usize)
                        .map(|s| s.deviation_deg)
                        .unwrap_or(0.0);
                    let dir = scale(v0, 1.0 / speed);
                    let new_dir = deviate(dir, dev, u0, u1);
                    let ratio =
                        (1.0 - cost.unwrap_or(0.0) / f64::from(p.initial_penetration)).max(0.0);
                    cur_vel = scale(new_dir, speed * ratio.sqrt());
                    p.penetration = (p.penetration - cost.unwrap_or(0.0) as f32).max(0.0);
                    p.penetrations += 1;
                    let exit = to3f(wall.as_ref().map(|w| w.exit).unwrap_or(base3));
                    let moved = dot(sub3(exit, base), scale(seg, 1.0 / len));
                    // Step clear of the exit face: the sphere cast of the
                    // next segment must not touch the wall just left.
                    base = add3(exit, scale(new_dir, 0.011));
                    seg = scale(new_dir, (len - moved).max(0.0));
                    continue;
                }
                // Stopped at the wall (5.5 step 2).
                p.pos = *point;
                p.alive = false;
                p.vel = [0.0; 3];
                stopped = true;
                break;
            }
            // No hit (or a hitbox hit): the whole segment is walked.
            base = add3(base, seg);
            break;
        }
        if !stopped {
            p.vel = [cur_vel[0] as f32, cur_vel[1] as f32, cur_vel[2] as f32];
            p.pos = to3(base);
        }
    }

    // Removal (5.5 step 3 and the room-box rule).
    let speed = norm([
        f64::from(p.vel[0]),
        f64::from(p.vel[1]),
        f64::from(p.vel[2]),
    ]);
    if p.alive && (speed < 60.0 || p.travelled > 300.0) {
        p.alive = false;
    }
    if p.alive && p.penetrations > 3 {
        p.alive = false;
    }
    if world.is_some_and(|w| p.alive && !in_any_room(w, p.pos, 2.0)) {
        p.alive = false;
    }
    hits
}

/// 5.5: the maximum is 512 live projectiles; the oldest is removed
/// first. `list` is kept in spawn order.
pub fn spawn_projectile(list: &mut Vec<Projectile>, p: Projectile) {
    list.push(p);
    if list.len() > MAX_PROJECTILES {
        list.remove(0);
    }
}

fn speed_of(p: &Projectile) -> f32 {
    (f64::from(p.vel[0]).powi(2) + f64::from(p.vel[1]).powi(2) + f64::from(p.vel[2]).powi(2)).sqrt()
        as f32
}

fn norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn to3(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn to3f(v: [f32; 3]) -> [f64; 3] {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

/// 1.12: a `u32` draw as a unit value, `(x >> 8) / 2^24`.
fn to_unit(x: u32) -> f64 {
    (x >> 8) as f64 / 16777216.0
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f64; 3]) -> [f64; 3] {
    scale(v, 1.0 / norm(v))
}

/// 5.5: the direction after a wall — a random angle up to the
/// surface's deviation around the old direction: angle
/// `deviation·sqrt(u0)`, around it by `2π·u1`.
fn deviate(dir: [f64; 3], dev_deg: f64, u0: f64, u1: f64) -> [f64; 3] {
    let angle = dev_deg * u0.sqrt();
    let azimuth = std::f64::consts::TAU * u1;
    // The coordinate axis least parallel to `dir`.
    let aux = if dir[0].abs() <= dir[1].abs() && dir[0].abs() <= dir[2].abs() {
        [1.0, 0.0, 0.0]
    } else if dir[1].abs() <= dir[2].abs() {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let axis = normalize3(add3(
        scale(cross3(dir, aux), azimuth.cos()),
        scale(cross3(dir, cross3(dir, aux)), azimuth.sin()),
    ));
    // Rodrigues: the axis is perpendicular to `dir`, so `dir·axis = 0`.
    normalize3(add3(
        scale(dir, angle.cos()),
        scale(cross3(axis, dir), angle.sin()),
    ))
}

/// The room-box rule: a projectile that is outside every room box by
/// more than 2 m is removed.
fn in_any_room(world: &World, pos: [f32; 3], margin: f32) -> bool {
    world
        .rooms()
        .iter()
        .any(|room| (0..3).all(|i| pos[i] >= room[0][i] - margin && pos[i] <= room[1][i] + margin))
}
