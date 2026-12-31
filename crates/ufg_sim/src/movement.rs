//! SPEC.md 4.1–4.5 — the player body, `step_move` with vault and
//! `step_lean`.
//!
//! 4.1: "Player rigid body: None. Movement uses shape casts only." Every
//! contact with the world is a parry shape cast against the map solids;
//! the capsule never becomes a rigid body. Vault and climb are 4.5.
//!
//! 1.10: `step_move` is a pure function of `(state, input, cfg, world)`.
#![forbid(unsafe_code)]

use avian3d::parry::math::{Pose, Rot3, Vector};
use avian3d::parry::query::{Ray, ShapeCastOptions, cast_shapes, intersection_test};
use avian3d::parry::shape::{Ball, Capsule, ConvexPolyhedron, Cuboid, Shape as ParryShape};
use ufg_core::data::{Layout, Player};
use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::math::{DEG_TO_RAD, cos, sin};
use ufg_core::quant::{quantise_pos, quantise_vel};
use ufg_core::tick::TICK_HZ;
use ufg_map::geometry::Geometry;
use ufg_map::mapbin::{Axis, DoorBin, Layer, MapBin, Shape, Solid};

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

fn vecf(a: [f64; 3]) -> Vector {
    Vector::new(a[0] as f32, a[1] as f32, a[2] as f32)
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

/// Which colliders a cast sees (4.5: detection casts test only layer
/// `World`; the sphere check tests `World` and `Door`; the movement
/// casts and the landing check test everything).
#[derive(Clone, Copy, PartialEq)]
enum LayerFilter {
    All,
    WorldAndDoors,
    WorldOnly,
}

fn passes_filter(c: &Collider, filter: LayerFilter) -> bool {
    match filter {
        LayerFilter::All => true,
        LayerFilter::WorldAndDoors => c.door || c.layer == Layer::World,
        LayerFilter::WorldOnly => !c.door && c.layer == Layer::World,
    }
}

/// One world collider: a parry shape at a fixed pose plus its bound.
/// `surface` is the u8 of the 5.5 surface table (1.12); 255 means no value.
struct Collider {
    geo: Geo,
    pose: Pose,
    min: [f32; 3],
    max: [f32; 3],
    layer: Layer,
    door: bool,
    surface: u8,
    id: Option<String>,
}

fn box_collider(min: [f32; 3], max: [f32; 3]) -> Collider {
    let center = scale(add(min, max), 0.5);
    let half = scale(sub(max, min), 0.5);
    Collider {
        geo: Geo::Cuboid(Cuboid::new(vec(half))),
        pose: Pose::from_translation(vec(center)),
        min,
        max,
        layer: Layer::World,
        door: false,
        surface: 255,
        id: None,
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
    /// door leaves). Extra solids keep their layout id (4.5 item 1:
    /// the box cast hit gives the `vault_id`), recovered by bounds.
    pub fn new(layout: &Layout, geom: &Geometry) -> World {
        type Bounds = ([f32; 3], [f32; 3]);
        let extra_ids: Vec<(Bounds, String)> = layout
            .solids
            .iter()
            .map(|s| {
                (
                    (
                        [s.x[0] as f32, s.y[0] as f32, s.z[0] as f32],
                        [s.x[1] as f32, s.y[1] as f32, s.z[1] as f32],
                    ),
                    s.id.clone(),
                )
            })
            .collect();
        let id_of = |min: &[f32; 3], max: &[f32; 3]| -> Option<String> {
            extra_ids
                .iter()
                .find(|((bmin, bmax), _)| *bmin == *min && *bmax == *max)
                .map(|(_, id)| id.clone())
        };
        let mut colliders: Vec<Collider> = Vec::new();
        for solid in &geom.solids {
            if let Some(mut c) = solid_collider(solid) {
                c.id = id_of(&c.min, &c.max);
                colliders.push(c);
            }
        }
        for door in &geom.doors {
            if door.leaf {
                let mut c = leaf_collider(door);
                c.door = true;
                c.id = Some(door.id.clone());
                // 5.5: a door leaf is a wall of 40 mm wood.
                c.surface = ufg_map::surface_of("wood");
                colliders.push(c);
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

    /// Builds the world from a cooked `map.bin` (SPEC.md 1.14: the sandbox
    /// simulates `map.bin`). `door_closed` is parallel to `map.doors`: a
    /// leaf that is not closed is not a collider (12.1 "Moving leaf" is a
    /// kinematic collider only while the leaf is closed).
    pub fn from_mapbin(map: &MapBin, door_closed: &[bool]) -> World {
        let mut colliders: Vec<Collider> = Vec::new();
        for solid in &map.colliders {
            if let Some(c) = solid_collider(solid) {
                colliders.push(c);
            }
        }
        for (index, door) in map.doors.iter().enumerate() {
            let closed = door_closed.get(index).copied().unwrap_or(door.leaf);
            if door.leaf && closed {
                let mut c = leaf_collider(door);
                c.door = true;
                c.id = Some(door.id.clone());
                // 5.5: a door leaf is a wall of 40 mm wood.
                c.surface = ufg_map::surface_of("wood");
                colliders.push(c);
            }
        }
        let mut rooms = Vec::new();
        let mut lowest = f32::MAX;
        for room in &map.rooms {
            lowest = lowest.min(room.min[1]);
            rooms.push([room.min, room.max]);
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

    /// MAP-06 (12.5): adds one axis-aligned box collider with a surface
    /// and an id — the upright metal plate of a standing target, for
    /// example. The mode owns the lifecycle of these colliders.
    pub fn add_box(&mut self, min: [f32; 3], max: [f32; 3], surface: u8, id: Option<String>) {
        let mut c = box_collider(min, max);
        c.surface = surface;
        c.id = id;
        self.colliders.push(c);
    }

    /// MAP-06 (12.5): removes the collider with this id. True when one
    /// was found.
    pub fn remove_box(&mut self, id: &str) -> bool {
        let before = self.colliders.len();
        self.colliders.retain(|c| c.id.as_deref() != Some(id));
        self.colliders.len() < before
    }
}

/// One collider from one map solid (SPEC.md 2.4). The `id` stays `None`
/// here; [`World::new`] fills it from the layout.
fn solid_collider(solid: &Solid) -> Option<Collider> {
    match &solid.shape {
        Shape::Box { min, max } => {
            let mut c = box_collider(*min, *max);
            c.layer = solid.layer;
            c.surface = solid.surface;
            Some(c)
        }
        Shape::Wedge { min, max, high } => {
            let points = wedge_points(*min, *max, *high);
            let hull_points: Vec<Vector> = points.iter().map(|p| vec(*p)).collect();
            ConvexPolyhedron::from_convex_hull(&hull_points).map(|hull| Collider {
                geo: Geo::Hull(hull),
                pose: Pose::from_translation(Vector::ZERO),
                min: *min,
                max: *max,
                layer: solid.layer,
                door: false,
                surface: solid.surface,
                id: None,
            })
        }
        Shape::Hull { points } => {
            let hull_points: Vec<Vector> = points.iter().map(|p| vec(*p)).collect();
            ConvexPolyhedron::from_convex_hull(&hull_points).map(|hull| {
                let mut min = [f32::MAX; 3];
                let mut max = [f32::MIN; 3];
                for p in points {
                    for i in 0..3 {
                        min[i] = min[i].min(p[i]);
                        max[i] = max[i].max(p[i]);
                    }
                }
                Collider {
                    geo: Geo::Hull(hull),
                    pose: Pose::from_translation(Vector::ZERO),
                    min,
                    max,
                    layer: solid.layer,
                    door: false,
                    surface: solid.surface,
                    id: None,
                }
            })
        }
    }
}

/// The closed leaf of a door as a box collider (12.1 "Door leaf",
/// thickness across the wall plane).
fn leaf_collider(door: &DoorBin) -> Collider {
    let t = LEAF_THICK_M / 2.0;
    let h = door.hinge;
    let (min, max) = match door.axis {
        Axis::Z => (
            [h[0], h[1], h[2] - t],
            [h[0] + door.width, h[1] + door.height, h[2] + t],
        ),
        Axis::X => (
            [h[0] - t, h[1], h[2]],
            [h[0] + t, h[1] + door.height, h[2] + door.width],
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

/// One shape-cast hit: the fraction of `delta` at impact, the world
/// surface normal at it, and the id of the collider hit (4.5 item 1).
#[derive(Clone)]
struct Hit {
    toi: f32,
    normal: [f32; 3],
    surface: u8,
    id: Option<String>,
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
    layer_filter: LayerFilter,
}

/// The nearest hit of `cast`, over every collider the filter passes.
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
        if !passes_filter(c, cast.layer_filter) {
            continue;
        }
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
                surface: c.surface,
                id: c.id.clone(),
            };
            if best.as_ref().is_none_or(|b| candidate.toi < b.toi) {
                best = Some(candidate);
            }
        }
    }
    best
}

/// 4.5 item 1: the detection box cast — a cuboid of half extents `half`
/// at `center`, rotated by `rot_y` around the up axis, swept along
/// `delta`. Returns the nearest hit among the colliders the filter
/// passes.
fn box_cast(
    world: &World,
    center: [f32; 3],
    half: [f32; 3],
    rot_y: f32,
    delta: [f32; 3],
    filter: LayerFilter,
) -> Option<Hit> {
    let cuboid = Cuboid::new(vec(half));
    let pose = Pose::from_parts(vec(center), Rot3::from_rotation_y(rot_y));
    let vel = vec(delta);
    let dist = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let options = ShapeCastOptions {
        max_time_of_impact: 1.0,
        target_distance: 0.0,
        stop_at_penetration: true,
        compute_impact_geometry_on_penetration: true,
    };
    // World-space AABB of the rotated box, expanded by the sweep.
    let (cos_a, sin_a) = (rot_y.cos().abs(), rot_y.sin().abs());
    let ex = half[0] * cos_a + half[2] * sin_a;
    let ez = half[0] * sin_a + half[2] * cos_a;
    let min0 = [center[0] - ex, center[1] - half[1], center[2] - ez];
    let max0 = [center[0] + ex, center[1] + half[1], center[2] + ez];
    let min1 = add(min0, delta);
    let max1 = add(max0, delta);
    let mut best: Option<Hit> = None;
    for c in &world.colliders {
        if !passes_filter(c, filter) {
            continue;
        }
        if min1[0] > c.max[0]
            || max1[0] < c.min[0]
            || min1[1] > c.max[1]
            || max1[1] < c.min[1]
            || min1[2] > c.max[2]
            || max1[2] < c.min[2]
        {
            continue;
        }
        if let Some(h) = cast_shapes(
            &pose,
            vel,
            &cuboid,
            &c.pose,
            Vector::ZERO,
            c.geo.parry(),
            options,
        )
        .unwrap_or_default()
        {
            let candidate = Hit {
                toi: h.time_of_impact,
                normal: [h.normal2.x, h.normal2.y, h.normal2.z],
                id: c.id.clone(),
                surface: c.surface,
            };
            if best.as_ref().is_none_or(|b| candidate.toi < b.toi) {
                best = Some(candidate);
            }
        }
    }
    let _ = dist;
    best
}

/// 4.5 item 6: a sphere of `radius` swept from `pos` along `delta`
/// must be free against the colliders the filter passes.
fn sphere_cast_free(
    world: &World,
    pos: [f32; 3],
    delta: [f32; 3],
    radius: f32,
    filter: LayerFilter,
) -> bool {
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
    for c in &world.colliders {
        if !passes_filter(c, filter) {
            continue;
        }
        if !aabb_overlaps(pos, 0.0, radius, vel, dist, c) {
            continue;
        }
        if cast_shapes(
            &pose,
            vel,
            &ball,
            &c.pose,
            Vector::ZERO,
            c.geo.parry(),
            options,
        )
        .unwrap_or_default()
        .is_some()
        {
            return false;
        }
    }
    true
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
                layer_filter: LayerFilter::All,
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

/// 4.5: a vault or climb in progress. `start` and `target` are stored at
/// the start; the horizontal path is `lerp(start, target, t)` and the
/// height is the quadratic Bézier `start → top + arc → target`.
#[derive(Clone, PartialEq, Debug)]
pub struct VaultPath {
    pub start: [f32; 3],
    pub target: [f32; 3],
    pub top: f32,
    pub ticks: u32,
    pub exit_dir: [f32; 3],
    pub crouched: bool,
    /// 4.5 item 1: the id of the collider the detection box hit.
    pub id: Option<String>,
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
    /// 4.5: a vault or climb is in progress.
    pub vaulting: bool,
    /// 4.5: 0 at the start, 1 at the end.
    pub vault_t: f32,
    pub vault_path: Option<VaultPath>,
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
            vaulting: false,
            vault_t: 0.0,
            vault_path: None,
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

/// SPEC.md 4.3/4.5 — one tick of `step_move`. Pure: the new state
/// depends only on the arguments.
pub fn step_move(state: &MotorState, input: &MoveInput, cfg: &Player, world: &World) -> MotorState {
    let buttons = input.input.buttons;
    let dt = DT;
    let radius = cfg.body.capsule_radius as f32;
    let height_stand = cfg.body.height_stand as f32;
    let mut s = state.clone();

    // 4.3 step 1: if a vault is active, advance it (4.5) and return. No
    // collision is checked during the vault; `look` works, firing, aiming,
    // reloading and leaning do not.
    if s.vaulting
        && let Some(path) = s.vault_path.clone()
    {
        s.vault_t += 1.0 / path.ticks as f32;
        if s.vault_t >= 1.0 {
            s.vaulting = false;
            s.vault_t = 0.0;
            s.vault_path = None;
            s.pos = path.target;
            s.vel = scale(path.exit_dir, cfg.vault.exit_speed as f32);
            s.vel[1] = 0.0;
            s.grounded = true;
            s.ground_normal = [0.0, 1.0, 0.0];
            s.fall_top_y = s.pos[1];
            if path.crouched {
                s.stance_t = 1.0;
            }
        } else {
            s.pos = vault_position(&path, s.vault_t, cfg.vault.arc_point_above_top as f32);
        }
        s.quantised_pos = quantise_pos(s.pos);
        s.quantised_vel = quantise_vel(s.vel);
        s.prev_buttons = buttons;
        s.tick = state.tick + 1;
        return s;
    }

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
            layer_filter: LayerFilter::All,
        },
    );
    // "Vertical speed" is the speed along the ground normal: on a slope the
    // in-plane velocity carries a vertical component, and the ground check
    // must still ground the player (4.9 slope rows).
    let normal_speed = ground_hit
        .as_ref()
        .map_or(0.0, |h| dot(s.vel, h.normal).abs());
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

    // 4.3 step 7: `JUMP` edge. A vault is possible with `move_y > 0`
    // while grounded (4.5); else if grounded, not crouched and
    // `stance_t = 0`, the vertical speed becomes 2.9 m/s. Jumping or
    // vaulting with too little stamina is allowed; the stamina goes to 0.
    let jump_edge = buttons.has(Buttons::JUMP) && !state.prev_buttons.has(Buttons::JUMP);
    let mut jumped = false;
    if jump_edge && s.grounded && s.stance_t == 0.0 {
        let path = if input.input.move_y > 0 {
            detect_vault(&s, input, cfg, world)
        } else {
            None
        };
        if let Some(path) = path {
            // 4.5 item 7: flags set, `vault_t = 0`, stamina reduced.
            s.vaulting = true;
            s.vault_t = 0.0;
            s.vault_path = Some(path);
            s.stamina = (s.stamina - cfg.stamina.vault_cost as f32).max(0.0);
            s.last_exertion_tick = s.tick;
            // "A vault or climb resets it" (fall damage).
            s.fall_top_y = s.pos[1];
            jumped = true;
        }
        if !s.vaulting {
            s.vel[1] = cfg.movement.jump_speed as f32;
            s.stamina = (s.stamina - cfg.stamina.jump_cost as f32).max(0.0);
            s.last_exertion_tick = s.tick;
            jumped = true;
        }
    }
    if s.vaulting {
        // The vault starts at the press position; the path is followed
        // from the next tick (4.3 step 1). No movement this tick.
        s.quantised_pos = quantise_pos(s.pos);
        s.quantised_vel = quantise_vel(s.vel);
        s.prev_buttons = buttons;
        s.tick = state.tick + 1;
        return s;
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
                layer_filter: LayerFilter::All,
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
                        layer_filter: LayerFilter::All,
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
                    layer_filter: LayerFilter::All,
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
                            layer_filter: LayerFilter::All,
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
                layer_filter: LayerFilter::All,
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

/// Seconds to ticks, rounded up (1.12: `round(s · 64)` with a minimum of
/// one tick; the vault completes at the last tick inside the duration).
fn duration_ticks(seconds: f32) -> u32 {
    ((seconds * TICK_HZ as f32).ceil().max(1.0)) as u32
}

/// 4.5: the position on the vault path at `t`. Horizontal: lerp from
/// `start` to `target`; height: `(1−t)² · start + 2t(1−t) · (top + arc) +
/// t² · target`.
fn vault_position(path: &VaultPath, t: f32, arc: f32) -> [f32; 3] {
    let x = lerp(path.start[0], path.target[0], t);
    let z = lerp(path.start[2], path.target[2], t);
    let control = path.top + arc;
    let y = (1.0 - t) * (1.0 - t) * path.start[1]
        + 2.0 * t * (1.0 - t) * control
        + t * t * path.target[1];
    [x, y, z]
}

/// 4.5 detection and target. Returns `None` when neither a vault nor a
/// climb is possible. The seven items run in order; any failure ends the
/// vault.
fn detect_vault(
    state: &MotorState,
    input: &MoveInput,
    cfg: &Player,
    world: &World,
) -> Option<VaultPath> {
    let v = &cfg.vault;
    let yaw = input.view_yaw_deg * DEG_TO_RAD;
    let f = [sin(yaw), 0.0, -cos(yaw)];
    let radius = cfg.body.capsule_radius as f32;
    let height_stand = cfg.body.height_stand as f32;
    let height_crouch = cfg.body.height_crouch as f32;
    let feet = state.pos;
    let ahead = v.detection_ahead as f32;

    // Item 1: the detection box cast — 0.50 wide, 0.85 high, 0.02 deep,
    // centre 0.825 high, from the capsule axis along f, 0.85 long.
    // Only layer World is tested. The hit gives the front face distance
    // h and the vault id.
    let centre = [feet[0], feet[1] + 0.825, feet[2]];
    let hit = box_cast(
        world,
        centre,
        [0.25, 0.425, 0.01],
        std::f32::consts::PI - yaw,
        scale(f, ahead),
        LayerFilter::WorldOnly,
    )?;
    let h = hit.toi * ahead;
    if h <= 1e-4 {
        return None;
    }
    let face = add(feet, scale(f, h));

    // Item 2: the top ray. Down at h + 0.05 from height_stand to
    // detection_height_min. Starting inside a solid or hitting nothing
    // ends the vault.
    let top_cast = cast_nearest(
        world,
        &Cast {
            pos: [
                face[0] + f[0] * 0.05,
                feet[1] + height_stand,
                face[2] + f[2] * 0.05,
            ],
            height: 0.01,
            radius: 0.005,
            delta: [0.0, -(height_stand - v.detection_height_min as f32), 0.0],
            target: 0.0,
            min_normal_y: -1.0,
            skip_parallel: false,
            layer_filter: LayerFilter::WorldOnly,
        },
    )?;
    let top_y =
        feet[1] + height_stand - top_cast.toi * (height_stand - v.detection_height_min as f32);
    let obstacle_height = top_y - feet[1];
    // The range is inclusive; the tolerance absorbs float noise at the
    // 1.25 m boundary.
    if !(obstacle_height >= v.obstacle_height_min as f32 - 1e-4
        && obstacle_height <= v.obstacle_height_max as f32 + 1e-4)
    {
        return None;
    }

    // Item 3: the depth rays. Down from top + 0.05 at h + 0.05k for
    // k = 1..15; the first k that hits nothing within 0.15 gives
    // depth 0.05 · (k − 1). None does: deeper than depth_to_vault →
    // climb.
    let mut depth = f32::MAX;
    for k in 1u32..=15 {
        let miss = cast_nearest(
            world,
            &Cast {
                pos: [
                    face[0] + f[0] * (0.05 * k as f32),
                    top_y + 0.05,
                    face[2] + f[2] * (0.05 * k as f32),
                ],
                height: 0.01,
                radius: 0.005,
                delta: [0.0, -0.15, 0.0],
                target: 0.0,
                min_normal_y: -1.0,
                skip_parallel: false,
                layer_filter: LayerFilter::WorldOnly,
            },
        )
        .is_none();
        if miss {
            depth = 0.05 * (k - 1) as f32;
            break;
        }
    }
    let climbing = depth > v.depth_to_vault as f32;

    // Item 4 (vault only): the ground at the target must be at most
    // 1.5 m below the feet.
    let target = if climbing {
        [face[0] + f[0] * 0.35, top_y, face[2] + f[2] * 0.35]
    } else {
        let ground = cast_nearest(
            world,
            &Cast {
                pos: [
                    face[0] + f[0] * (depth + 0.35),
                    top_y,
                    face[2] + f[2] * (depth + 0.35),
                ],
                height: 0.01,
                radius: 0.005,
                delta: [0.0, -(top_y - feet[1] + 1.5), 0.0],
                target: 0.0,
                min_normal_y: -1.0,
                skip_parallel: false,
                layer_filter: LayerFilter::WorldOnly,
            },
        )?;
        let ground_y = top_y - ground.toi * (top_y - feet[1] + 1.5);
        if ground_y < feet[1] - 1.5 {
            return None;
        }
        [
            face[0] + f[0] * (depth + 0.35),
            ground_y,
            face[2] + f[2] * (depth + 0.35),
        ]
    };

    // Item 5: the landing check. The standing capsule raised 0.02 must
    // touch nothing; else the crouched capsule is tried and the vault
    // ends crouched with stance 1.
    let raised = [target[0], target[1] + 0.02, target[2]];
    let crouched = if world.capsule_clear(raised, height_stand, radius) {
        false
    } else if world.capsule_clear(raised, height_crouch, radius) {
        true
    } else {
        return None;
    };

    // Item 6: sphere cast of 0.20 from the camera position to the point
    // 0.90 above the obstacle top must be free against World and Door.
    let camera = camera_position(feet, state.stance_t, input.view_yaw_deg, state.lean, cfg);
    let endpoint = [target[0], top_y + 0.90, target[2]];
    if !sphere_cast_free(
        world,
        camera,
        sub(endpoint, camera),
        0.20,
        LayerFilter::WorldAndDoors,
    ) {
        return None;
    }

    // Item 7 is done by the caller: flags, `vault_t = 0`, stamina.
    let ticks = duration_ticks(if climbing {
        v.duration_climb as f32
    } else {
        v.duration_vault as f32
    });
    Some(VaultPath {
        start: feet,
        target,
        top: top_y,
        ticks,
        exit_dir: f,
        crouched,
        id: hit.id,
    })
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
    cast_sphere_fraction_filter(world, pos, delta, radius, LayerFilter::All)
}

/// 4.6: the free length of a sphere cast of `radius` from `pos` along
/// `delta`, against `World` and `Door` only. `delta` is the whole
/// weapon length; the result is the distance until the first contact,
/// or the full length when nothing blocks.
/// 5.5 step 2: a ray cast against `World` and `Door`. The nearest hit:
/// the fraction along `delta`, the normal and the collider ID.
#[derive(Debug)]
pub struct RayHit {
    pub fraction: f32,
    pub normal: [f32; 3],
    /// The u8 surface of the collider hit (5.5 table, 1.12).
    pub surface: u8,
    pub id: Option<String>,
}

pub fn cast_ray(world: &World, pos: [f32; 3], delta: [f32; 3]) -> Option<RayHit> {
    // 5.5: the hit is the surface contact; parry counts a shape cast as an
    // impact as soon as the gap is at most `target_distance`, so this must
    // stay 0 (a larger value reports the hit early by that distance).
    let cast = Cast {
        pos,
        height: 0.02,
        radius: 0.01,
        delta,
        target: 0.0,
        min_normal_y: -1e9,
        skip_parallel: false,
        layer_filter: LayerFilter::WorldAndDoors,
    };
    let hit = cast_nearest(world, &cast)?;
    Some(RayHit {
        fraction: hit.toi,
        normal: hit.normal,
        surface: hit.surface,
        id: hit.id,
    })
}

/// 5.8: a sphere of `radius` swept from `pos` along `delta` against the
/// colliders the filter passes, with `World` and `Door`. The hit is the
/// surface contact (target distance 0).
pub fn cast_sphere(world: &World, pos: [f32; 3], delta: [f32; 3], radius: f32) -> Option<RayHit> {
    let cast = Cast {
        pos,
        height: 2.0 * radius,
        radius,
        delta,
        target: 0.0,
        min_normal_y: -1e9,
        skip_parallel: false,
        layer_filter: LayerFilter::WorldAndDoors,
    };
    let hit = cast_nearest(world, &cast)?;
    Some(RayHit {
        fraction: hit.toi,
        normal: hit.normal,
        surface: hit.surface,
        id: hit.id,
    })
}

/// 5.5 step 1: one wall behind the entry of a ray. Every solid on the
/// ray within 0.6 m behind the entry that touches or overlaps the
/// previous one (gap below 1 mm) counts as part of the same wall; the
/// exit is the last back face. `solids` holds the u8 surface and the
/// thickness in mm of every solid in entry order; an overlap counts
/// once, for the solid entered first (5.5 step 2).
#[derive(Debug)]
pub struct WallHit {
    pub entry: [f32; 3],
    pub exit: [f32; 3],
    pub solids: Vec<(u8, f64)>,
    /// Entry to exit in metres; thicker than 0.6 m the projectile stops.
    pub thickness_m: f32,
}

/// The chain gap of 5.5 step 1 (1 mm), the collection window behind the
/// entry (0.6 m), and the offset that puts a cast origin just inside a
/// face.
const WALL_GAP_M: f64 = 0.001;
const WALL_WINDOW_M: f64 = 0.6;
const WALL_EPS_M: f64 = 0.001;

/// 5.5 step 1: the wall behind the hit of the ray `pos → pos + delta`,
/// against `World` and `Door`. `None` when nothing blocks the ray or the
/// back face lies beyond the cast.
pub fn cast_wall(world: &World, pos: [f32; 3], delta: [f32; 3]) -> Option<WallHit> {
    let len =
        (f64::from(delta[0]).powi(2) + f64::from(delta[1]).powi(2) + f64::from(delta[2]).powi(2))
            .sqrt();
    if len < 1e-9 {
        return None;
    }
    let dir = [
        delta[0] as f64 / len,
        delta[1] as f64 / len,
        delta[2] as f64 / len,
    ];
    let ray = Ray::new(vec(pos), vecf(dir));
    let point = |t: f64| {
        [
            pos[0] + (dir[0] * t) as f32,
            pos[1] + (dir[1] * t) as f32,
            pos[2] + (dir[2] * t) as f32,
        ]
    };
    // The nearest entry of the ray over every collider the filter passes.
    let mut best: Option<(f64, usize)> = None;
    for (i, c) in world.colliders.iter().enumerate() {
        if !passes_filter(c, LayerFilter::WorldAndDoors) {
            continue;
        }
        if let Some(t) = c.geo.parry().cast_ray(&c.pose, &ray, len as f32, false) {
            let t = f64::from(t);
            if best.is_none_or(|(b, _)| t < b) {
                best = Some((t, i));
            }
        }
    }
    let (mut t_in, mut idx) = best?;
    let first = t_in;
    let mut solids: Vec<(u8, f64)> = Vec::new();
    let mut covered: Vec<(f64, f64)> = Vec::new();
    let mut used = vec![idx];
    for _ in 0..8 {
        let c = world.colliders.get(idx)?;
        // The back face of this solid: a cast from just inside the entry.
        // With the origin inside the shape, `solid = false` returns the
        // far face (ray_aabb.rs:44, ray_support_map.rs:29).
        let inner = Ray::new(vec(point(t_in + WALL_EPS_M)), vecf(dir));
        let exit_t = c
            .geo
            .parry()
            .cast_ray(&c.pose, &inner, (len - t_in) as f32, false)?;
        let t_out = t_in + WALL_EPS_M + f64::from(exit_t);
        let uncovered = uncovered_span(t_in, t_out, &covered);
        solids.push((c.surface, uncovered.max(0.0) * 1000.0));
        covered.push((t_in, t_out));
        // The next solid: within 0.6 m behind the entry, touching or
        // overlapping this one (gap below 1 mm).
        let from = point(t_out - WALL_EPS_M);
        let next_ray = Ray::new(vec(from), vecf(dir));
        let mut next: Option<(f64, usize)> = None;
        for (i, c2) in world.colliders.iter().enumerate() {
            if used.contains(&i) || !passes_filter(c2, LayerFilter::WorldAndDoors) {
                continue;
            }
            if let Some(t) = c2.geo.parry().cast_ray(
                &c2.pose,
                &next_ray,
                (len - t_out + WALL_EPS_M) as f32,
                true,
            ) {
                let entry_abs = t_out - WALL_EPS_M + f64::from(t);
                let gap = entry_abs - t_out;
                if gap < WALL_GAP_M
                    && entry_abs <= first + WALL_WINDOW_M
                    && next.is_none_or(|(b, _)| entry_abs < b)
                {
                    next = Some((entry_abs, i));
                }
            }
        }
        match next {
            Some((entry_abs, i)) => {
                t_in = entry_abs;
                idx = i;
                used.push(i);
            }
            None => {
                return Some(WallHit {
                    entry: point(first),
                    exit: point(t_out),
                    solids,
                    thickness_m: (t_out - first) as f32,
                });
            }
        }
    }
    None
}

/// The length of `a → b` not covered by any covered interval.
fn uncovered_span(a: f64, b: f64, covered: &[(f64, f64)]) -> f64 {
    let mut rest = (b - a).max(0.0);
    for &(c0, c1) in covered {
        let lo = a.max(c0);
        let hi = b.min(c1);
        if hi > lo {
            rest -= hi - lo;
        }
    }
    rest
}

pub fn free_length_world_and_doors(
    world: &World,
    pos: [f32; 3],
    delta: [f32; 3],
    radius: f32,
) -> f32 {
    cast_sphere_fraction_filter(world, pos, delta, radius, LayerFilter::WorldAndDoors)
        * (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt()
}

fn cast_sphere_fraction_filter(
    world: &World,
    pos: [f32; 3],
    delta: [f32; 3],
    radius: f32,
    filter: LayerFilter,
) -> f32 {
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
        if !passes_filter(c, filter) {
            continue;
        }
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
    // Not possible while sprinting, vaulting or in air (4.4).
    if s.sprinting || s.vaulting || !s.grounded {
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
