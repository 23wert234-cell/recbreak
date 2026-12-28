//! SPEC.md 4.1–4.4 — the player body, `step_move` without a vault and
//! `step_lean`.
//!
//! 4.1: "Player rigid body: None. Movement uses shape casts only." Every
//! contact with the world is a parry shape cast against the map solids;
//! the capsule never becomes a rigid body. Vault is PLR-05 (section 4.5);
//! while no vault is active the step order of 4.3 runs from step 2.
//!
//! 1.10: `step_move` is a pure function of `(state, input, cfg, world)`.
#![forbid(unsafe_code)]

use avian3d::parry::math::{Pose, Vector};
use avian3d::parry::query::{ShapeCastOptions, cast_shapes, intersection_test};
use avian3d::parry::shape::{Ball, Capsule, ConvexPolyhedron, Cuboid, Shape as ParryShape};
use ufg_core::data::{Layout, Player};
use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::math::{DEG_TO_RAD, cos, sin};
use ufg_core::quant::{quantise_pos, quantise_vel};
use ufg_core::tick::TICK_HZ;
use ufg_map::geometry::Geometry;
use ufg_map::mapbin::{Axis, DoorBin, Shape};

use crate::doors::LEAF_THICK_M;

/// Seconds per tick (1.12: 64 ticks per second).
const DT: f32 = 1.0 / TICK_HZ as f32;

/// One tick's worth of stance change, as a fraction of the 0.30 s stand ↔
/// crouch time (4.2).
fn stance_step(cfg: &Player) -> f32 {
    DT / cfg.movement.stance_time as f32
}

/// `lerp(a, b, t)`.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn vec(a: [f32; 3]) -> Vector {
    Vector::new(a[0], a[1], a[2])
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// A parry shape with its axis-aligned bound for the prefilter.
enum Geo {
    Cuboid(Cuboid),
    Hull(ConvexPolyhedron),
}

impl Geo {
    fn parry(&self) -> &dyn ParryShape {
        match self {
            Geo::Cuboid(c) => c,
            Geo::Hull(h) => h,
        }
    }
}

/// One world collider: a parry shape at a fixed pose plus its bound.
struct Collider {
    geo: Geo,
    pose: Pose,
    min: [f32; 3],
    max: [f32; 3],
}

fn box_collider(min: [f32; 3], max: [f32; 3]) -> Collider {
    let center = scale(add(min, max), 0.5);
    let half = scale(sub(max, min), 0.5);
    Collider {
        geo: Geo::Cuboid(Cuboid::new(vec(half))),
        pose: Pose::from_translation(vec(center)),
        min,
        max,
    }
}

/// Wedge points (4.3 slope): the bottom rectangle at `min.y` plus one top
/// edge at `max.y` on the high side (1.12: north is −Z, east is +X).
fn wedge_points(min: [f32; 3], max: [f32; 3], high: ufg_map::mapbin::Side) -> Vec<[f32; 3]> {
    let y0 = min[1];
    let y1 = max[1];
    let mut points = vec![
        [min[0], y0, min[2]],
        [max[0], y0, min[2]],
        [min[0], y0, max[2]],
        [max[0], y0, max[2]],
    ];
    match high {
        ufg_map::mapbin::Side::North => points.extend([[min[0], y1, min[2]], [max[0], y1, min[2]]]),
        ufg_map::mapbin::Side::South => points.extend([[min[0], y1, max[2]], [max[0], y1, max[2]]]),
        ufg_map::mapbin::Side::East => points.extend([[max[0], y1, min[2]], [max[0], y1, max[2]]]),
        ufg_map::mapbin::Side::West => points.extend([[min[0], y1, min[2]], [min[0], y1, max[2]]]),
    }
    points
}

/// The world query of 4.1–4.3: every map solid plus every closed door
/// leaf, with an axis-aligned bound for the prefilter.
pub struct World {
    colliders: Vec<Collider>,
    rooms: Vec<[[f32; 3]; 2]>,
    lowest_floor_y: f32,
}

impl World {
    /// Builds the world from a layout and its geometry (2.4 solids, 12.1
    /// door leaves).
    pub fn new(layout: &Layout, geom: &Geometry) -> World {
        let mut colliders: Vec<Collider> = Vec::new();
        for solid in &geom.solids {
            match &solid.shape {
                Shape::Box { min, max } => colliders.push(box_collider(*min, *max)),
                Shape::Wedge { min, max, high } => {
                    let points = wedge_points(*min, *max, *high);
                    let hull_points: Vec<Vector> = points.iter().map(|p| vec(*p)).collect();
                    if let Some(hull) = ConvexPolyhedron::from_convex_hull(&hull_points) {
                        colliders.push(Collider {
                            geo: Geo::Hull(hull),
                            pose: Pose::from_translation(Vector::ZERO),
                            min: *min,
                            max: *max,
                        });
                    }
                }
                Shape::Hull { points } => {
                    let hull_points: Vec<Vector> = points.iter().map(|p| vec(*p)).collect();
                    if let Some(hull) = ConvexPolyhedron::from_convex_hull(&hull_points) {
                        let mut min = [f32::MAX; 3];
                        let mut max = [f32::MIN; 3];
                        for p in points {
                            for i in 0..3 {
                                min[i] = min[i].min(p[i]);
                                max[i] = max[i].max(p[i]);
                            }
                        }
                        colliders.push(Collider {
                            geo: Geo::Hull(hull),
                            pose: Pose::from_translation(Vector::ZERO),
                            min,
                            max,
                        });
                    }
                }
            }
        }
        for door in &geom.doors {
            if door.leaf {
                colliders.push(leaf_collider(door));
            }
        }

        let mut rooms = Vec::new();
        let mut lowest = f32::MAX;
        for room in &layout.rooms {
            let min = [room.x[0] as f32, room.y[0] as f32, room.z[0] as f32];
            let max = [room.x[1] as f32, room.y[1] as f32, room.z[1] as f32];
            lowest = lowest.min(min[1]);
            rooms.push([min, max]);
        }

        World {
            colliders,
            rooms,
            lowest_floor_y: lowest,
        }
    }

    /// The room boxes, `[min, max]` in metres (4.9 "never leaves all
    /// rooms").
    pub fn rooms(&self) -> &[[[f32; 3]; 2]] {
        &self.rooms
    }

    /// The lowest floor of the map (4.9 "y never falls below the lowest
    /// floor").
    pub fn lowest_floor_y(&self) -> f32 {
        self.lowest_floor_y
    }

    /// True when the capsule at `pos` with `height`/`radius` intersects no
    /// collider. Used by the stance step (4.3 step 2: standing up requires
    /// a clear shape cast to full height).
    pub fn capsule_clear(&self, pos: [f32; 3], height: f32, radius: f32) -> bool {
        let cap = capsule_shape(height, radius);
        let pose = Pose::from_translation(vec(pos));
        for c in &self.colliders {
            if !aabb_overlaps(pos, height, radius, Vector::ZERO, 0.0, c) {
                continue;
            }
            let ok = intersection_test(&pose, &cap, &c.pose, c.geo.parry())
                .map(|hit| !hit.intersecting)
                .unwrap_or(true);
            if !ok {
                return false;
            }
        }
        true
    }

    /// True when the capsule overlaps any collider by more than `depth`
    /// metres. The eroded capsule (same segment endpoints, radius minus
    /// `depth`) intersects the solid exactly when the overlap exceeds
    /// `depth` (4.9 "No clipping").
    pub fn capsule_overlap_exceeds(
        &self,
        pos: [f32; 3],
        height: f32,
        radius: f32,
        depth: f32,
    ) -> bool {
        let cap = capsule_shape(height, radius - depth);
        let pose = Pose::from_translation(vec(pos));
        for c in &self.colliders {
            if !aabb_overlaps(pos, height, radius, Vector::ZERO, 0.0, c) {
                continue;
            }
            let hit = intersection_test(&pose, &cap, &c.pose, c.geo.parry())
                .map(|h| h.intersecting)
                .unwrap_or(false);
            if hit {
                return true;
            }
        }
        false
    }

    /// True when a sphere of `radius` at `pos` intersects any collider
    /// (4.9 Lean: "a sphere of 0.13 m at the camera position overlaps no
    /// World or Door solid").
    pub fn sphere_overlaps(&self, pos: [f32; 3], radius: f32) -> bool {
        let ball = Ball::new(radius);
        let pose = Pose::from_translation(vec(pos));
        for c in &self.colliders {
            if !aabb_overlaps(pos, 0.0, radius, Vector::ZERO, 0.0, c) {
                continue;
            }
            let hit = intersection_test(&pose, &ball, &c.pose, c.geo.parry())
                .map(|h| h.intersecting)
                .unwrap_or(false);
            if hit {
                return true;
            }
        }
        false
    }
}

/// The closed leaf of a door as a box collider (12.1 "Door leaf",
/// thickness across the wall plane).
fn leaf_collider(door: &DoorBin) -> Collider {
    let t = LEAF_THICK_M / 2.0;
    let h = door.hinge;
    let (min, max) = match door.axis {
        Axis::Z => (
            [h[0], h[2], h[1] - t],
            [h[0] + door.width, h[2] + door.height, h[1] + t],
        ),
        Axis::X => (
            [h[0] - t, h[2], h[1]],
            [h[0] + t, h[2] + door.height, h[1] + door.width],
        ),
    };
    box_collider(min, max)
}

/// The vertical capsule of 4.1 at `pos` (bottom centre), local segment
/// `(0, r, 0)`–`(0, h − r, 0)`, radius `r`.
fn capsule_shape(height: f32, radius: f32) -> Capsule {
    Capsule::new(
        vec([0.0, radius, 0.0]),
        vec([0.0, height - radius, 0.0]),
        radius,
    )
}

fn capsule_aabb(pos: [f32; 3], height: f32, radius: f32) -> ([f32; 3], [f32; 3]) {
    (
        [pos[0] - radius, pos[1], pos[2] - radius],
        [pos[0] + radius, pos[1] + height, pos[2] + radius],
    )
}

fn aabb_overlaps(
    pos: [f32; 3],
    height: f32,
    radius: f32,
    delta: Vector,
    target: f32,
    c: &Collider,
) -> bool {
    let (min0, max0) = capsule_aabb(pos, height, radius);
    let d = [delta.x, delta.y, delta.z];
    let min1 = add(min0, d);
    let max1 = add(max0, d);
    let min = sub(
        [
            min0[0].min(min1[0]),
            min0[1].min(min1[1]),
            min0[2].min(min1[2]),
        ],
        [target; 3],
    );
    let max = add(
        [
            max0[0].max(max1[0]),
            max0[1].max(max1[1]),
            max0[2].max(max1[2]),
        ],
        [target; 3],
    );
    min[0] <= c.max[0]
        && max[0] >= c.min[0]
        && min[1] <= c.max[1]
        && max[1] >= c.min[1]
        && min[2] <= c.max[2]
        && max[2] >= c.min[2]
}

/// One shape-cast hit: the fraction of `delta` at impact and the world
/// surface normal at it.
#[derive(Clone, Copy)]
struct Hit {
    toi: f32,
    normal: [f32; 3],
}

/// One capsule shape cast: from `pos` along `delta`, stopping at
/// `target` distance. Hits with a normal below `min_normal_y` are
/// ignored; with `skip_parallel`, time-zero hits the velocity does not
/// approach are ignored (contacts the capsule already slides along).
struct Cast {
    pos: [f32; 3],
    height: f32,
    radius: f32,
    delta: [f32; 3],
    target: f32,
    min_normal_y: f32,
    skip_parallel: bool,
}

/// The nearest hit of `cast`, over every collider.
fn cast_nearest(world: &World, cast: &Cast) -> Option<Hit> {
    let vel = vec(cast.delta);
    let cap = capsule_shape(cast.height, cast.radius);
    let pose = Pose::from_translation(vec(cast.pos));
    let options = ShapeCastOptions {
        max_time_of_impact: 1.0,
        target_distance: cast.target,
        stop_at_penetration: true,
        compute_impact_geometry_on_penetration: true,
    };
    let mut best: Option<Hit> = None;
    for c in &world.colliders {
        if !aabb_overlaps(cast.pos, cast.height, cast.radius, vel, cast.target, c) {
            continue;
        }
        let hit = cast_shapes(
            &pose,
            vel,
            &cap,
            &c.pose,
            Vector::ZERO,
            c.geo.parry(),
            options,
        );
        if let Some(h) = hit.unwrap_or_default() {
            let normal = [h.normal2.x, h.normal2.y, h.normal2.z];
            if normal[1] < cast.min_normal_y {
                continue;
            }
            if cast.skip_parallel && h.time_of_impact <= 1e-6 && dot(cast.delta, normal) >= -1e-4 {
                continue;
            }
            let candidate = Hit {
                toi: h.time_of_impact,
                normal,
            };
            let better = match best {
                None => true,
                Some(b) => candidate.toi < b.toi,
            };
            if better {
                best = Some(candidate);
            }
        }
    }
    best
}

/// 4.3 step 8: `move_and_slide` with skin width and at most
/// `move_iterations` iterations. While grounded, hit normals steeper than
/// the walkable slope are made horizontal (`y = 0`, normalised) before
/// sliding. Returns the new position, the new velocity and whether a steep
/// surface blocked the move (4.3 step 9).
fn move_and_slide(
    world: &World,
    pos: [f32; 3],
    vel: [f32; 3],
    height: f32,
    radius: f32,
    grounded: bool,
    cfg: &Player,
) -> Slide {
    let cos_steep = cos(cfg.movement.max_walkable_slope_deg as f32 * DEG_TO_RAD);
    let skin = cfg.movement.skin_width as f32;
    let mut pos = pos;
    let mut vel = vel;
    let mut slide = Slide {
        pos,
        vel,
        blocked_steep: false,
        unobstructed: false,
        steep_normal: [0.0; 3],
    };
    for _ in 0..cfg.movement.move_iterations {
        if dot(vel, vel) < 1e-12 {
            break;
        }
        match cast_nearest(
            world,
            &Cast {
                pos,
                height,
                radius,
                delta: scale(vel, DT),
                target: skin,
                // Never filter hits by normal direction in the slide: a
                // wall contact can carry a tiny negative-y numerical noise
                // that would otherwise drop the hit and let the capsule
                // move freely into the wall.
                min_normal_y: -1.0,
                skip_parallel: true,
            },
        ) {
            None => {
                pos = add(pos, scale(vel, DT));
                slide.unobstructed = true;
                break;
            }
            Some(hit) => {
                pos = add(pos, scale(vel, DT * hit.toi));
                let mut normal = hit.normal;
                if grounded && normal[1] < cos_steep {
                    // Steeper than the walkable slope: flatten to horizontal.
                    let flat = [normal[0], 0.0, normal[2]];
                    let len = (flat[0] * flat[0] + flat[2] * flat[2]).sqrt();
                    if len > 1e-6 {
                        normal = [flat[0] / len, 0.0, flat[2] / len];
                    }
                    slide.blocked_steep = true;
                    slide.steep_normal = hit.normal;
                }
                let into = dot(vel, normal);
                vel = sub(vel, scale(normal, into));
            }
        }
    }
    slide.pos = pos;
    slide.vel = vel;
    slide
}

/// The result of one `move_and_slide`: the final position and velocity,
/// whether the move was blocked by a surface steeper than the walkable
/// slope (with that surface's outward normal), and whether the move
/// completed without any contact.
struct Slide {
    pos: [f32; 3],
    vel: [f32; 3],
    blocked_steep: bool,
    unobstructed: bool,
    steep_normal: [f32; 3],
}

/// The input of one `step_move` call. The view yaw and the aim state are
/// not part of `PlayerInput` (3.2); they arrive separately.
pub struct MoveInput<'a> {
    pub input: &'a PlayerInput,
    /// View yaw in degrees, 1.12: 0 = north (−Z), 90 = east (+X).
    pub view_yaw_deg: f32,
    /// Aim progress 0..1 (4.2 aiming factor `lerp(1, 0.60, ads_t)`).
    pub ads_t: f32,
    /// Carried weapon mass in kg (4.2 weapon mass factor).
    pub weapon_mass_kg: f32,
}

/// The simulated player body (4.1). `pos` is the bottom centre of the
/// capsule; the quantised copies are the netcode form (1.12).
#[derive(Clone, PartialEq, Debug)]
pub struct MotorState {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub grounded: bool,
    pub ground_normal: [f32; 3],
    /// 0 standing, 1 crouched (4.3 step 2).
    pub stance_t: f32,
    /// 4.4: −1 (left) to +1 (right), already wall-limited.
    pub lean: f32,
    pub sprinting: bool,
    pub sprint_released: bool,
    pub sprint_end_tick: u32,
    pub stamina: f32,
    pub last_exertion_tick: u32,
    pub fall_top_y: f32,
    pub fall_damage: f32,
    pub prev_buttons: Buttons,
    pub tick: u32,
    pub quantised_pos: [i32; 3],
    pub quantised_vel: [i16; 3],
}

impl MotorState {
    /// At rest at `start` with `stamina` stamina (4.9: "starting at rest
    /// with 100 stamina").
    pub fn new(start: [f32; 3], stamina: f32) -> Self {
        let quantised_pos = quantise_pos(start);
        let quantised_vel = quantise_vel([0.0; 3]);
        MotorState {
            pos: start,
            vel: [0.0; 3],
            grounded: false,
            ground_normal: [0.0, 1.0, 0.0],
            stance_t: 0.0,
            lean: 0.0,
            sprinting: false,
            sprint_released: true,
            sprint_end_tick: 0,
            stamina,
            last_exertion_tick: 0,
            fall_top_y: start[1],
            fall_damage: 0.0,
            prev_buttons: Buttons::default(),
            tick: 0,
            quantised_pos,
            quantised_vel,
        }
    }
}

/// The capsule height at `stance_t` (4.3 step 2: `lerp(1.80, 1.20, stance_t)`).
pub fn capsule_height(cfg: &Player, stance_t: f32) -> f32 {
    lerp(
        cfg.body.height_stand as f32,
        cfg.body.height_crouch as f32,
        stance_t,
    )
}

/// SPEC.md 4.3 — one tick of `step_move` without a vault. Pure: the new
/// state depends only on the arguments.
pub fn step_move(state: &MotorState, input: &MoveInput, cfg: &Player, world: &World) -> MotorState {
    let buttons = input.input.buttons;
    let dt = DT;
    let radius = cfg.body.capsule_radius as f32;
    let height_stand = cfg.body.height_stand as f32;
    let mut s = state.clone();

    // 4.3 step 1: vault (4.5) — PLR-05. No vault exists yet, so the step
    // order runs from step 2.

    // 4.3 step 2: stance. Move `stance_t` towards 1 (crouched) or 0 by
    // `dt / 0.30`; standing up requires a clear full-height cast,
    // otherwise the player stays crouched.
    let stance_delta = stance_step(cfg);
    let crouch_held = buttons.has(Buttons::CROUCH);
    if crouch_held {
        s.stance_t = (s.stance_t + stance_delta).min(1.0);
    } else if s.stance_t > 0.0 {
        // Standing up requires a clear full-height cast; otherwise the
        // player stays crouched under the obstacle (4.3 step 2).
        if world.capsule_clear(s.pos, height_stand, radius) {
            s.stance_t = (s.stance_t - stance_delta).max(0.0);
        }
    }
    let height = capsule_height(cfg, s.stance_t);

    // 4.3 step 3: ground check. Cast 0.05 m down, plus 0.20 m when
    // grounded in the previous tick; grounded if the hit normal is within
    // 46° of up and the vertical speed is at most 0.5 m/s.
    let cos_walkable = cos(cfg.movement.max_walkable_slope_deg as f32 * DEG_TO_RAD);
    let depth = cfg.movement.ground_check_depth as f32
        + if state.grounded {
            cfg.movement.ground_snap_distance as f32
        } else {
            0.0
        };
    let ground_hit = cast_nearest(
        world,
        &Cast {
            pos: s.pos,
            height,
            radius,
            delta: [0.0, -depth, 0.0],
            target: cfg.movement.skin_width as f32,
            min_normal_y: cos_walkable,
            skip_parallel: false,
        },
    );
    // "Vertical speed" is the speed along the ground normal: on a slope the
    // in-plane velocity carries a vertical component, and the ground check
    // must still ground the player (4.9 slope rows).
    let normal_speed = ground_hit.map_or(0.0, |h| dot(s.vel, h.normal).abs());
    s.grounded =
        ground_hit.is_some() && normal_speed <= cfg.movement.grounded_max_vertical_speed as f32;
    s.ground_normal = match ground_hit {
        Some(h) if s.grounded => h.normal,
        _ => [0.0, 1.0, 0.0],
    };

    // 4.3 step 4: wish direction. The first speed that is true: crouched
    // (`stance_t` ≥ 128/255), sprinting, `WALK` held, otherwise walk
    // (4.2 speed rule).
    let (mx, my) = (input.input.move_x as f32, input.input.move_y as f32);
    let raw = (mx * mx + my * my).sqrt();
    let mut wish = [0.0; 3];
    if raw > 0.0 {
        let d = [mx / raw, my / raw];
        let direction_factor = if s.sprinting {
            1.0
        } else {
            let sx = d[0] * cfg.movement.strafe_factor as f32;
            let sy = d[1]
                * if d[1] < 0.0 {
                    cfg.movement.backward_factor as f32
                } else {
                    1.0
                };
            (sx * sx + sy * sy).sqrt()
        };
        let stick = (raw / 127.0).min(1.0);
        let speed = if s.stance_t >= 0.5 {
            cfg.movement.crouch as f32
        } else if s.sprinting {
            cfg.movement.sprint as f32
        } else if buttons.has(Buttons::WALK) {
            cfg.movement.slow_walk as f32
        } else {
            cfg.movement.walk as f32
        };
        let aim = if s.sprinting {
            1.0
        } else {
            lerp(1.0, cfg.movement.aiming_factor as f32, input.ads_t)
        };
        let mass = 1.0
            - cfg.movement.weapon_mass_factor_per_kg as f32
                * (input.weapon_mass_kg - cfg.movement.weapon_mass_reference_kg as f32).max(0.0);
        let wish_speed = speed * direction_factor * stick * aim * mass;

        let yaw = input.view_yaw_deg * DEG_TO_RAD;
        let fwd = [sin(yaw), -cos(yaw)];
        let rgt = [cos(yaw), sin(yaw)];
        let wx = fwd[0] * my + rgt[0] * mx;
        let wz = fwd[1] * my + rgt[1] * mx;
        // On the ground the wish speed is the speed along the surface:
        // project the horizontal wish onto the ground plane (4.3 slopes).
        if s.grounded {
            let into = wx * s.ground_normal[0] + wz * s.ground_normal[2];
            let px = wx - s.ground_normal[0] * into;
            let pz = wz - s.ground_normal[2] * into;
            let len = (px * px + pz * pz).sqrt();
            if len > 1e-6 {
                wish = [px / len * wish_speed, 0.0, pz / len * wish_speed];
            } else {
                wish = [wx * wish_speed, 0.0, wz * wish_speed];
            }
        } else {
            wish = [wx * wish_speed, 0.0, wz * wish_speed];
        }
    }

    // 4.3 step 5: horizontal velocity moves towards the wish velocity by
    // 18·dt when speeding up, 22·dt when slowing down or no input, 2·dt in
    // air.
    let accel_rate = if s.grounded {
        cfg.movement.ground_acceleration as f32
    } else {
        cfg.movement.air_acceleration as f32
    };
    let brake_rate = if s.grounded {
        cfg.movement.ground_braking as f32
    } else {
        cfg.movement.air_acceleration as f32
    };
    for i in [0, 2] {
        let cur = s.vel[i];
        let target = wish[i];
        let rate = if target.abs() > cur.abs() {
            accel_rate
        } else {
            brake_rate
        } * dt;
        let diff = target - cur;
        s.vel[i] = if diff > rate {
            cur + rate
        } else if diff < -rate {
            cur - rate
        } else {
            target
        };
    }

    // 4.3 step 6: on ground, project the velocity onto the ground plane;
    // in air, add gravity down to the terminal fall speed.
    if s.grounded {
        let into = dot(s.vel, s.ground_normal);
        s.vel = sub(s.vel, scale(s.ground_normal, into));
    } else {
        s.vel[1] = (s.vel[1] - cfg.movement.gravity as f32 * dt)
            .max(-(cfg.movement.terminal_fall_speed as f32));
    }

    // 4.3 step 7: `JUMP` edge. A vault would start here (4.5, PLR-05);
    // else if grounded, not crouched and `stance_t = 0`, the vertical
    // speed becomes 2.9 m/s. Jumping with too little stamina is allowed;
    // the stamina goes to 0.
    let jump_edge = buttons.has(Buttons::JUMP) && !state.prev_buttons.has(Buttons::JUMP);
    let mut jumped = false;
    if jump_edge && s.grounded && s.stance_t == 0.0 {
        s.vel[1] = cfg.movement.jump_speed as f32;
        s.stamina = (s.stamina - cfg.stamina.jump_cost as f32).max(0.0);
        s.last_exertion_tick = s.tick;
        jumped = true;
    }

    // 4.3 step 8: move_and_slide.
    let start_pos = s.pos;
    let start_vel = s.vel;
    let slide = move_and_slide(world, s.pos, s.vel, height, radius, s.grounded, cfg);
    s.pos = slide.pos;
    s.vel = slide.vel;

    // 4.3 step 9: step up. When blocked by a surface steeper than 46°
    // while grounded, retry the move from 0.35 m higher and cast down;
    // accept if it ends on walkable ground and moved further horizontally.
    if slide.blocked_steep && s.grounded {
        let step_height = cfg.movement.step_height as f32;
        // Measure the obstacle top first: a point cast straight down 0.35 m
        // into the blocking surface. An obstacle taller than step_height
        // cannot be lifted onto (4.9 "Step too high" row), so the step-up
        // is not attempted at all.
        let n = slide.steep_normal;
        let probe = cast_nearest(
            world,
            &Cast {
                pos: [
                    s.pos[0] - n[0] * 0.35,
                    s.pos[1] + 2.0,
                    s.pos[2] - n[2] * 0.35,
                ],
                height: 0.01,
                radius: 0.005,
                delta: [0.0, -2.0, 0.0],
                target: cfg.movement.skin_width as f32,
                min_normal_y: cos_walkable,
                skip_parallel: false,
            },
        );
        // The + 0.02 m margin absorbs measurement noise: a resting capsule
        // bottom sits a few millimetres below the nominal floor, so a
        // 0.35 m step measures as about 0.36 m.
        let obstacle_climbable = probe.is_some_and(|hit| {
            let top_y = s.pos[1] + 2.0 - hit.toi * 2.0;
            top_y - s.pos[1] <= step_height + 0.02
        });
        if obstacle_climbable {
            let raised = [s.pos[0], s.pos[1] + step_height, s.pos[2]];
            let retry = move_and_slide(world, raised, start_vel, height, radius, s.grounded, cfg);
            let settle_depth = step_height + cfg.movement.skin_width as f32;
            let skin = cfg.movement.skin_width as f32;
            // 4.3 step 9: accept only when the retry moved further, did not
            // penetrate a solid by more than 0.02 m, and ends on walkable
            // ground (ground check at the settled position, same rule as
            // step 3).
            let accept = |settled: [f32; 3], vel: [f32; 3], free: bool| -> bool {
                let before =
                    (slide.pos[0] - start_pos[0]).powi(2) + (slide.pos[2] - start_pos[2]).powi(2);
                let after =
                    (settled[0] - start_pos[0]).powi(2) + (settled[2] - start_pos[2]).powi(2);
                let check_depth = cfg.movement.ground_check_depth as f32
                    + if s.grounded {
                        cfg.movement.ground_snap_distance as f32
                    } else {
                        0.0
                    };
                let wcast = cast_nearest(
                    world,
                    &Cast {
                        pos: settled,
                        height,
                        radius,
                        delta: [0.0, -check_depth, 0.0],
                        target: skin,
                        min_normal_y: cos_walkable,
                        skip_parallel: false,
                    },
                );
                let walkable = wcast.is_some_and(|_| {
                    vel[1].abs() <= cfg.movement.grounded_max_vertical_speed as f32
                });
                after > before
                    && free
                    && walkable
                    && !world.capsule_overlap_exceeds(settled, height, radius, 0.02)
            };
            // Candidate A: settle straight down from the retry position. Any
            // surface counts, including tilted edge contacts: while the
            // capsule straddles an obstacle edge the nearest contact is the
            // edge, whose parry normal is tilted below the walkable
            // threshold; filtering it would settle the capsule on the floor
            // in front of the obstacle and stall the climb.
            let hit = cast_nearest(
                world,
                &Cast {
                    pos: retry.pos,
                    height,
                    radius,
                    delta: [0.0, -settle_depth, 0.0],
                    target: skin,
                    min_normal_y: -1.0,
                    skip_parallel: false,
                },
            );
            let settled_a = hit.map(|hit| {
                [
                    retry.pos[0],
                    retry.pos[1] - hit.toi * settle_depth,
                    retry.pos[2],
                ]
            });
            let accept_a = settled_a.is_some_and(|p| accept(p, retry.vel, retry.unobstructed));
            if let Some(p) = settled_a.filter(|_| accept_a) {
                s.pos = p;
                s.vel = retry.vel;
                s.grounded = true;
            } else {
                // Candidate B: the capsule is still short of the obstacle
                // top (the one-tick displacement left it straddling the
                // edge). Push it along its horizontal velocity past the edge
                // and settle there, so the climb finishes in one tick.
                let vel_h = [start_vel[0], 0.0, start_vel[2]];
                let len = (vel_h[0] * vel_h[0] + vel_h[2] * vel_h[2]).sqrt();
                if len > 1e-6 {
                    let push = radius - skin;
                    let pushed = [
                        retry.pos[0] + vel_h[0] / len * push,
                        retry.pos[1],
                        retry.pos[2] + vel_h[2] / len * push,
                    ];
                    let hit = cast_nearest(
                        world,
                        &Cast {
                            pos: pushed,
                            height,
                            radius,
                            delta: [0.0, -settle_depth, 0.0],
                            target: skin,
                            min_normal_y: cos_walkable,
                            skip_parallel: false,
                        },
                    );
                    let settled =
                        hit.map(|hit| [pushed[0], pushed[1] - hit.toi * settle_depth, pushed[2]]);
                    let accept_b =
                        settled.is_some_and(|p| accept(p, retry.vel, retry.unobstructed));
                    if let Some(p) = settled.filter(|_| accept_b) {
                        s.pos = p;
                        s.vel = retry.vel;
                        s.grounded = true;
                    }
                }
            }
        }
    }

    // 4.3 step 10: ground snap. If grounded before and not jumping, cast
    // 0.20 m down and move to the ground.
    if s.grounded && !jumped {
        let snap = cfg.movement.ground_snap_distance as f32;
        if let Some(hit) = cast_nearest(
            world,
            &Cast {
                pos: s.pos,
                height,
                radius,
                delta: [0.0, -snap, 0.0],
                target: cfg.movement.skin_width as f32,
                min_normal_y: 0.0,
                skip_parallel: false,
            },
        ) {
            s.pos[1] -= hit.toi * snap;
        }
    }

    // 4.3 step 11: stamina, sprint state and fall damage.

    // Sprint stop: one of the input conditions ends, stamina is 0, or the
    // player fires, aims, reloads, throws, uses melee or crouches. The
    // weapon action is `Ready` while no weapon exists (5.1, PLR-02:
    // NOT VERIFIED until weapons land); starting a sprint cancels a
    // reload (5.3).
    let sprint_input_ok = buttons.has(Buttons::SPRINT)
        && input.input.move_y > 0
        && (input.input.move_x as f32).abs() <= input.input.move_y as f32
        && s.stance_t == 0.0
        && input.ads_t == 0.0;
    if s.sprinting {
        let stopped = !sprint_input_ok
            || s.stamina <= cfg.stamina.stop_sprinting_at as f32
            || buttons.has(Buttons::FIRE)
            || buttons.has(Buttons::ADS)
            || buttons.has(Buttons::RELOAD)
            || buttons.has(Buttons::MELEE)
            || buttons.has(Buttons::CROUCH);
        if stopped {
            s.sprinting = false;
            s.sprint_released = false;
            s.sprint_end_tick = s.tick;
        }
    } else if sprint_input_ok
        && s.grounded
        && s.stamina >= cfg.stamina.start_sprinting_min as f32
        && s.sprint_released
    {
        s.sprinting = true;
    }
    // `sprint_released` becomes true when `SPRINT` is up.
    if !buttons.has(Buttons::SPRINT) {
        s.sprint_released = true;
    }

    // Stamina: sprint costs 8 per second; recovery 12 per second starting
    // 1.5 s after the last exertion.
    if s.sprinting {
        s.stamina -= cfg.stamina.sprint_cost_per_s as f32 * dt;
        s.last_exertion_tick = s.tick;
    } else {
        let recovery_ticks = ((cfg.stamina.recovery_delay as f32) * TICK_HZ as f32).round() as u32;
        if s.tick.saturating_sub(s.last_exertion_tick) >= recovery_ticks {
            s.stamina =
                (s.stamina + cfg.stamina.recovery_per_s as f32 * dt).min(cfg.stamina.max as f32);
        }
    }

    // Fall damage: the highest position since the player left the ground
    // minus the landing position, above 3.0 m at 25 per m, rounded up.
    if s.grounded {
        if !state.grounded {
            let height_fallen = s.fall_top_y - s.pos[1];
            s.fall_damage = if height_fallen > cfg.movement.fall_damage_threshold as f32 {
                ((height_fallen - cfg.movement.fall_damage_threshold as f32)
                    * cfg.movement.fall_damage_per_m as f32)
                    .ceil()
            } else {
                0.0
            };
        }
        s.fall_top_y = s.pos[1];
    } else {
        s.fall_top_y = s.fall_top_y.max(s.pos[1]);
        s.fall_damage = 0.0;
    }

    // Quantise (1.12).
    s.quantised_pos = quantise_pos(s.pos);
    s.quantised_vel = quantise_vel(s.vel);
    s.prev_buttons = buttons;
    s.tick = state.tick + 1;
    s
}

/// 4.7 "Camera position (simulation)": body position + camera height for
/// `stance_t` + forward offset + lean offset. 4.4: at full lean the
/// offset is 0.32 m sideways and 0.06 m down, scaled by `lean`.
/// 1.12: yaw 0 = north (−Z), 90 = east (+X).
pub fn camera_position(
    pos: [f32; 3],
    stance_t: f32,
    view_yaw_deg: f32,
    lean: f32,
    cfg: &Player,
) -> [f32; 3] {
    let height = lerp(
        cfg.body.camera_height_stand as f32,
        cfg.body.camera_height_crouch as f32,
        stance_t,
    );
    let yaw = view_yaw_deg * DEG_TO_RAD;
    let forward = [sin(yaw), 0.0, -cos(yaw)];
    let right = [cos(yaw), 0.0, sin(yaw)];
    let sideways = scale(right, cfg.lean.camera_offset_sideways as f32 * lean);
    let down = [0.0, -cfg.lean.camera_offset_down as f32 * lean.abs(), 0.0];
    let front = scale(forward, cfg.body.camera_forward_offset as f32);
    add(
        add(add(pos, [0.0, height, 0.0]), front),
        add(sideways, down),
    )
}

/// 4.4 wall limit: sphere cast of `radius` from `pos` along `delta`;
/// returns the fraction of `delta` at the first true contact, or 1.0
/// when nothing is hit (the full offset is free). `target_distance` is
/// 0.0: parry reports a hit as soon as the gap is at most the target
/// distance, so any positive target would stop the cast early.
fn cast_sphere_fraction(world: &World, pos: [f32; 3], delta: [f32; 3], radius: f32) -> f32 {
    let ball = Ball::new(radius);
    let vel = vec(delta);
    let dist = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let pose = Pose::from_translation(vec(pos));
    let options = ShapeCastOptions {
        max_time_of_impact: 1.0,
        target_distance: 0.0,
        stop_at_penetration: true,
        compute_impact_geometry_on_penetration: true,
    };
    let mut best = 1.0f32;
    for c in &world.colliders {
        if !aabb_overlaps(pos, 0.0, radius, vel, dist, c) {
            continue;
        }
        if let Some(h) = cast_shapes(
            &pose,
            vel,
            &ball,
            &c.pose,
            Vector::ZERO,
            c.geo.parry(),
            options,
        )
        .unwrap_or_default()
        {
            best = best.min(h.time_of_impact);
        }
    }
    best
}

/// 4.4 Lean. `LEAN_L`/`LEAN_R`; both pressed = no lean; range −1..+1 in
/// `lean`; full lean in 0.18 s; not possible while sprinting, vaulting or
/// in air; the wall limit casts a sphere of 0.14 m from the centre camera
/// position to the leaned position and limits `lean` to the free
/// fraction. Returns the new state; `lean` is the effective (wall-limited)
/// value.
pub fn step_lean(state: &MotorState, input: &MoveInput, cfg: &Player, world: &World) -> MotorState {
    let mut s = state.clone();
    let left = input.input.buttons.has(Buttons::LEAN_L);
    let right = input.input.buttons.has(Buttons::LEAN_R);
    let mut target = if left == right {
        0.0 // both pressed or neither
    } else if right {
        1.0
    } else {
        -1.0
    };
    // Not possible while sprinting, vaulting or in air.
    let vaulting = false; // 4.5, PLR-05
    if s.sprinting || vaulting || !s.grounded {
        target = 0.0;
    }
    let step = DT / cfg.lean.full_lean_time as f32;
    s.lean += (target - s.lean).clamp(-step, step);
    s.lean = s.lean.clamp(-1.0, 1.0);
    // Wall limit: sphere cast from the centre camera position to the
    // leaned position; `lean` is limited to the free fraction.
    if s.lean != 0.0 {
        let centre = camera_position(s.pos, s.stance_t, input.view_yaw_deg, 0.0, cfg);
        let leaned = camera_position(s.pos, s.stance_t, input.view_yaw_deg, s.lean, cfg);
        let delta = sub(leaned, centre);
        s.lean *= cast_sphere_fraction(world, centre, delta, cfg.lean.wall_cast_radius as f32);
    }
    s
}
