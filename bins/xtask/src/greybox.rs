//! `xtask greybox` — greybox geometry built from a layout file (SPEC.md 12,
//! 12.8). Floors, walls with door and facade openings, door leaves, flights,
//! platforms, railings, extra solids and cover boxes, each tagged with the
//! surface material it belongs to; the renderer maps every surface id to the
//! 1 m checker placeholder texture (2.2).
//!
//! The layout file is the single source for every list of chapter 12, so
//! this module parses `data/maps/<id>.layout.ron` directly, the same way
//! `placeholders` parses the other data files.
//!
//! `walkable` proves a map can be walked through: it flood-fills the floor
//! surface grid from the spawn rooms across door openings and flight steps
//! and requires every room to contain a reached cell.
#![forbid(unsafe_code)]

use std::collections::HashSet;

use serde::Deserialize;

const SLAB_M: f64 = 0.40;
const INTERIOR_WALL_M: f64 = 0.20;
const EXTERIOR_WALL_M: f64 = 0.30;
const RAILING_M: f64 = 1.10;
const GRID_M: f64 = 0.25;
const MAX_STEP_UP_M: f64 = 0.25;
const MAX_STEP_DOWN_M: f64 = 0.50;

// ---------------------------------------------------------------- data types

#[derive(Deserialize)]
struct Layout {
    id: String,
    #[serde(default)]
    rooms: Vec<Room>,
    #[serde(default)]
    doors: Vec<Door>,
    #[serde(default)]
    flights: Vec<Flight>,
    #[serde(default)]
    platforms: Vec<Platform>,
    #[serde(default)]
    holes: Vec<Hole>,
    #[serde(default)]
    railings: Vec<Railing>,
    #[serde(default)]
    openings: Vec<FacadeOpening>,
    #[serde(default)]
    cover: Vec<Cover>,
    #[serde(default)]
    solids: Vec<ExtraSolid>,
    #[serde(default)]
    markers: Markers,
}

#[derive(Deserialize)]
struct Room {
    id: String,
    x: [f64; 2],
    z: [f64; 2],
    y: [f64; 2],
    floor: String,
    wall: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Door {
    id: String,
    a: String,
    b: String,
    axis: String,
    wall: f64,
    at: f64,
    y: f64,
    width: f64,
    kind: String,
}

#[derive(Deserialize)]
struct Flight {
    room: String,
    x: [f64; 2],
    z: [f64; 2],
    y: [f64; 2],
    steps: u32,
    rises: String,
    surface: String,
}

#[derive(Deserialize)]
struct Platform {
    room: String,
    x: [f64; 2],
    z: [f64; 2],
    top: f64,
    thickness: f64,
    surface: String,
    name: String,
}

#[derive(Deserialize)]
struct Hole {
    room: String,
    x: [f64; 2],
    z: [f64; 2],
}

#[derive(Deserialize)]
struct Railing {
    room: String,
    x: [f64; 2],
    z: [f64; 2],
    y: f64,
    surface: String,
}

#[derive(Deserialize)]
struct FacadeOpening {
    room: String,
    side: String,
    at: Vec<f64>,
    width: f64,
    y: [f64; 2],
}

#[derive(Deserialize)]
struct Cover {
    room: String,
    x: f64,
    z: f64,
    w: f64,
    d: f64,
    h: f64,
    #[allow(dead_code)]
    prop: String,
}

#[derive(Deserialize)]
struct ExtraSolid {
    id: String,
    x: [f64; 2],
    z: [f64; 2],
    y: [f64; 2],
    surface: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Markers {
    player_spawn: Option<PlayerSpawn>,
}

#[derive(Deserialize)]
struct PlayerSpawn {
    pos: [f64; 3],
}

// ---------------------------------------------------------------- output type

/// One greybox box: an axis-aligned box tagged with its surface material.
#[derive(Debug, Clone)]
pub struct Box {
    pub name: String,
    pub material: String,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// Door height (SPEC.md 12.1): 2.1 m for width < 2.0 m, 2.8 m otherwise.
/// Mirrors `ufg_map::door_height`; xtask may not depend on ufg_map (1.2).
fn door_height(width_m: f64) -> f64 {
    if width_m < 2.0 { 2.1 } else { 2.8 }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Half-open containment: a point exactly on a box top face is not inside.
fn contains(b: &Box, p: [f64; 3]) -> bool {
    b.lo[0] <= p[0]
        && p[0] < b.hi[0]
        && b.lo[1] <= p[1]
        && p[1] < b.hi[1]
        && b.lo[2] <= p[2]
        && p[2] < b.hi[2]
}

// ---------------------------------------------------------------- build

/// Build the greybox for map `id` from `<root>/data/maps/<id>.layout.ron`.
pub fn build(id: &str) -> Result<Vec<Box>, String> {
    build_at(std::path::Path::new("."), id)
}

/// Build the greybox for map `id` from a layout file under `root`.
pub fn build_at(root: &std::path::Path, id: &str) -> Result<Vec<Box>, String> {
    let path = root.join(format!("data/maps/{id}.layout.ron"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let layout: Layout = ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if layout.id != id {
        return Err(format!(
            "{}: id is {:?}, expected {id:?}",
            path.display(),
            layout.id
        ));
    }
    let mut boxes = Vec::new();
    build_map(&layout, &mut boxes);
    Ok(boxes)
}

fn push(name: &str, material: &str, lo: [f64; 3], hi: [f64; 3], out: &mut Vec<Box>) {
    out.push(Box {
        name: name.to_string(),
        material: material.to_string(),
        lo,
        hi,
    });
}

/// Wall segments along one side of a room with openings cut out (12.1:
/// interior walls 0.20 m centred on the boundary, exterior 0.30 m outside
/// the room box, openings of their own width and height).
#[allow(clippy::too_many_arguments)]
fn wall(
    name: &str,
    material: &str,
    axis: char,
    span: [f64; 2],
    across: [f64; 2],
    y0: f64,
    y1: f64,
    openings: &[(f64, f64, f64, f64)],
    out: &mut Vec<Box>,
) {
    // Cut every opening: split the wall laterally at the opening edges, then
    // for each lateral strip remove the union of the opening heights that
    // cover it (two doors on one wall plane at different heights must not
    // block each other).
    let mut bounds: Vec<f64> = vec![span[0], span[1]];
    for (c0, c1, _, _) in openings {
        for v in [c0.max(span[0]), c1.min(span[1])] {
            if v > span[0] + 1e-9 && v < span[1] - 1e-9 {
                bounds.push(v);
            }
        }
    }
    bounds.sort_by(|a, b| a.total_cmp(b));
    bounds.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    for w in bounds.windows(2) {
        let (s0, s1) = (w[0], w[1]);
        if s1 - s0 < 1e-9 {
            continue;
        }
        let mid = (s0 + s1) / 2.0;
        let mut holes: Vec<(f64, f64)> = openings
            .iter()
            .filter(|(c0, c1, _, _)| *c0 <= mid + 1e-9 && *c1 >= mid - 1e-9)
            .map(|(_, _, oy0, oy1)| (oy0.max(y0), oy1.min(y1)))
            .filter(|(lo, hi)| hi - lo > 1e-9)
            .collect();
        holes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for h in holes {
            match merged.last_mut() {
                Some(last) if h.0 <= last.1 + 1e-9 => last.1 = last.1.max(h.1),
                _ => merged.push(h),
            }
        }
        let mut cursor = y0;
        for (lo, hi) in &merged {
            if *lo > cursor + 1e-9 {
                segment(name, material, axis, s0, s1, across, cursor, *lo, out);
            }
            cursor = *hi;
        }
        if cursor < y1 - 1e-9 {
            segment(name, material, axis, s0, s1, across, cursor, y1, out);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn segment(
    name: &str,
    material: &str,
    axis: char,
    s0: f64,
    s1: f64,
    across: [f64; 2],
    y0: f64,
    y1: f64,
    out: &mut Vec<Box>,
) {
    let (lo, hi) = if axis == 'x' {
        ([across[0], y0, s0], [across[1], y1, s1])
    } else {
        ([s0, y0, across[0]], [s1, y1, across[1]])
    };
    push(&format!("{name}_seg{s0:.1}"), material, lo, hi, out);
}

/// A room whose face at `coord` on `axis` faces `id`'s room from direction
/// `dir` (-1: below, +1: above), i.e. the room sharing that wall plane.
fn neighbour<'a>(
    layout: &'a Layout,
    axis: char,
    coord: f64,
    dir: f64,
    id: &str,
) -> Option<&'a Room> {
    layout.rooms.iter().find(|r| {
        r.id != id
            && near(
                match (axis, dir) {
                    ('x', -1.0) => r.x[1],
                    ('x', 1.0) => r.x[0],
                    (_, -1.0) => r.z[1],
                    (_, 1.0) => r.z[0],
                    _ => f64::NAN,
                },
                coord,
            )
    })
}

/// Split `pieces` by removing `hole` from every rectangle it overlaps: the
/// remaining fragments around the hole (left, right, front, back).
fn cut(pieces: &mut Vec<([f64; 2], [f64; 2])>, hole: ([f64; 2], [f64; 2])) {
    let (h0, h1) = hole;
    let mut next = Vec::new();
    for (x, z) in pieces.drain(..) {
        let overlap = x[0].max(h0[0]) < x[1].min(h1[0]) && z[0].max(h0[1]) < z[1].min(h1[1]);
        if !overlap {
            next.push((x, z));
            continue;
        }
        if x[0] < h0[0] {
            next.push(([x[0], h0[0]], z));
        }
        if h1[0] < x[1] {
            next.push(([h1[0], x[1]], z));
        }
        if z[0] < h0[1] {
            next.push((x, [z[0], h0[1]]));
        }
        if h1[1] < z[1] {
            next.push((x, [h1[1], z[1]]));
        }
    }
    pieces.append(&mut next);
}

fn build_map(layout: &Layout, out: &mut Vec<Box>) {
    // Floor slabs: top at the room floor, SLAB_M thick below (12.1), with
    // every hole of this room cut out of the slab.
    for room in &layout.rooms {
        let mut pieces: Vec<([f64; 2], [f64; 2])> = vec![(room.x, room.z)];
        for hole in layout.holes.iter().filter(|h| h.room == room.id) {
            cut(
                &mut pieces,
                (
                    [hole.x[0].max(room.x[0]), hole.x[1].min(room.x[1])],
                    [hole.z[0].max(room.z[0]), hole.z[1].min(room.z[1])],
                ),
            );
        }
        for (x, z) in pieces {
            if x[1] - x[0] > 1e-6 && z[1] - z[0] > 1e-6 {
                push(
                    &format!("floor_{}_{}", room.id, x[0]),
                    &room.floor,
                    [x[0], room.y[0] - SLAB_M, z[0]],
                    [x[1], room.y[0], z[1]],
                    out,
                );
            }
        }
    }

    // Walls with door holes and facade openings.
    for room in &layout.rooms {
        for side in 0..4 {
            let (axis, coord, dir, span, side_name) = match side {
                0 => ('x', room.x[0], -1.0, [room.z[0], room.z[1]], "west"),
                1 => ('x', room.x[1], 1.0, [room.z[0], room.z[1]], "east"),
                2 => ('z', room.z[0], -1.0, [room.x[0], room.x[1]], "north"),
                _ => ('z', room.z[1], 1.0, [room.x[0], room.x[1]], "south"),
            };
            let neighbour = neighbour(layout, axis, coord, dir, &room.id);
            let (s0, s1) = match neighbour {
                Some(n) => {
                    let nspan = if axis == 'x' { &n.z } else { &n.x };
                    let lo = span[0].max(nspan[0]);
                    let hi = span[1].min(nspan[1]);
                    if hi - lo > 1e-6 {
                        (lo, hi)
                    } else {
                        (span[0], span[1])
                    }
                }
                None => (span[0], span[1]),
            };
            let across = match neighbour {
                Some(_) => [coord - INTERIOR_WALL_M / 2.0, coord + INTERIOR_WALL_M / 2.0],
                None if dir < 0.0 => [coord - EXTERIOR_WALL_M, coord],
                None => [coord, coord + EXTERIOR_WALL_M],
            };
            let mut openings: Vec<(f64, f64, f64, f64)> = layout
                .doors
                .iter()
                .filter(|d| {
                    let (daxis, dcoord) = if d.axis == "x" {
                        ('x', d.wall)
                    } else {
                        ('z', d.wall)
                    };
                    (d.a == room.id || d.b == room.id) && daxis == axis && near(dcoord, coord)
                })
                .map(|d| {
                    let h = door_height(d.width);
                    (d.at - d.width / 2.0, d.at + d.width / 2.0, d.y, d.y + h)
                })
                .collect();
            for opening in layout
                .openings
                .iter()
                .filter(|o| o.room == room.id && o.side == side_name)
            {
                for &centre in &opening.at {
                    openings.push((
                        centre - opening.width / 2.0,
                        centre + opening.width / 2.0,
                        opening.y[0],
                        opening.y[1],
                    ));
                }
            }
            wall(
                &format!("wall_{}_{}", room.id, side),
                &room.wall,
                axis,
                [s0, s1],
                across,
                room.y[0],
                room.y[1],
                &openings,
                out,
            );
        }
    }

    // Door leaves: `leaf` gets a hinged leaf box, `open` is a frame with no
    // leaf (12.1). Bullets treat leaves as wood 40 mm (12.1).
    for door in &layout.doors {
        if door.kind == "leaf" {
            let h = door_height(door.width);
            let t = 0.04;
            let (lo, hi) = if door.axis == "x" {
                (
                    [door.wall - t, door.y, door.at - door.width / 2.0],
                    [door.wall + t, door.y + h, door.at + door.width / 2.0],
                )
            } else {
                (
                    [door.at - door.width / 2.0, door.y, door.wall - t],
                    [door.at + door.width / 2.0, door.y + h, door.wall + t],
                )
            };
            push(&format!("door_{}", door.id), "wood", lo, hi, out);
        }
    }

    // Flights: solid step boxes rising from the room floor to `y[1]`. The
    // high end of the flight sits on the side named by `rises`; the low end
    // is at the opposite end (12.8).
    for (i, flight) in layout.flights.iter().enumerate() {
        let n = flight.steps as i64;
        let rise = (flight.y[1] - flight.y[0]) / n as f64;
        let run = (flight.z[1] - flight.z[0]) / n as f64;
        // True when the high end is at z[1] (`rises` south). The low end is
        // at the opposite end and step 0 sits against it.
        let high_at_z1 = flight.rises == "south";
        for s in 0..n {
            let from = if high_at_z1 {
                flight.z[0] + run * s as f64
            } else {
                flight.z[1] - run * (s as f64 + 1.0)
            };
            let to = from + run;
            push(
                &format!("flight_{}_{}_step{s}", flight.room, i),
                &flight.surface,
                [flight.x[0], flight.y[0], from.min(to)],
                [
                    flight.x[1],
                    flight.y[0] + rise * (s + 1) as f64,
                    from.max(to),
                ],
                out,
            );
        }
    }

    // Platforms: a slab from `top - thickness` to `top` (12.8).
    for platform in &layout.platforms {
        push(
            &format!(
                "platform_{}_{}",
                platform.room,
                platform.name.to_lowercase().replace(" ", "_")
            ),
            &platform.surface,
            [
                platform.x[0],
                platform.top - platform.thickness,
                platform.z[0],
            ],
            [platform.x[1], platform.top, platform.z[1]],
            out,
        );
    }

    // Railings: RAILING_M tall above their y (12.8).
    for (i, railing) in layout.railings.iter().enumerate() {
        push(
            &format!("railing_{}_{}", railing.room, i),
            &railing.surface,
            [railing.x[0], railing.y, railing.z[0]],
            [railing.x[1], railing.y + RAILING_M, railing.z[1]],
            out,
        );
    }

    // Extra solids: one box per entry, named by its id (12.8).
    for solid in &layout.solids {
        push(
            &solid.id,
            &solid.surface,
            [solid.x[0], solid.y[0], solid.z[0]],
            [solid.x[1], solid.y[1], solid.z[1]],
            out,
        );
    }

    // Cover props (12.8, props table in the spec).
    for cover in &layout.cover {
        let room = layout.rooms.iter().find(|r| r.id == cover.room);
        if let Some(room) = room {
            push(
                &format!("cover_{}_{}", cover.room, cover.prop),
                "prop",
                [cover.x - cover.w / 2.0, room.y[0], cover.z - cover.d / 2.0],
                [
                    cover.x + cover.w / 2.0,
                    room.y[0] + cover.h,
                    cover.z + cover.d / 2.0,
                ],
                out,
            );
        }
    }
}

// ---------------------------------------------------------------- walkable

/// Prove map `id` can be walked through: flood-fill the floor surface grid
/// from the spawn rooms through door openings and flight steps; every room
/// must contain a reached cell and every door must be clear (12: "All maps
/// can be walked through").
pub fn walkable(id: &str) -> Result<(), Vec<String>> {
    walkable_at(std::path::Path::new("."), id)
}

/// `walkable` against a layout file under `root`.
pub fn walkable_at(root: &std::path::Path, id: &str) -> Result<(), Vec<String>> {
    let boxes = build_at(root, id).map_err(|e| vec![e])?;
    let layout_path = root.join(format!("data/maps/{id}.layout.ron"));
    let text = std::fs::read_to_string(&layout_path).map_err(|e| vec![e.to_string()])?;
    let layout: Layout = ron::from_str(&text).map_err(|e| vec![e.to_string()])?;

    // Door leaves are walkable (you open the door and walk through), so they
    // do not block cells or midpoints; walls and everything else do.
    // Flight step boxes are what the walker stands on: they never block
    // cells or midpoints (the cell above a step top can fall inside the next
    // step's solid box because of grid quantisation).
    let is_solid = |p: [f64; 3]| {
        boxes
            .iter()
            .filter(|b| !b.name.starts_with("door_") && !b.name.starts_with("flight_"))
            .any(|b| contains(b, p))
    };
    let in_room = |p: [f64; 3]| -> Option<&Room> {
        layout.rooms.iter().find(|r| {
            r.x[0] <= p[0]
                && p[0] <= r.x[1]
                && r.z[0] <= p[2]
                && p[2] <= r.z[1]
                && r.y[0] <= p[1]
                && p[1] <= r.y[1]
        })
    };

    let min: [f64; 3] = boxes.iter().map(|b| b.lo).fold([f64::MAX; 3], |m, b| {
        [m[0].min(b[0]), m[1].min(b[1]), m[2].min(b[2])]
    });
    let cell_of = |p: [f64; 3]| -> [i32; 3] {
        [
            ((p[0] - min[0]) / GRID_M) as i32,
            ((p[1] - min[1]) / GRID_M) as i32,
            ((p[2] - min[2]) / GRID_M) as i32,
        ]
    };
    let point_of = |c: [i32; 3]| -> [f64; 3] {
        [
            min[0] + GRID_M * (c[0] as f64 + 0.5),
            min[1] + GRID_M * (c[1] as f64 + 0.5),
            min[2] + GRID_M * (c[2] as f64 + 0.5),
        ]
    };

    // Walking cells: grid points whose cell sits on a floor-like surface top
    // (slab, step, landing, platform, ramp), inside a room and not solid.
    let surface = |b: &Box| {
        b.name.starts_with("floor_")
            || b.name.contains("_step")
            || b.name.contains("_landing")
            || b.name.ends_with("_slab")
            || b.name.starts_with("platform_")
            || b.name.starts_with("ramp_")
            || b.name.starts_with("step_")
            || b.name.starts_with("vault_")
    };
    let mut cells: HashSet<[i32; 3]> = HashSet::new();
    for b in &boxes {
        if !surface(b) {
            continue;
        }
        let iy = ((b.hi[1] - min[1]) / GRID_M).round() as i32;
        let ix0 = ((b.lo[0] - min[0]) / GRID_M).ceil() as i32;
        let ix1 = ((b.hi[0] - min[0]) / GRID_M).floor() as i32;
        let iz0 = ((b.lo[2] - min[2]) / GRID_M).ceil() as i32;
        let iz1 = ((b.hi[2] - min[2]) / GRID_M).floor() as i32;
        for ix in ix0..=ix1 {
            for iz in iz0..=iz1 {
                cells.insert([ix, iy, iz]);
            }
        }
    }
    // A flight passes through the slab level between two rooms, where no
    // room box covers the cell; keep cells on a flight footprint.
    let on_flight = |p: [f64; 3]| {
        layout
            .flights
            .iter()
            .any(|f| f.x[0] <= p[0] && p[0] <= f.x[1] && f.z[0] <= p[2] && p[2] <= f.z[1])
    };
    cells.retain(|c| {
        let p = point_of(*c);
        (in_room(p).is_some() || on_flight(p)) && !is_solid(p)
    });

    // Door openings are walkable: seed a cell at each door centre so BFS can
    // cross a wall that is only one cell thick. The leaf of a leaf door is
    // excluded from is_solid, so its cell survives.
    for d in &layout.doors {
        let p = if d.axis == "x" {
            [d.wall, d.y, d.at]
        } else {
            [d.at, d.y, d.wall]
        };
        let c = cell_of(p);
        if in_room(point_of(c)).is_some() && !is_solid(point_of(c)) {
            cells.insert(c);
        }
    }

    // Start cells: spawn rooms (spawn_a/spawn_b/start tags) and the
    // player_spawn marker, else the first room.
    let start_ids: Vec<String> = {
        let tagged: Vec<String> = layout
            .rooms
            .iter()
            .filter(|r| {
                r.tags
                    .iter()
                    .any(|t| t == "spawn_a" || t == "spawn_b" || t == "start")
            })
            .map(|r| r.id.clone())
            .collect();
        if tagged.is_empty() {
            vec![layout.rooms[0].id.clone()]
        } else {
            tagged
        }
    };
    let mut seen: HashSet<[i32; 3]> = HashSet::new();
    let mut queue: Vec<[i32; 3]> = Vec::new();
    for c in &cells {
        let p = point_of(*c);
        if in_room(p).is_some_and(|r| start_ids.contains(&r.id)) && seen.insert(*c) {
            queue.push(*c);
        }
    }
    if let Some(spawn) = &layout.markers.player_spawn {
        let c = cell_of(spawn.pos);
        if cells.contains(&c) && seen.insert(c) {
            queue.push(c);
        }
    }

    // Flood fill: horizontal steps across door openings, up flight steps
    // (MAX_STEP_UP_M) and down (MAX_STEP_DOWN_M). Same-level moves must not
    // pass through a wall (checked at the midpoint).
    while let Some(c) = queue.pop() {
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                for dy in -2..=1 {
                    let n = [c[0] + dx, c[1] + dy, c[2] + dz];
                    if !cells.contains(&n) || seen.contains(&n) {
                        continue;
                    }
                    let dy_m = dy as f64 * GRID_M;
                    if dy_m > MAX_STEP_UP_M + 1e-9 || dy_m < -MAX_STEP_DOWN_M - 1e-9 {
                        continue;
                    }
                    if dy == 0 {
                        let p = point_of(c);
                        let q = point_of(n);
                        let mid = [(p[0] + q[0]) / 2.0, p[1], (p[2] + q[2]) / 2.0];
                        if is_solid(mid) {
                            continue;
                        }
                    }
                    if seen.insert(n) {
                        queue.push(n);
                    }
                }
            }
        }
    }

    let mut errors = Vec::new();
    for room in &layout.rooms {
        let reached = seen.iter().any(|c| {
            let p = point_of(*c);
            in_room(p).is_some_and(|r| r.id == room.id)
        });
        if !reached {
            errors.push(format!("room {} cannot be walked to", room.id));
        }
    }
    for door in &layout.doors {
        let mid = if door.axis == "x" {
            [door.wall, door.y + 0.5, door.at]
        } else {
            [door.at, door.y + 0.5, door.wall]
        };
        // The leaf of a leaf door is the door itself, not an obstruction.
        let blocked = boxes
            .iter()
            .any(|b| !b.name.starts_with("door_") && contains(b, mid));
        if blocked {
            errors.push(format!("door {} is blocked by geometry", door.id));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
