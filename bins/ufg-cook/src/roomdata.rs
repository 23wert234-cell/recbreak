//! Room graph generation for map.bin (SPEC.md 12.1): the PVS bitsets and
//! the spawn points, both derived from a validated layout.
//!
//! PVS: conservative; doors count as open, cover is ignored. Rooms
//! connected by a chain of 1 or 2 portals are visible to each other. For
//! chains of 3 to 8 portals: 16 384 segments from random points on the
//! first portal rectangle to random points on the last one, seeded by the
//! chain hash; visible if any segment passes through every portal
//! rectangle of the chain in order.
//!
//! Spawn points: for every room with a spawn tag, candidates on a 2.0 m
//! grid inset 1.0 m from the walls (12.9). A candidate is kept when a
//! vertical cylinder of radius 0.55 m from 0.01 to 1.80 m above the floor
//! touches no solid and a circle of 0.55 m touches no slab hole of the
//! room. Yaw faces the nearest door centre in degrees, table order on a
//! tie, 0 when the room has no door.
#![forbid(unsafe_code)]

use blake3::Hasher;
use ufg_core::data::{Door, Hole, Layout};
use ufg_map::mapbin::{Shape, Solid, SpawnPoint};

/// Number of visibility segments tested per 3-8 portal chain (12.1).
const CHAIN_SEGMENTS: usize = 16_384;

/// Spawn grid spacing, wall inset and body radius (12.9).
const SPAWN_GRID_M: f64 = 2.0;
const SPAWN_INSET_M: f64 = 1.0;
/// Radius of the spawn cylinder and the slab-hole circle (12.9).
const SPAWN_RADIUS_M: f64 = 0.55;
const SPAWN_BODY_LOW_M: f64 = 0.01;
const SPAWN_BODY_HIGH_M: f64 = 1.80;

/// A tags list counts as a spawn tag when it holds a team spawn, the
/// zombies start or an FFA spawn (12.1, 12.4 "FFA and Gun Game spawns:
/// all rooms tagged ffa").
fn is_spawn_room(tags: &[String]) -> bool {
    tags.iter()
        .any(|t| t == "ffa" || t == "start" || t.starts_with("spawn"))
}

/// The PVS bitsets (12.1): room i sees room j when the bit is set.
/// Bitset layout: `chunks = (rooms + 31) / 32` u32 words per room, room i
/// uses words `[i * chunks, (i + 1) * chunks)`.
pub fn pvs(l: &Layout) -> Vec<u32> {
    let n = l.rooms.len();
    let chunks = n.div_ceil(32);
    let mut pvs = vec![0u32; n * chunks];
    for i in 0..n {
        // A room is always visible to itself.
        set(&mut pvs, chunks, i, i);
        for j in (i + 1)..n {
            if chain_visible(l, i, j) {
                set(&mut pvs, chunks, i, j);
                set(&mut pvs, chunks, j, i);
            }
        }
    }
    pvs
}

fn set(pvs: &mut [u32], chunks: usize, i: usize, j: usize) {
    pvs[i * chunks + j / 32] |= 1u32 << (j % 32);
}

/// True when the bit is set. `chunks` is the u32 words per room.
pub fn pvs_has(pvs: &[u32], chunks: usize, i: usize, j: usize) -> bool {
    pvs[i * chunks + j / 32] & (1u32 << (j % 32)) != 0
}

/// u32 words per room for a room count.
pub fn pvs_chunks(room_count: usize) -> usize {
    room_count.div_ceil(32)
}

/// Nearest-chain visibility between two rooms (12.1): every simple
/// portal chain of 1 or 2 portals makes the rooms visible; every chain
/// of 3 to 8 portals gets the segment test and any pass makes them
/// visible. Chains are tested shortest first so visible pairs resolve
/// quickly; `MAX_TESTED` bounds the work for pairs no chain reaches.
fn chain_visible(l: &Layout, i: usize, j: usize) -> bool {
    let n = l.rooms.len();
    let index_of = |id: &str| l.rooms.iter().position(|r| r.id == id);
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); n];
    for d in &l.doors {
        let (Some(a), Some(b)) = (index_of(&d.a), index_of(&d.b)) else {
            continue;
        };
        neighbours[a].push(b);
        neighbours[b].push(a);
    }
    // Breadth-first over room paths: every chain of `depth` portals is
    // examined before any chain of `depth + 1` portals. Both the frontier
    // and the number of tested chains are capped so dense maps stay fast.
    let mut current: Vec<Vec<usize>> = vec![vec![i]];
    let mut tested = 0usize;
    for depth in 1..=8 {
        let mut next: Vec<Vec<usize>> = Vec::new();
        for path in &current {
            let Some(&at) = path.last() else {
                continue;
            };
            for &nb in &neighbours[at] {
                if path.contains(&nb) {
                    continue;
                }
                let mut p = path.clone();
                p.push(nb);
                if nb == j {
                    if depth <= 2 {
                        return true; // 1 or 2 portals
                    }
                    tested += 1;
                    if tested <= MAX_TESTED && chain_segments_visible(l, &p) {
                        return true;
                    }
                } else if depth < 8 && next.len() < MAX_FRONTIER {
                    next.push(p);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        current = next;
    }
    false
}

/// Cap on the 3-8 portal chains segment-tested per room pair.
const MAX_TESTED: usize = 256;
/// Cap on the room paths kept per breadth-first depth.
const MAX_FRONTIER: usize = 300;

/// The 16 384 segment test for a chain of 3 to 8 portals (12.1).
fn chain_segments_visible(l: &Layout, path: &[usize]) -> bool {
    let index_of = |id: &str| l.rooms.iter().position(|r| r.id == id);
    // Doors on the chain, in path order.
    let mut doors: Vec<&Door> = Vec::new();
    for pair in path.windows(2) {
        if let Some(d) = l.doors.iter().find(|d| {
            (index_of(&d.a) == Some(pair[0]) && index_of(&d.b) == Some(pair[1]))
                || (index_of(&d.a) == Some(pair[1]) && index_of(&d.b) == Some(pair[0]))
        }) {
            doors.push(d);
        }
    }
    if doors.len() != path.len() - 1 {
        return false;
    }
    // Seed = chain hash.
    let mut hasher = Hasher::new();
    for d in &doors {
        hasher.update(d.id.as_bytes());
    }
    let seed = hasher.finalize();

    let Some(&last_door) = doors.last() else {
        return false;
    };
    let first = rect_of(doors[0]);
    let last = rect_of(last_door);
    let middles: Vec<Rect> = doors[1..doors.len() - 1]
        .iter()
        .map(|d| rect_of(d))
        .collect();

    // Deterministic pseudo-random stream seeded by the chain hash; the
    // counter is the loop index, so the run is reproducible.
    for counter in 0..CHAIN_SEGMENTS as u64 {
        let u = next_f64(&seed, counter);
        let v = next_f64(&seed, counter.wrapping_add(1));
        let a = point_in_rect(&first, u);
        let b = point_in_rect(&last, v);
        if passes_all(&a, &b, &middles) {
            return true;
        }
    }
    false
}

fn next_f64(seed: &blake3::Hash, counter: u64) -> f64 {
    let mut h = Hasher::new();
    h.update(seed.as_bytes());
    h.update(&counter.to_be_bytes());
    let bytes = h.finalize();
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes.as_bytes()[0..8]);
    let raw = u64::from_le_bytes(word);
    (raw as f64) / (u64::MAX as f64)
}

/// A door rectangle: the plane it lies in plus the two in-plane extents.
struct Rect {
    /// Wall coordinate: axis 0 = x plane, axis 1 = z plane.
    axis: usize,
    wall: f64,
    /// [from, to] along the other horizontal axis.
    along: [f64; 2],
    /// [from, to] in y.
    y: [f64; 2],
}

fn rect_of(d: &Door) -> Rect {
    let height = ufg_map::door_height(d.width);
    let axis = if d.axis == "x" { 0 } else { 1 };
    Rect {
        axis,
        wall: d.wall,
        along: [d.at - d.width / 2.0, d.at + d.width / 2.0],
        y: [d.y, d.y + height],
    }
}

fn point_in_rect(r: &Rect, u: f64) -> [f64; 3] {
    let t = 0.02 + 0.96 * u;
    let along = r.along[0] + (r.along[1] - r.along[0]) * t;
    let y = r.y[0] + (r.y[1] - r.y[0]) * 0.5;
    if r.axis == 0 {
        [r.wall, y, along]
    } else {
        [along, y, r.wall]
    }
}

/// True when the segment a-b crosses every rect in order.
fn passes_all(a: &[f64; 3], b: &[f64; 3], rects: &[Rect]) -> bool {
    rects.iter().all(|r| crosses(a, b, r))
}

fn crosses(a: &[f64; 3], b: &[f64; 3], r: &Rect) -> bool {
    let (pa, pb) = if r.axis == 0 {
        (a[0], b[0])
    } else {
        (a[2], b[2])
    };
    let denominator = pb - pa;
    if denominator.abs() < 1e-12 {
        return false;
    }
    let t = (r.wall - pa) / denominator;
    if !(1e-9..(1.0 - 1e-9)).contains(&t) {
        return false;
    }
    let (other_a, other_b) = if r.axis == 0 {
        (a[2], b[2])
    } else {
        (a[0], b[0])
    };
    let other = other_a + (other_b - other_a) * t;
    if !(r.along[0]..r.along[1]).contains(&other) {
        return false;
    }
    let y = a[1] + (b[1] - a[1]) * t;
    (r.y[0]..r.y[1]).contains(&y)
}

/// Spawn points for every spawn-tagged room (12.9): rooms in table
/// order, then X, then Z. The cylinder and circle tests use the geometry
/// solids of the map (both layers) and the slab holes of the room.
pub fn spawn_points(l: &Layout) -> Result<Vec<SpawnPoint>, Vec<String>> {
    let geom = ufg_map::geometry::build(l)?;
    let mut points = Vec::new();
    for (index, room) in l.rooms.iter().enumerate() {
        if !is_spawn_room(&room.tags) {
            continue;
        }
        let floor = room.y[0];
        let holes: Vec<&Hole> = l.holes.iter().filter(|h| h.room == room.id).collect();
        let doors: Vec<&Door> = l
            .doors
            .iter()
            .filter(|d| d.a == room.id || d.b == room.id)
            .collect();
        let mut x = room.x[0] + SPAWN_INSET_M;
        while x <= room.x[1] - SPAWN_INSET_M + 1e-9 {
            let mut z = room.z[0] + SPAWN_INSET_M;
            while z <= room.z[1] - SPAWN_INSET_M + 1e-9 {
                let in_hole = holes.iter().any(|h| {
                    circle_touches_rect(x, z, SPAWN_RADIUS_M, h.x[0], h.x[1], h.z[0], h.z[1])
                });
                let in_solid = geom
                    .solids
                    .iter()
                    .any(|s| cylinder_touches_solid(s, x, z, floor));
                if !in_hole && !in_solid {
                    let yaw_deg = nearest_door_yaw_deg(x, z, &doors);
                    points.push(SpawnPoint {
                        pos: [x as f32, floor as f32, z as f32],
                        yaw_deg: yaw_deg as f32,
                        room: index as u8,
                    });
                }
                z += SPAWN_GRID_M;
            }
            x += SPAWN_GRID_M;
        }
    }
    Ok(points)
}

/// True when the vertical cylinder at (x, z) of radius 0.55 m from 0.01
/// to 1.80 m above the floor touches the solid.
fn cylinder_touches_solid(s: &Solid, x: f64, z: f64, floor: f64) -> bool {
    let (min, max) = match &s.shape {
        Shape::Box { min, max } => (*min, *max),
        Shape::Wedge { min, max, .. } => (*min, *max),
        Shape::Hull { points } => {
            let Some(first) = points.first() else {
                return false;
            };
            let mut lo = *first;
            let mut hi = *first;
            for p in points.iter().skip(1) {
                for axis in 0..3 {
                    lo[axis] = lo[axis].min(p[axis]);
                    hi[axis] = hi[axis].max(p[axis]);
                }
            }
            (lo, hi)
        }
    };
    let y0 = floor + SPAWN_BODY_LOW_M;
    let y1 = floor + SPAWN_BODY_HIGH_M;
    if min[1] as f64 >= y1 || max[1] as f64 <= y0 {
        return false;
    }
    circle_touches_rect(
        x,
        z,
        SPAWN_RADIUS_M,
        min[0] as f64,
        max[0] as f64,
        min[2] as f64,
        max[2] as f64,
    )
}

/// True when a circle of radius r at (cx, cz) touches the axis-aligned
/// rectangle [x0, x1] x [z0, z1].
fn circle_touches_rect(cx: f64, cz: f64, r: f64, x0: f64, x1: f64, z0: f64, z1: f64) -> bool {
    let dx = if cx < x0 {
        x0 - cx
    } else if cx > x1 {
        cx - x1
    } else {
        0.0
    };
    let dz = if cz < z0 {
        z0 - cz
    } else if cz > z1 {
        cz - z1
    } else {
        0.0
    };
    dx * dx + dz * dz <= r * r
}

/// Yaw in degrees facing the centre of the nearest door by horizontal
/// distance, first in table order on a tie; 0 when the room has no door
/// (12.9).
fn nearest_door_yaw_deg(x: f64, z: f64, doors: &[&Door]) -> f64 {
    let mut best = None;
    let mut best_distance = f64::MAX;
    for d in doors {
        let (dx, dz) = if d.axis == "x" {
            (d.wall - x, d.at - z)
        } else {
            (d.at - x, d.wall - z)
        };
        let distance = dx * dx + dz * dz;
        if distance < best_distance {
            best_distance = distance;
            best = Some((dx, dz));
        }
    }
    match best {
        Some((dx, dz)) => dx.atan2(-dz).to_degrees(),
        None => 0.0,
    }
}

/// Wall pieces of a map for the free-line test: doors count as open,
/// cover is ignored (12.1 PVS rule). A straight line between two points
/// is free when it crosses no wall piece; a door hole only carries the
/// line when the crossing is within the door's height range, so an
/// upper-floor doorway (d22, y 4 m) is not a hole at ground level.
pub struct Lines {
    pieces: Vec<Piece>,
}

struct Piece {
    /// 0 = x plane, 1 = z plane.
    axis: usize,
    wall: f64,
    from: f64,
    to: f64,
    /// Door height range; only meaningful when `hole`.
    y0: f64,
    y1: f64,
    /// True for door openings, false for solid wall.
    hole: bool,
}

impl Lines {
    pub fn new(l: &Layout) -> Self {
        let mut pieces: Vec<Piece> = Vec::new();
        for room in &l.rooms {
            let sides: [(usize, f64, f64, f64); 4] = [
                (0, room.x[0], room.z[0], room.z[1]),
                (0, room.x[1], room.z[0], room.z[1]),
                (1, room.z[0], room.x[0], room.x[1]),
                (1, room.z[1], room.x[0], room.x[1]),
            ];
            for (axis, wall, from, to) in sides {
                // Door openings on this wall line, with their height range.
                let mut openings: Vec<(f64, f64, f64, f64)> = l
                    .doors
                    .iter()
                    .filter(|d| {
                        let d_axis = if d.axis == "x" { 0 } else { 1 };
                        d_axis == axis && (d.wall - wall).abs() < 1e-6
                    })
                    .map(|d| {
                        (
                            (d.at - d.width / 2.0).max(from),
                            (d.at + d.width / 2.0).min(to),
                            d.y,
                            d.y + ufg_map::door_height(d.width),
                        )
                    })
                    // Openings entirely outside this side carry no wall.
                    .filter(|(lo, hi, _, _)| lo < hi)
                    .collect();
                openings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                for (lo, hi, y0, y1) in &openings {
                    pieces.push(Piece {
                        axis,
                        wall,
                        from: *lo,
                        to: *hi,
                        y0: *y0,
                        y1: *y1,
                        hole: true,
                    });
                }
                // Solid wall is the complement of the openings.
                let mut cursor = from;
                for (lo, hi, _, _) in &openings {
                    if *lo <= cursor {
                        continue;
                    }
                    pieces.push(Piece {
                        axis,
                        wall,
                        from: cursor,
                        to: (*lo).min(*hi),
                        y0: 0.0,
                        y1: f64::INFINITY,
                        hole: false,
                    });
                    cursor = cursor.max(*hi);
                }
                if cursor < to {
                    pieces.push(Piece {
                        axis,
                        wall,
                        from: cursor,
                        to,
                        y0: 0.0,
                        y1: f64::INFINITY,
                        hole: false,
                    });
                }
            }
        }
        pieces.sort_by(|a, b| {
            (a.axis, a.wall)
                .partial_cmp(&(b.axis, b.wall))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    a.from
                        .partial_cmp(&b.from)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        pieces.dedup_by(|a, b| {
            a.axis == b.axis && (a.wall - b.wall).abs() < 1e-9 && a.from == b.from && a.to == b.to
        });
        Self { pieces }
    }

    /// True when the straight line p-q crosses no wall.
    pub fn free(&self, p: [f64; 3], q: [f64; 3]) -> bool {
        for piece in &self.pieces {
            let (pa, pb) = if piece.axis == 0 {
                (p[0], q[0])
            } else {
                (p[2], q[2])
            };
            let denominator = pb - pa;
            if denominator.abs() < 1e-12 {
                continue;
            }
            let t = (piece.wall - pa) / denominator;
            if !(0.0..1.0).contains(&t) {
                continue;
            }
            let (other_a, other_b) = if piece.axis == 0 {
                (p[2], q[2])
            } else {
                (p[0], q[0])
            };
            let other = other_a + (other_b - other_a) * t;
            if (piece.from..piece.to).contains(&other) {
                if piece.hole {
                    // A doorway carries the line only at its own height.
                    let y = p[1] + (q[1] - p[1]) * t;
                    if (piece.y0..piece.y1).contains(&y) {
                        continue;
                    }
                }
                return false;
            }
        }
        true
    }
}
