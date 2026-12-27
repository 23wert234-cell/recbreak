//! ufg_map — layout format loading and validation (SPEC.md 12).
//!
//! The layout file `data/maps/<id>.layout.ron` is the single source for
//! rooms, doors, markers and wall collision (SPEC.md 12.1). `validate`
//! enforces the geometry rules: rooms do not overlap, every door lies on
//! the shared wall of its two rooms with a legal height, no cover box
//! lies within 1.0 m of a door centre, and every room is reachable
//! through doors.
#![forbid(unsafe_code)]

pub use ufg_core::data::{Cover, Door, Layout, Room};

pub mod geometry;
pub mod glb;
pub mod greybox;
pub mod mapbin;
pub mod props;

/// The surface table of SPEC.md 5.5, in file order. The u8 of a surface
/// is its row here (SPEC.md 1.12).
pub const SURFACES: &[&str] = &[
    "concrete",
    "brick",
    "drywall",
    "tile",
    "wood",
    "metal_sheet",
    "metal",
    "glass",
    "plastic",
    "carpet",
    "fabric",
    "dirt",
    "flesh",
];

/// The u8 index of a surface (SPEC.md 1.12); 255 means no value.
pub fn surface_of(name: &str) -> u8 {
    SURFACES
        .iter()
        .position(|s| *s == name)
        .map(|i| i as u8)
        .unwrap_or(255)
}

use ufg_core::data::{DataError, Section};

/// A layout name that does not exist is its own error.
fn unknown_map(id: &str) -> DataError {
    DataError {
        file: format!("{id}.layout.ron"),
        line: 0,
        rule: "map id must be depot, tower, ward, range or testbox (SPEC.md 12.1)".to_owned(),
    }
}

/// SPEC.md 12.1 — wall thickness, centred on the shared room boundary.
pub const WALL_THICKNESS_M: f64 = 0.20;
/// SPEC.md 12.1 — exterior walls, placed outside the room box.
pub const EXTERIOR_WALL_THICKNESS_M: f64 = 0.30;
/// SPEC.md 12.1 — slab thickness between floors.
pub const SLAB_THICKNESS_M: f64 = 0.40;
/// SPEC.md 12.1 — no cover box lies within 1.0 m of a door centre.
pub const DOOR_CLEARANCE_M: f64 = 1.0;

/// SPEC.md 12.1 — door height: 2.1 m below 2.0 m width, 2.8 m at or above.
pub fn door_height(width_m: f64) -> f64 {
    if width_m < 2.0 { 2.1 } else { 2.8 }
}

/// The five map layouts of SPEC.md 12.2–12.6, parsed and validated.
pub fn load(id: &str) -> Result<Layout, DataError> {
    let text = match id {
        "depot" => ufg_core::data::DEPOT_RON,
        "tower" => ufg_core::data::TOWER_RON,
        "ward" => ufg_core::data::WARD_RON,
        "range" => ufg_core::data::RANGE_RON,
        "testbox" => ufg_core::data::TESTBOX_RON,
        other => return Err(unknown_map(other)),
    };
    match ufg_core::data::parse_file(id, text)? {
        Section::Layout(layout) => Ok(layout),
        _ => Err(unknown_map(id)),
    }
}

/// SPEC.md 12 — validate one layout; every violation is reported.
pub fn validate(l: &Layout) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    overlap_errors(l, &mut errors);
    for d in &l.doors {
        door_errors(l, d, &mut errors);
    }
    clearance_errors(l, &mut errors);
    reachability_errors(l, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn room<'a>(l: &'a Layout, id: &str) -> Option<&'a Room> {
    l.rooms.iter().find(|r| r.id == id)
}

/// SPEC.md 12.1 — every point a player can stand on belongs to exactly
/// one room: no two rooms overlap (touching faces are fine).
fn overlap_errors(l: &Layout, errors: &mut Vec<String>) {
    for (i, a) in l.rooms.iter().enumerate() {
        for b in &l.rooms[i + 1..] {
            let x = a.x[0].max(b.x[0]) < a.x[1].min(b.x[1]);
            let z = a.z[0].max(b.z[0]) < a.z[1].min(b.z[1]);
            let y = a.y[0].max(b.y[0]) < a.y[1].min(b.y[1]);
            if x && z && y {
                errors.push(format!(
                    "rooms {} and {} overlap (SPEC.md 12.1)",
                    a.id, b.id
                ));
            }
        }
    }
}

/// SPEC.md 12.1 — a door sits on the shared wall of rooms a and b, its
/// floor inside both rooms, and its height legal in both.
fn door_errors(l: &Layout, d: &Door, errors: &mut Vec<String>) {
    let (Some(a), Some(b)) = (room(l, &d.a), room(l, &d.b)) else {
        errors.push(format!(
            "door {}: rooms {} and {} do not exist",
            d.id, d.a, d.b
        ));
        return;
    };
    let (lo, hi) = match d.axis.as_str() {
        "x" => (a.x.as_slice(), b.x.as_slice()),
        "z" => (a.z.as_slice(), b.z.as_slice()),
        other => {
            errors.push(format!("door {}: unknown axis {other:?}", d.id));
            return;
        }
    };
    if d.a == d.b {
        // 12.6: a door between a room and itself stands in a free wall.
        // There is no shared wall to sit on and no overlap to fit into,
        // so only the height check applies.
        let height = door_height(d.width);
        if d.y < a.y[0] || d.y + height > a.y[1] {
            errors.push(format!(
                "door {}: floor {} with height {} does not fit room {} ({}..{})",
                d.id, d.y, height, a.id, a.y[0], a.y[1]
            ));
        }
        return;
    }
    let on_boundary = (lo[1] == d.wall && hi[0] == d.wall) || (lo[0] == d.wall && hi[1] == d.wall);
    if !on_boundary {
        errors.push(format!(
            "door {}: {}={} is not the shared wall of {} and {}",
            d.id, d.axis, d.wall, d.a, d.b
        ));
    }
    // The door opening must fit inside the overlap of the two rooms along
    // the other horizontal axis.
    let (za, zb) = if d.axis == "x" {
        (a.z.as_slice(), b.z.as_slice())
    } else {
        (a.x.as_slice(), b.x.as_slice())
    };
    let overlap_lo = za[0].max(zb[0]);
    let overlap_hi = za[1].min(zb[1]);
    if d.at - d.width / 2.0 < overlap_lo || d.at + d.width / 2.0 > overlap_hi {
        errors.push(format!(
            "door {}: opening {}..{} leaves {}..{}",
            d.id,
            d.at - d.width / 2.0,
            d.at + d.width / 2.0,
            overlap_lo,
            overlap_hi
        ));
    }
    // The floor must lie in both rooms and the door height must fit both.
    let height = door_height(d.width);
    for r in [a, b] {
        if d.y < r.y[0] || d.y + height > r.y[1] {
            errors.push(format!(
                "door {}: floor {} with height {} does not fit room {} ({}..{})",
                d.id, d.y, height, r.id, r.y[0], r.y[1]
            ));
        }
    }
}

/// SPEC.md 12.1 — no cover box lies within 1.0 m of a door centre.
/// `X`/`Z` are the box centre (the depot plan confirms it); boxes stand
/// on the room floor.
fn clearance_errors(l: &Layout, errors: &mut Vec<String>) {
    for c in &l.cover {
        for d in &l.doors {
            let centre = door_centre(l, d);
            let (Some(centre), Some(r)) = (centre, room(l, &c.room)) else {
                continue;
            };
            let dx = box_distance(centre[0], c.x - c.w / 2.0, c.x + c.w / 2.0);
            let dz = box_distance(centre[1], c.z - c.d / 2.0, c.z + c.d / 2.0);
            let dy = box_distance(centre[2], r.y[0], r.y[0] + c.h);
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist < DOOR_CLEARANCE_M {
                errors.push(format!(
                    "cover {} in {}: {} m from door {} centre, at least {} m (SPEC.md 12.1)",
                    c.prop, c.room, dist, d.id, DOOR_CLEARANCE_M
                ));
            }
        }
    }
}

/// Distance from `point` to the interval `[lo, hi]` on one axis.
fn box_distance(point: f64, lo: f64, hi: f64) -> f64 {
    if point < lo {
        lo - point
    } else if point > hi {
        point - hi
    } else {
        0.0
    }
}

/// The 3D centre of a door opening.
fn door_centre(l: &Layout, d: &Door) -> Option<[f64; 3]> {
    let _ = room(l, &d.a)?;
    let _ = room(l, &d.b)?;
    match d.axis.as_str() {
        "x" => Some([d.wall, d.at, d.y]),
        "z" => Some([d.at, d.wall, d.y]),
        _ => None,
    }
}

/// Every room must be reachable from the first room through doors.
fn reachability_errors(l: &Layout, errors: &mut Vec<String>) {
    let Some(first) = l.rooms.first() else {
        return;
    };
    let mut seen = vec![first.id.clone()];
    let mut frontier = vec![first.id.clone()];
    while let Some(id) = frontier.pop() {
        for d in &l.doors {
            let next = if d.a == id {
                &d.b
            } else if d.b == id {
                &d.a
            } else {
                continue;
            };
            if !seen.contains(next) {
                seen.push(next.clone());
                frontier.push(next.clone());
            }
        }
    }
    for r in &l.rooms {
        if !seen.contains(&r.id) {
            errors.push(format!(
                "room {} is not reachable through doors (SPEC.md 12.1)",
                r.id
            ));
        }
    }
}
