//! SPEC.md 12.8 — geometry: `build` turns a validated layout into the
//! solids, portals and doors of `map.bin`; `check` returns every
//! violation the spec lists. One `cut_and_join` function serves floors,
//! ceilings and walls; the tolerance is 0.001 m.
#![forbid(unsafe_code)]

use ufg_core::data::{Layout, Room};

use crate::mapbin::{Axis, DoorBin, Layer, Part, Portal, PortalKind, Shape, Side, Solid};
use crate::props;

/// Tolerance for cut_and_join (SPEC.md 12.8).
const EPS: f64 = 0.001;
/// Shared wall thickness inside each room (SPEC.md 12.8).
const SHARED_M: f64 = 0.10;
/// Exterior wall thickness outside the room box (SPEC.md 12.8).
const EXTERIOR_M: f64 = 0.30;
/// Slab thickness under a floor (SPEC.md 12.1).
const SLAB_M: f64 = 0.40;
/// Default ceiling thickness (SPEC.md 12.8).
const CEILING_M: f64 = 0.30;
/// Railing height (SPEC.md 12.8).
const RAILING_M: f64 = 1.10;

/// The geometry of one map (SPEC.md 12.8).
#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub solids: Vec<Solid>,
    pub portals: Vec<Portal>,
    pub doors: Vec<DoorBin>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Default,
    Hole,
    Shared,
    /// A ceiling area under a room above: thickness `floor above − 0.40 − c`.
    Above(f64),
}

type Rect = (f64, f64, f64, f64);

/// Build the geometry of a layout. Layout f64 values are converted to
/// f32 once, here (SPEC.md 1.12).
pub fn build(l: &Layout) -> Result<Geometry, Vec<String>> {
    let room_idx = |id: &str| -> Result<usize, String> {
        l.rooms
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| format!("room {id:?} not found"))
    };
    let mut errors = Vec::new();
    let mut solids = Vec::new();

    // Floors: one slab per room, cut by the holes of this room.
    for (ri, r) in l.rooms.iter().enumerate() {
        let areas: Vec<(Rect, Kind)> = l
            .holes
            .iter()
            .filter(|h| h.room == r.id)
            .map(|h| ((h.x[0], h.x[1], h.z[0], h.z[1]), Kind::Hole))
            .collect();
        for (rect, _) in cut_and_join((r.x[0], r.x[1], r.z[0], r.z[1]), &areas) {
            solids.push(box_solid(
                [rect.0, rect.1],
                [rect.2, rect.3],
                [r.y[0] - SLAB_M, r.y[0]],
                &r.floor,
                Part::Floor,
                Layer::World,
                ri,
            ));
        }
    }

    // Ceilings: from the room ceiling upwards. Under a room above the
    // ceiling reaches the slab underside (thickness `floor above − 0.40 − c`);
    // where that is 0 the slab replaces the ceiling (hole).
    for (ri, r) in l.rooms.iter().enumerate() {
        let c = r.y[1];
        let mut areas: Vec<(Rect, Kind)> = Vec::new();
        for h in &l.holes {
            if h.below == r.id {
                areas.push(((h.x[0], h.x[1], h.z[0], h.z[1]), Kind::Hole));
            }
        }
        for o in &l.rooms {
            let gap = o.y[0] - c;
            if gap > EPS && gap <= 1.5 {
                let thickness = o.y[0] - SLAB_M - c;
                let kind = if thickness <= EPS {
                    Kind::Hole
                } else {
                    Kind::Above(thickness)
                };
                areas.push(((o.x[0], o.x[1], o.z[0], o.z[1]), kind));
            }
        }
        for (rect, kind) in cut_and_join((r.x[0], r.x[1], r.z[0], r.z[1]), &areas) {
            let thickness = match kind {
                Kind::Above(t) => t,
                _ => CEILING_M,
            };
            solids.push(box_solid(
                [rect.0, rect.1],
                [rect.2, rect.3],
                [c, c + thickness],
                &r.wall,
                Part::Ceiling,
                Layer::World,
                ri,
            ));
        }
    }

    // Walls, openings and window entries, one side at a time.
    for (ri, r) in l.rooms.iter().enumerate() {
        for side in [Side::West, Side::East, Side::North, Side::South] {
            build_side(l, r, ri, side, &mut solids);
        }
    }

    // Stairs: one box per step, from the room floor up to the step top.
    for f in &l.flights {
        let Some(r) = l.rooms.iter().find(|r| r.id == f.room) else {
            errors.push(format!("flight in room {:?} not found", f.room));
            continue;
        };
        let depth = (f.z[1] - f.z[0]) / f.steps as f64;
        let high_at_z0 = f.rises == "north";
        for i in 0..f.steps {
            let top = f.y[0] + (f.y[1] - f.y[0]) * (i as f64 + 1.0) / f.steps as f64;
            let (z0, z1) = if high_at_z0 {
                // Low end at the south end: step 0 band next to z1.
                (f.z[1] - depth * (i as f64 + 1.0), f.z[1] - depth * i as f64)
            } else {
                (f.z[0] + depth * i as f64, f.z[0] + depth * (i as f64 + 1.0))
            };
            solids.push(box_solid(
                [f.x[0], f.x[1]],
                [z0, z1],
                [r.y[0], top],
                &f.surface,
                Part::Stair,
                Layer::World,
                room_idx(&f.room).unwrap_or(0),
            ));
        }
    }

    // Platforms: from top minus thickness up to the top.
    for p in &l.platforms {
        let ri = room_idx(&p.room).unwrap_or(0);
        solids.push(box_solid(
            [p.x[0], p.x[1]],
            [p.z[0], p.z[1]],
            [p.top - p.thickness, p.top],
            &p.surface,
            Part::Platform,
            Layer::World,
            ri,
        ));
    }

    // Railings: 1.10 m high, PlayerClip, drawn.
    for r in &l.railings {
        let ri = room_idx(&r.room).unwrap_or(0);
        solids.push(box_solid(
            [r.x[0], r.x[1]],
            [r.z[0], r.z[1]],
            [r.y, r.y + RAILING_M],
            &r.surface,
            Part::Railing,
            Layer::PlayerClip,
            ri,
        ));
    }

    // Cover: the prop table gives the surface.
    for c in &l.cover {
        let ri = room_idx(&c.room).unwrap_or(0);
        match props::surface_of(&c.prop) {
            Ok(surface) => solids.push(box_solid(
                [c.x - c.w / 2.0, c.x + c.w / 2.0],
                [c.z - c.d / 2.0, c.z + c.d / 2.0],
                [l.rooms[ri].y[0], l.rooms[ri].y[0] + c.h],
                surface,
                Part::Cover,
                Layer::World,
                ri,
            )),
            Err(e) => errors.push(e),
        }
    }

    // Extra solids: one box or wedge per row.
    for s in &l.solids {
        let ri = 0;
        let min = [s.x[0] as f32, s.y[0] as f32, s.z[0] as f32];
        let max = [s.x[1] as f32, s.y[1] as f32, s.z[1] as f32];
        let shape = match s.shape.as_str() {
            "box" => Shape::Box { min, max },
            "wedge" => match s.high.as_deref() {
                Some("west") => Shape::Wedge {
                    min,
                    max,
                    high: Side::West,
                },
                Some("east") => Shape::Wedge {
                    min,
                    max,
                    high: Side::East,
                },
                Some("north") => Shape::Wedge {
                    min,
                    max,
                    high: Side::North,
                },
                Some("south") => Shape::Wedge {
                    min,
                    max,
                    high: Side::South,
                },
                Some(other) => {
                    errors.push(format!("solid {} has unknown high side {other:?}", s.id));
                    continue;
                }
                None => {
                    errors.push(format!("solid {} is a wedge without a high side", s.id));
                    continue;
                }
            },
            other => {
                errors.push(format!("solid {} has unknown shape {other:?}", s.id));
                continue;
            }
        };
        solids.push(Solid {
            shape,
            surface: surface_of(&s.surface),
            layer: Layer::World,
            part: Part::Extra,
            room: ri,
        });
    }

    let (portals, doors) = build_portals(l)?;
    if errors.is_empty() {
        Ok(Geometry {
            solids,
            portals,
            doors,
        })
    } else {
        Err(errors)
    }
}

/// Walls, facade openings and window entries of one room side.
fn build_side(l: &Layout, r: &Room, ri: usize, side: Side, solids: &mut Vec<Solid>) {
    let (s0, s1) = match side {
        Side::West | Side::East => (r.z[0], r.z[1]),
        Side::North | Side::South => (r.x[0], r.x[1]),
    };
    let rect = (s0, s1, r.y[0], r.y[1]);

    let mut areas: Vec<(Rect, Kind)> = Vec::new();
    // Door openings of this room in this plane.
    for d in &l.doors {
        if d.a != r.id && d.b != r.id {
            continue;
        }
        let on_side = match (d.axis.as_str(), side) {
            ("x", Side::West) => d.wall == r.x[0],
            ("x", Side::East) => d.wall == r.x[1],
            ("z", Side::North) => d.wall == r.z[0],
            ("z", Side::South) => d.wall == r.z[1],
            _ => false,
        };
        if on_side {
            let h = crate::door_height(d.width);
            areas.push((
                (d.at - d.width / 2.0, d.at + d.width / 2.0, d.y, d.y + h),
                Kind::Hole,
            ));
        }
    }
    // Facade openings and windows of this side: one Opening box each.
    let mut opening_areas: Vec<Rect> = Vec::new();
    for o in &l.openings {
        if o.room != r.id || side_name(&o.side) != Some(side) {
            continue;
        }
        for centre in &o.at {
            let area = (
                centre - o.width / 2.0,
                centre + o.width / 2.0,
                o.y[0],
                o.y[1],
            );
            areas.push((area, Kind::Hole));
            opening_areas.push(area);
        }
    }
    // Window entries stand in the exterior wall.
    for e in &l.entries {
        if e.room != r.id || e.kind != "window" {
            continue;
        }
        if entry_side(r, e.x, e.z) == Some(side) {
            // The window spans the wall's s axis: Z on west/east sides.
            let (s0, s1) = match side {
                Side::West | Side::East => (e.z - 0.7, e.z + 0.7),
                _ => (e.x - 0.7, e.x + 0.7),
            };
            let area = (s0, s1, r.y[0] + 0.9, r.y[0] + 2.1);
            areas.push((area, Kind::Hole));
            opening_areas.push(area);
        }
    }
    // Overlap with the opposite side of every other room in this plane.
    for o in &l.rooms {
        if o.id == r.id {
            continue;
        }
        let touching = match side {
            Side::West => o.x[1] == r.x[0],
            Side::East => o.x[0] == r.x[1],
            Side::North => o.z[1] == r.z[0],
            Side::South => o.z[0] == r.z[1],
        };
        if !touching {
            continue;
        }
        let (a0, a1) = if side == Side::West || side == Side::East {
            (o.z[0].max(r.z[0]), o.z[1].min(r.z[1]))
        } else {
            (o.x[0].max(r.x[0]), o.x[1].min(r.x[1]))
        };
        let (t0, t1) = (o.y[0].max(r.y[0]), o.y[1].min(r.y[1]));
        if a1 > a0 + EPS && t1 > t0 + EPS {
            areas.push(((a0, a1, t0, t1), Kind::Shared));
        }
    }

    // The wall itself, then one Opening box per hole outside the room.
    for (piece, kind) in cut_and_join(rect, &areas) {
        let (lo, hi) = match (kind, side) {
            (Kind::Shared, Side::West) => (r.x[0], r.x[0] + SHARED_M),
            (Kind::Shared, Side::East) => (r.x[1] - SHARED_M, r.x[1]),
            (Kind::Shared, Side::North) => (r.z[0], r.z[0] + SHARED_M),
            (Kind::Shared, Side::South) => (r.z[1] - SHARED_M, r.z[1]),
            (_, Side::West) => (r.x[0] - EXTERIOR_M, r.x[0]),
            (_, Side::East) => (r.x[1], r.x[1] + EXTERIOR_M),
            (_, Side::North) => (r.z[0] - EXTERIOR_M, r.z[0]),
            (_, Side::South) => (r.z[1], r.z[1] + EXTERIOR_M),
        };
        let solid = match side {
            Side::West | Side::East => box_solid(
                [lo, hi],
                [piece.0, piece.1],
                [piece.2, piece.3],
                &r.wall,
                Part::Wall,
                Layer::World,
                ri,
            ),
            _ => box_solid(
                [piece.0, piece.1],
                [lo, hi],
                [piece.2, piece.3],
                &r.wall,
                Part::Wall,
                Layer::World,
                ri,
            ),
        };
        solids.push(solid);
    }
    for area in &opening_areas {
        let (lo, hi) = match side {
            Side::West => (r.x[0] - EXTERIOR_M, r.x[0]),
            Side::East => (r.x[1], r.x[1] + EXTERIOR_M),
            Side::North => (r.z[0] - EXTERIOR_M, r.z[0]),
            Side::South => (r.z[1], r.z[1] + EXTERIOR_M),
        };
        let solid = match side {
            Side::West | Side::East => box_solid(
                [lo, hi],
                [area.0, area.1],
                [area.2, area.3],
                &r.wall,
                Part::Opening,
                Layer::PlayerClip,
                ri,
            ),
            _ => box_solid(
                [area.0, area.1],
                [lo, hi],
                [area.2, area.3],
                &r.wall,
                Part::Opening,
                Layer::PlayerClip,
                ri,
            ),
        };
        solids.push(solid);
    }
}

fn side_name(name: &str) -> Option<Side> {
    match name {
        "west" => Some(Side::West),
        "east" => Some(Side::East),
        "north" => Some(Side::North),
        "south" => Some(Side::South),
        _ => None,
    }
}

/// Which side of `r` the point (x, z) lies on, if any.
fn entry_side(r: &Room, x: f64, z: f64) -> Option<Side> {
    if (x == r.x[0] || x == r.x[1]) && z >= r.z[0] && z <= r.z[1] {
        return Some(if x == r.x[0] { Side::West } else { Side::East });
    }
    if (z == r.z[0] || z == r.z[1]) && x >= r.x[0] && x <= r.x[1] {
        return Some(if z == r.z[0] {
            Side::North
        } else {
            Side::South
        });
    }
    None
}

/// Portals: doors in table order, then one slab portal per hole
/// (SPEC.md 12.8). DoorBin per door; a same-room door gets no portal.
fn build_portals(l: &Layout) -> Result<(Vec<Portal>, Vec<DoorBin>), Vec<String>> {
    let room_idx = |id: &str| -> Result<usize, String> {
        l.rooms
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| format!("room {id:?} not found"))
    };
    let mut errors = Vec::new();
    let mut portals = Vec::new();
    let mut doors = Vec::new();
    let mut portal_of = std::collections::BTreeMap::new();
    for (di, d) in l.doors.iter().enumerate() {
        let h = crate::door_height(d.width);
        let height = h as f32;
        let width = d.width as f32;
        let axis = if d.axis == "x" { Axis::X } else { Axis::Z };
        let hinge = match d.axis.as_str() {
            "x" => [d.wall as f32, d.y as f32, (d.at - d.width / 2.0) as f32],
            _ => [(d.at - d.width / 2.0) as f32, d.y as f32, d.wall as f32],
        };
        if d.a != d.b {
            let (Ok(ai), Ok(bi)) = (room_idx(&d.a), room_idx(&d.b)) else {
                errors.push(format!("door {}: unknown rooms", d.id));
                continue;
            };
            let kind = if d.kind == "leaf" {
                PortalKind::Leaf { door: di as u8 }
            } else {
                PortalKind::Open
            };
            let (min, max) = match d.axis.as_str() {
                "x" => (
                    [d.wall as f32, (d.at - d.width / 2.0) as f32, d.y as f32],
                    [
                        d.wall as f32,
                        (d.at + d.width / 2.0) as f32,
                        (d.y + h) as f32,
                    ],
                ),
                _ => (
                    [(d.at - d.width / 2.0) as f32, d.wall as f32, d.y as f32],
                    [
                        (d.at + d.width / 2.0) as f32,
                        d.wall as f32,
                        (d.y + h) as f32,
                    ],
                ),
            };
            let idx = portals.len();
            portals.push(Portal {
                a: ai as u8,
                b: bi as u8,
                kind,
                min,
                max,
            });
            portal_of.insert(di, idx as u8);
        }
        doors.push(DoorBin {
            id: d.id.clone(),
            portal: portal_of.get(&di).copied().unwrap_or(255),
            leaf: d.kind == "leaf",
            axis,
            hinge,
            width,
            height,
            price: d.cost,
        });
    }
    for hole in &l.holes {
        let (Ok(ai), Ok(bi)) = (room_idx(&hole.below), room_idx(&hole.room)) else {
            errors.push(format!("hole {}: unknown rooms", hole.room));
            continue;
        };
        let floor = l.rooms[bi].y[0] as f32;
        portals.push(Portal {
            a: ai as u8,
            b: bi as u8,
            kind: PortalKind::Stair,
            min: [hole.x[0] as f32, floor, hole.z[0] as f32],
            max: [hole.x[1] as f32, floor, hole.z[1] as f32],
        });
    }
    if errors.is_empty() {
        Ok((portals, doors))
    } else {
        Err(errors)
    }
}

fn box_solid(
    x: [f64; 2],
    z: [f64; 2],
    y: [f64; 2],
    surface: &str,
    part: Part,
    layer: Layer,
    room: usize,
) -> Solid {
    Solid {
        shape: Shape::Box {
            min: [x[0] as f32, y[0] as f32, z[0] as f32],
            max: [x[1] as f32, y[1] as f32, z[1] as f32],
        },
        surface: surface_of(surface),
        layer,
        part,
        room: room as u8,
    }
}

fn surface_of(name: &str) -> u8 {
    crate::surface_of(name)
}

/// SPEC.md 12.8 — cut a rectangle by areas, five steps: collect
/// boundaries along both axes, classify every cell by the first area
/// containing it, merge neighbours, drop holes.
fn cut_and_join(rect: Rect, areas: &[(Rect, Kind)]) -> Vec<(Rect, Kind)> {
    let mut s_bounds: Vec<f64> = vec![rect.0, rect.1];
    for a in areas {
        for v in [a.0.0, a.0.1] {
            if v > rect.0 && v < rect.1 {
                s_bounds.push(v);
            }
        }
    }
    dedupe(&mut s_bounds);

    let mut columns: Vec<Vec<(Rect, Kind)>> = Vec::new();
    for i in 0..s_bounds.len() - 1 {
        let (sa, sb) = (s_bounds[i], s_bounds[i + 1]);
        let mut t_bounds: Vec<f64> = vec![rect.2, rect.3];
        for a in areas {
            if a.0.0 < sb - EPS && a.0.1 > sa + EPS {
                for v in [a.0.2, a.0.3] {
                    if v > rect.2 && v < rect.3 {
                        t_bounds.push(v);
                    }
                }
            }
        }
        dedupe(&mut t_bounds);
        let cs = (sa + sb) / 2.0;
        let mut cells: Vec<(Rect, Kind)> = Vec::new();
        for j in 0..t_bounds.len() - 1 {
            let (ta, tb) = (t_bounds[j], t_bounds[j + 1]);
            let ct = (ta + tb) / 2.0;
            let mut kind = Kind::Default;
            for a in areas {
                if a.0.0 <= cs && a.0.1 >= cs && a.0.2 <= ct && a.0.3 >= ct {
                    kind = a.1;
                    break;
                }
            }
            cells.push(((sa, sb, ta, tb), kind));
        }
        // Merge along t.
        let mut merged: Vec<(Rect, Kind)> = Vec::new();
        for c in cells {
            if let Some(last) = merged.last_mut()
                && last.1 == c.1
                && last.0.3 == c.0.2
            {
                last.0.3 = c.0.3;
                continue;
            }
            merged.push(c);
        }
        columns.push(merged);
    }
    // Merge columns with identical cell structure.
    let mut out: Vec<(Rect, Kind)> = Vec::new();
    for (ci, column) in columns.iter().enumerate() {
        let same = ci > 0
            && columns[ci - 1].len() == column.len()
            && columns[ci - 1]
                .iter()
                .zip(column.iter())
                .all(|(a, b)| a.1 == b.1 && a.0.2 == b.0.2 && a.0.3 == b.0.3);
        if same {
            // Every cell of the joined column gets wider, not only the last.
            let first = out.len() - column.len();
            for cell in &mut out[first..] {
                cell.0.1 = s_bounds[ci + 1];
            }
            continue;
        }
        out.extend(column.iter().copied());
    }
    out.retain(|(_, k)| *k != Kind::Hole);
    out
}

fn dedupe(v: &mut Vec<f64>) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup_by(|a, b| (*a - *b).abs() < EPS);
}

/// SPEC.md 12.8 — every check; all violations are returned.
pub fn check(l: &Layout, g: &Geometry) -> Vec<String> {
    let mut errors = Vec::new();
    sealed(l, g, &mut errors);
    doors_free(g, &mut errors);
    stairs_free(g, &mut errors);
    rooms_free(l, g, &mut errors);
    flat(g, &mut errors);
    cover_free(g, &mut errors);
    errors
}

fn bounds(s: &Solid) -> ([f32; 3], [f32; 3]) {
    match &s.shape {
        Shape::Box { min, max } => (*min, *max),
        Shape::Wedge { min, max, .. } => (*min, *max),
        Shape::Hull { points } => {
            let mut min = [f32::MAX; 3];
            let mut max = [f32::MIN; 3];
            for p in points {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            (min, max)
        }
    }
}

fn overlap(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3]), eps: f32) -> bool {
    (0..3).all(|i| a.1[i] > b.0[i] + eps && b.1[i] > a.0[i] + eps)
}

fn sealed(l: &Layout, g: &Geometry, errors: &mut Vec<String>) {
    let solids: Vec<([f32; 3], [f32; 3])> = g
        .solids
        .iter()
        .filter(|s| s.part != Part::Cover && s.part != Part::Extra)
        .map(bounds)
        .collect();
    for r in &l.rooms {
        let xs = grid(r.x);
        let zs = grid(r.z);
        for x in xs {
            for z in &zs {
                for d in directions(64) {
                    if !ray_hits(x, r.y[0] + 1.0, *z, d, &solids, 100.0) {
                        errors.push(format!(
                            "room {} is not sealed: ({x:.1}, {}, {z:.1}) in direction ({:.2}, {:.2}, {:.2}) misses every solid within 100 m",
                            r.id, r.y[0] + 1.0, d[0], d[1], d[2]
                        ));
                    }
                }
            }
        }
    }
}

fn grid(range: [f64; 2]) -> Vec<f64> {
    let lo = range[0] + 1.0;
    let hi = range[1] - 1.0;
    if hi < lo {
        return vec![(range[0] + range[1]) / 2.0];
    }
    let mut v = Vec::new();
    let mut x = lo;
    while x <= hi + EPS {
        v.push(x);
        x += 4.0;
    }
    v
}

/// 64 directions evenly spread over the sphere.
fn directions(n: usize) -> Vec<[f64; 3]> {
    let golden = std::f64::consts::PI * (3.0 - 5.0f64.sqrt());
    (0..n)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / n as f64;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let phi = golden * k as f64;
            [r * phi.cos(), z, r * phi.sin()]
        })
        .collect()
}

fn ray_hits(
    x: f64,
    y: f64,
    z: f64,
    d: [f64; 3],
    solids: &[([f32; 3], [f32; 3])],
    max: f64,
) -> bool {
    let o = [x, y, z];
    for b in solids {
        let mut t0 = 0.0f64;
        let mut t1 = max;
        let mut hit = true;
        for i in 0..3 {
            let (lo, hi) = (b.0[i] as f64, b.1[i] as f64);
            if d[i].abs() < 1e-12 {
                if o[i] < lo || o[i] > hi {
                    hit = false;
                    break;
                }
                continue;
            }
            let mut ta = (lo - o[i]) / d[i];
            let mut tb = (hi - o[i]) / d[i];
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
            if t0 > t1 {
                hit = false;
                break;
            }
        }
        if hit && t1 > 0.0 {
            return true;
        }
    }
    false
}

fn doors_free(g: &Geometry, errors: &mut Vec<String>) {
    for d in &g.doors {
        let h = d.height as f64;
        let w = d.width as f64;
        let (lo, hi) = match d.axis {
            Axis::X => (d.hinge[0] as f64 - 0.30, d.hinge[0] as f64 + 0.30),
            Axis::Z => (d.hinge[2] as f64 - 0.30, d.hinge[2] as f64 + 0.30),
        };
        let (a0, a1, t0, t1) = match d.axis {
            Axis::X => (lo, hi, d.hinge[2] as f64, d.hinge[2] as f64 + w),
            Axis::Z => (d.hinge[0] as f64, d.hinge[0] as f64 + w, lo, hi),
        };
        let probe = (
            [a0 as f32, d.hinge[1], t0 as f32],
            [a1 as f32, d.hinge[1] + h as f32, t1 as f32],
        );
        for s in &g.solids {
            if overlap(probe, bounds(s), 0.001) {
                errors.push(format!("door {} is blocked by a {:?} solid", d.id, s.part));
            }
        }
    }
}

type BBox = ([f32; 3], [f32; 3]);

fn stairs_free(g: &Geometry, errors: &mut Vec<String>) {
    let stairs: Vec<(usize, BBox)> = g
        .solids
        .iter()
        .enumerate()
        .filter(|(_, s)| s.part == Part::Stair)
        .map(|(i, s)| (i, bounds(s)))
        .collect();
    for (si, (min, max)) in &stairs {
        let cx = (min[0] + max[0]) / 2.0;
        let cz = (min[2] + max[2]) / 2.0;
        let run = (max[2] - min[2]) < (max[0] - min[0]);
        let (x0, x1) = if run {
            (cx - 0.30, cx + 0.30)
        } else {
            (cx - 0.05, cx + 0.05)
        };
        let (z0, z1) = if run {
            (cz - 0.05, cz + 0.05)
        } else {
            (cz - 0.30, cz + 0.30)
        };
        let probe = ([x0, max[1] + 0.36, z0], [x1, max[1] + 1.80, z1]);
        for (oi, other) in &stairs {
            if oi != si && overlap(probe, *other, 0.0) {
                errors.push("stairs are not free: a step box blocks another step".to_owned());
            }
        }
        for s in &g.solids {
            if s.part != Part::Stair && overlap(probe, bounds(s), 0.0) {
                errors.push(format!(
                    "stairs are not free: a {:?} solid blocks a step",
                    s.part
                ));
            }
        }
    }
}

fn rooms_free(l: &Layout, g: &Geometry, errors: &mut Vec<String>) {
    for r in &l.rooms {
        let room = (
            [r.x[0] as f32, r.y[0] as f32, r.z[0] as f32],
            [r.x[1] as f32, r.y[1] as f32, r.z[1] as f32],
        );
        for s in &g.solids {
            if !matches!(
                s.part,
                Part::Floor | Part::Ceiling | Part::Wall | Part::Opening
            ) {
                continue;
            }
            // Penetration into the room box: the thinnest side of the
            // intersection is how deep the solid reaches into the room.
            let b = bounds(s);
            let reach = (0..3)
                .map(|i| (b.1[i].min(room.1[i]) - b.0[i].max(room.0[i])).max(0.0))
                .fold(f32::MAX, f32::min);
            if reach > 0.10 + 0.001 {
                errors.push(format!(
                    "room {} is not free: a {:?} solid reaches {:.2} m into it",
                    r.id, s.part, reach
                ));
            }
        }
    }
}

fn flat(g: &Geometry, errors: &mut Vec<String>) {
    for s in &g.solids {
        let (min, max) = bounds(s);
        for i in 0..3 {
            if max[i] - min[i] <= 0.001 {
                errors.push(format!("a {:?} solid is flat on axis {i}", s.part));
            }
        }
    }
}

fn cover_free(g: &Geometry, errors: &mut Vec<String>) {
    let covers: Vec<(usize, [f32; 3], [f32; 3])> = g
        .solids
        .iter()
        .enumerate()
        .filter(|(_, s)| s.part == Part::Cover)
        .map(|(i, s)| {
            let (min, max) = bounds(s);
            (i, min, max)
        })
        .collect();
    for (ci, cmin, cmax) in &covers {
        for (cj, omin, omax) in &covers {
            if ci == cj {
                continue;
            }
            let ov = (0..3)
                .map(|i| (cmax[i].min(omax[i]) - cmin[i].max(omin[i])).max(0.0))
                .collect::<Vec<f32>>();
            if ov.iter().all(|&x| x > 0.001)
                && ov.iter().copied().fold(f32::MAX, f32::min) > 0.01 + 0.001
            {
                errors.push(format!(
                    "cover {} overlaps cover {} by {:.2} m",
                    ci,
                    cj,
                    ov.iter().copied().fold(f32::MAX, f32::min)
                ));
            }
        }
        for s in &g.solids {
            if matches!(s.part, Part::Wall | Part::Stair | Part::Platform) {
                let b = bounds(s);
                let ov = (0..3)
                    .map(|i| (b.1[i].min(cmax[i]) - b.0[i].max(cmin[i])).max(0.0))
                    .collect::<Vec<f32>>();
                if ov.iter().all(|&x| x > 0.001)
                    && ov.iter().copied().fold(f32::MAX, f32::min) > 0.01 + 0.001
                {
                    errors.push(format!(
                        "cover {} overlaps a {:?} solid by {:.2} m",
                        ci,
                        s.part,
                        ov.iter().copied().fold(f32::MAX, f32::min)
                    ));
                }
            }
        }
    }
}
