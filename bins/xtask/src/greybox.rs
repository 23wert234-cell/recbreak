//! `xtask greybox` — greybox geometry built from a layout file (SPEC.md 2.2,
//! 12). Floors, walls with door holes, slabs, stairs, platforms and cover
//! boxes, each tagged with the surface material it belongs to; the renderer
//! maps every surface id to the 1 m checker placeholder texture (2.2).
//!
//! The layout file is the single source for rooms, doors and cover (12.1), so
//! this module parses `data/maps/<id>.layout.ron` directly, the same way
//! `placeholders` parses the other data files.
//!
//! `walkable` proves a map can be walked through: it flood-fills the floor
//! surface grid from the spawn rooms across door openings and stair steps and
//! requires every room to contain a reached cell.
#![forbid(unsafe_code)]

use std::collections::HashSet;

use serde::Deserialize;

const SLAB_M: f64 = 0.40;
const INTERIOR_WALL_M: f64 = 0.20;
const EXTERIOR_WALL_M: f64 = 0.30;
const GRID_M: f64 = 0.25;
const MAX_STEP_UP_M: f64 = 0.25;
const MAX_STEP_DOWN_M: f64 = 0.50;

// ---------------------------------------------------------------- data types

#[derive(Deserialize)]
struct Layout {
    id: String,
    rooms: Vec<Room>,
    doors: Vec<Door>,
    #[serde(default)]
    cover: Vec<Cover>,
    #[serde(default)]
    platforms: Vec<Platform>,
    #[serde(default)]
    stairs: Vec<Stair>,
    ramps_deg: Option<Vec<f64>>,
    steps_m: Option<Vec<f64>>,
    vault_blocks_m: Option<Vec<f64>>,
    door_types: Option<Vec<String>>,
    surface_panels: Option<Panels>,
    two_storey_stair: Option<bool>,
    spawn: Option<Spawn>,
}

#[derive(Deserialize)]
struct Room {
    id: String,
    #[serde(default)]
    tags: Vec<String>,
    x: Vec<f64>,
    z: Vec<f64>,
    y: Vec<f64>,
    floor: String,
    wall: String,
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
struct Platform {
    room: String,
    kind: String,
    material: String,
    thickness: Option<f64>,
    steps: Option<u32>,
    x: Vec<f64>,
    z: Vec<f64>,
    y: ron::Value,
    foot_z: Option<f64>,
    head_z: Option<f64>,
}

#[derive(Deserialize)]
struct Stair {
    room: String,
    #[allow(dead_code)]
    material: String,
    lower_x: Vec<f64>,
    lower_z: Vec<f64>,
    lower_steps: u32,
    landing_y: f64,
    landing_z: Vec<f64>,
    upper_x: Vec<f64>,
    upper_z: Vec<f64>,
    upper_steps: u32,
    slab_y: f64,
    slab_z: Vec<f64>,
}

#[derive(Deserialize)]
struct Panels {
    thickness_mm: f64,
}

#[derive(Deserialize)]
struct Spawn {
    pos: Vec<f64>,
}

#[derive(Deserialize)]
struct SurfaceEntry {
    id: String,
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

fn num(v: &ron::Value) -> f64 {
    match v {
        ron::Value::Number(n) => match n {
            ron::Number::I8(v) => *v as f64,
            ron::Number::I16(v) => *v as f64,
            ron::Number::I32(v) => *v as f64,
            ron::Number::I64(v) => *v as f64,
            ron::Number::U8(v) => *v as f64,
            ron::Number::U16(v) => *v as f64,
            ron::Number::U32(v) => *v as f64,
            ron::Number::U64(v) => *v as f64,
            ron::Number::F32(v) => f64::from(v.0),
            ron::Number::F64(v) => v.0,
            _ => 0.0,
        },
        _ => 0.0,
    }
}

fn pair(v: &ron::Value) -> [f64; 2] {
    match v {
        ron::Value::Seq(a) if a.len() == 2 => [num(&a[0]), num(&a[1])],
        _ => [0.0, 0.0],
    }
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
    let mut layout: Layout =
        ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if layout.id != id {
        return Err(format!(
            "{}: id is {:?}, expected {id:?}",
            path.display(),
            layout.id
        ));
    }
    let mut boxes = Vec::new();
    build_map(&mut layout, &mut boxes, root);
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

/// Wall segments along one side of a room with door openings cut out (12.1:
/// interior walls 0.20 m centred on the boundary, exterior 0.30 m outside the
/// room box, door holes of the door width and height).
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
    bounds.sort_by(|a, b| a.partial_cmp(b).unwrap());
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
        holes.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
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

fn build_map(layout: &mut Layout, out: &mut Vec<Box>, root: &std::path::Path) {
    // testbox (12.6): one generated door of each type in the east wall, so the
    // generic wall pass cuts the holes and the leaf pass builds the leaf.
    if layout.id == "testbox"
        && let Some(types) = layout.door_types.clone()
    {
        let room = &layout.rooms[0];
        for (i, kind) in types.iter().enumerate() {
            layout.doors.push(Door {
                id: format!("gen_{kind}"),
                a: room.id.clone(),
                b: room.id.clone(),
                axis: "x".to_string(),
                wall: room.x[1],
                at: 10.0 + 10.0 * i as f64,
                y: room.y[0],
                width: 1.2,
                kind: kind.clone(),
            });
        }
    }

    // Floor slabs: top at the room floor, SLAB_M thick below (12.1).
    for room in &layout.rooms {
        push(
            &format!("floor_{}", room.id),
            &room.floor,
            [room.x[0], room.y[0] - SLAB_M, room.z[0]],
            [room.x[1], room.y[0], room.z[1]],
            out,
        );
    }

    // Walls with door holes.
    for room in &layout.rooms {
        for side in 0..4 {
            let (axis, coord, dir, span) = match side {
                0 => ('x', room.x[0], -1.0, [room.z[0], room.z[1]]),
                1 => ('x', room.x[1], 1.0, [room.z[0], room.z[1]]),
                2 => ('z', room.z[0], -1.0, [room.x[0], room.x[1]]),
                _ => ('z', room.z[1], 1.0, [room.x[0], room.x[1]]),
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
            let openings: Vec<(f64, f64, f64, f64)> = layout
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

    for stair in &layout.stairs {
        build_stair(stair, out);
    }
    for platform in &layout.platforms {
        build_platform(platform, out);
    }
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

    if layout.id == "testbox" {
        build_testbox_extras(layout, out, root);
    }
}

fn build_stair(stair: &Stair, out: &mut Vec<Box>) {
    // Lower flight: room floor up to landing_y across lower_z.
    flight(
        &format!("stair_{}_lower", stair.room),
        &stair.material,
        &stair.lower_x,
        &stair.lower_z,
        stair.lower_steps,
        0.0,
        stair.landing_y,
        out,
    );
    // Landing between the flights.
    let lx0 = stair.lower_x[0].min(stair.upper_x[0]);
    let lx1 = stair.lower_x[1].max(stair.upper_x[1]);
    push(
        &format!("stair_{}_landing", stair.room),
        &stair.material,
        [lx0, stair.landing_y - 0.2, stair.landing_z[0]],
        [lx1, stair.landing_y, stair.landing_z[1]],
        out,
    );
    // Upper flight: landing up to slab_y across upper_z, ascending from the
    // landing side towards the slab (the slab may sit on either end).
    let upper_z: [f64; 2] = if stair.slab_z[1] <= stair.upper_z[0] + 1e-9 {
        [stair.upper_z[1], stair.upper_z[0]]
    } else {
        [stair.upper_z[0], stair.upper_z[1]]
    };
    flight(
        &format!("stair_{}_upper", stair.room),
        &stair.material,
        &stair.upper_x,
        &upper_z,
        stair.upper_steps,
        stair.landing_y,
        stair.slab_y,
        out,
    );
    // Slab at slab_y over slab_z.
    push(
        &format!("stair_{}_slab", stair.room),
        &stair.material,
        [stair.upper_x[0], stair.slab_y - SLAB_M, stair.slab_z[0]],
        [stair.upper_x[1], stair.slab_y, stair.slab_z[1]],
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn flight(
    name: &str,
    material: &str,
    x: &[f64],
    z: &[f64],
    steps: u32,
    y0: f64,
    y1: f64,
    out: &mut Vec<Box>,
) {
    let n = steps as i64;
    let rise = (y1 - y0) / n as f64;
    let run = (z[1] - z[0]) / n as f64;
    for i in 0..n {
        let z0 = z[0] + run * i as f64;
        let z1 = z0 + run;
        push(
            &format!("{name}_step{i}"),
            material,
            [x[0], y0, z0.min(z1)],
            [x[1], y0 + rise * (i + 1) as f64, z0.max(z1)],
            out,
        );
    }
}

fn build_platform(platform: &Platform, out: &mut Vec<Box>) {
    match platform.kind.as_str() {
        "gantry" => {
            let t = platform.thickness.unwrap_or(0.05);
            let y = num(&platform.y);
            push(
                &format!("platform_{}_gantry", platform.room),
                &platform.material,
                [platform.x[0], y - t, platform.z[0]],
                [platform.x[1], y, platform.z[1]],
                out,
            );
        }
        "stair" => {
            let y = pair(&platform.y);
            let steps = platform.steps.unwrap_or(1);
            let foot = platform.foot_z.unwrap_or(platform.z[1]);
            let head = platform.head_z.unwrap_or(platform.z[0]);
            let name = format!("platform_{}_stair", platform.room);
            let n = steps as i64;
            let rise = (y[1] - y[0]) / n as f64;
            let run = (head - foot) / n as f64;
            for i in 0..n {
                let z0 = foot + run * i as f64;
                let z1 = z0 + run;
                push(
                    &format!("{name}_step{i}"),
                    &platform.material,
                    [platform.x[0], y[0], z0.min(z1)],
                    [platform.x[1], y[0] + rise * (i + 1) as f64, z0.max(z1)],
                    out,
                );
            }
        }
        other => push(
            &format!("platform_{}_{}", platform.room, other),
            &platform.material,
            [platform.x[0], 0.0, platform.z[0]],
            [platform.x[1], 0.0, platform.z[1]],
            out,
        ),
    }
}

/// testbox (12.6) is generated entirely by greybox: ramps of the spec angles,
/// steps, vault blocks, one door of each type, one wall panel of every surface
/// at 100 mm and a 2-storey stair.
fn build_testbox_extras(layout: &Layout, out: &mut Vec<Box>, root: &std::path::Path) {
    let room = &layout.rooms[0];
    if let Some(angles) = &layout.ramps_deg {
        for (i, deg) in angles.iter().enumerate() {
            let run = 4.0;
            let rise = run * deg.to_radians().tan();
            let n = ((rise / 0.2).ceil() as i64).max(1);
            let x0 = 2.0 + 6.0 * i as f64;
            for s in 0..n {
                let zz = 34.0 - run * s as f64 / n as f64;
                push(
                    &format!("ramp_{deg:?}_step{s}"),
                    &room.floor,
                    [x0, room.y[0], zz - run / n as f64],
                    [x0 + 2.0, room.y[0] + rise * (s + 1) as f64 / n as f64, zz],
                    out,
                );
            }
        }
    }
    if let Some(heights) = &layout.steps_m {
        for (i, h) in heights.iter().enumerate() {
            push(
                &format!("step_{h:?}"),
                &room.floor,
                [2.0 + 3.0 * i as f64, room.y[0], 10.0],
                [3.0 + 3.0 * i as f64, room.y[0] + h, 11.5],
                out,
            );
        }
    }
    if let Some(heights) = &layout.vault_blocks_m {
        for (i, h) in heights.iter().enumerate() {
            push(
                &format!("vault_block_{h:?}"),
                "prop",
                [26.0 + 2.5 * i as f64, room.y[0], 2.0],
                [27.0 + 2.5 * i as f64, room.y[0] + h, 3.0],
                out,
            );
        }
    }
    // One door of each type is built by the generic door pass (see build_map);
    // here only the remaining testbox furniture.
    // One wall panel of every surface material at the panel thickness (12.6).
    if let Some(panels) = &layout.surface_panels {
        let t = panels.thickness_mm / 1000.0;
        if let Ok(text) = std::fs::read_to_string(root.join("data/surfaces.ron"))
            && let Ok(surfaces) = ron::from_str::<Vec<SurfaceEntry>>(&text)
        {
            for (i, s) in surfaces.iter().enumerate() {
                let z0 = 2.0 + 2.5 * i as f64;
                push(
                    &format!("panel_{}", s.id),
                    &s.id,
                    [room.x[0], room.y[0], z0],
                    [room.x[0] + t, room.y[0] + 2.0, z0 + 2.0],
                    out,
                );
            }
        }
    }
    if layout.two_storey_stair == Some(true) {
        flight(
            "two_storey_stair",
            &room.floor,
            &[36.0, 38.0],
            &[30.0, 36.0],
            16,
            room.y[0],
            3.0,
            out,
        );
    }
}

// ---------------------------------------------------------------- walkable

/// Prove map `id` can be walked through: flood-fill the floor surface grid
/// from the spawn rooms through door openings and stair steps; every room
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
    let is_solid = |p: [f64; 3]| {
        boxes
            .iter()
            .filter(|b| !b.name.starts_with("door_"))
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
            || b.name.starts_with("vault_block_")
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
    cells.retain(|c| {
        let p = point_of(*c);
        in_room(p).is_some() && !is_solid(p)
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

    // Start cells: spawn rooms (spawn_a/spawn_b/start tags), the spawn field,
    // else the first room.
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
    if let Some(spawn) = &layout.spawn {
        let c = cell_of([spawn.pos[0], spawn.pos[1], spawn.pos[2]]);
        if cells.contains(&c) && seen.insert(c) {
            queue.push(c);
        }
    }

    // Flood fill: horizontal steps across door openings, up stair steps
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
