//! Bug #57 — the drawn meshes of the greybox `.glb`: every room has a
//! ceiling it can see, and no two triangles of different meshes fight in the
//! same plane. Tests read the real triangles of the `.glb` (15.7).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use ufg_map::greybox;

const MAPS: [&str; 5] = ["depot", "range", "testbox", "tower", "ward"];

/// One triangle of one mesh, in world coordinates.
struct Tri {
    mesh: usize,
    p: [[f32; 3]; 3],
    normal: [f32; 3],
}

/// The real triangles of the greybox `.glb` of one map, in world
/// coordinates (node translation added), and the name of every mesh.
fn triangles(map: &str) -> (Vec<Tri>, Vec<String>) {
    let gb = greybox::build(map).expect("greybox build");
    let glb = gb.glb;
    assert_eq!(&glb[0..4], b"glTF");
    let mut json = Value::Null;
    let mut bin = Vec::new();
    let mut off = 12;
    while off + 8 <= glb.len() {
        let len = u32::from_le_bytes(glb[off..off + 4].try_into().unwrap()) as usize;
        let kind = &glb[off + 4..off + 8];
        let body = &glb[off + 8..off + 8 + len];
        if kind == b"JSON" {
            json = serde_json::from_slice(body).expect("JSON chunk");
        } else if kind == b"BIN\0" {
            bin = body.to_vec();
        }
        off += 8 + len;
    }
    let accessors = json["accessors"].as_array().unwrap().clone();
    let views = json["bufferViews"].as_array().unwrap().clone();
    let nodes = json["nodes"].as_array().unwrap().clone();
    let meshes = json["meshes"].as_array().unwrap().clone();

    let f32_accessor = |acc: &Value| -> Vec<f32> {
        let v = &views[acc["bufferView"].as_u64().unwrap() as usize];
        let start = v["byteOffset"].as_u64().unwrap() as usize;
        let end = start + v["byteLength"].as_u64().unwrap() as usize;
        bin[start..end]
            .chunks(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };
    let u32_accessor = |acc: &Value| -> Vec<u32> {
        let v = &views[acc["bufferView"].as_u64().unwrap() as usize];
        let start = v["byteOffset"].as_u64().unwrap() as usize;
        let end = start + v["byteLength"].as_u64().unwrap() as usize;
        bin[start..end]
            .chunks(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };

    let mut tris: Vec<Tri> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for (mi, mesh) in meshes.iter().enumerate() {
        let prim = &mesh["primitives"][0];
        let pos =
            f32_accessor(&accessors[prim["attributes"]["POSITION"].as_u64().unwrap() as usize]);
        let nrm = f32_accessor(&accessors[prim["attributes"]["NORMAL"].as_u64().unwrap() as usize]);
        let idx = u32_accessor(&accessors[prim["indices"].as_u64().unwrap() as usize]);
        let node = nodes.iter().find(|n| n["mesh"].as_u64() == Some(mi as u64));
        let translation = node
            .and_then(|n| n["translation"].as_array())
            .map(|t| {
                [
                    t[0].as_f64().unwrap() as f32,
                    t[1].as_f64().unwrap() as f32,
                    t[2].as_f64().unwrap() as f32,
                ]
            })
            .unwrap_or([0.0; 3]);
        names.push(
            node.and_then(|n| n["name"].as_str())
                .unwrap_or("?")
                .to_string(),
        );
        for t in idx.chunks(3) {
            let p = |k: usize| {
                [
                    pos[k * 3] + translation[0],
                    pos[k * 3 + 1] + translation[1],
                    pos[k * 3 + 2] + translation[2],
                ]
            };
            tris.push(Tri {
                mesh: mi,
                p: [p(t[0] as usize), p(t[1] as usize), p(t[2] as usize)],
                normal: [
                    nrm[t[0] as usize * 3],
                    nrm[t[0] as usize * 3 + 1],
                    nrm[t[0] as usize * 3 + 2],
                ],
            });
        }
    }
    (tris, names)
}

/// Bug #57 test 1: every room of every map has a ceiling. From points on a
/// 1 m grid, 0.5 m from the walls and 1.0 m above the floor, a ray straight
/// up hits a triangle that faces down (of the room's own meshes). Points
/// below a row of `holes` are left out.
#[test]
fn every_room_sees_a_ceiling() {
    for map in MAPS {
        let layout = ufg_map::load(map).expect("load");
        let (tris, names) = triangles(map);
        for room in &layout.rooms {
            let prefix = format!("{}__", room.id);
            let own: Vec<&Tri> = tris
                .iter()
                .filter(|t| names[t.mesh].starts_with(&prefix))
                .collect();
            let holes: Vec<_> = layout.holes.iter().filter(|h| h.below == room.id).collect();
            let mut x = room.x[0] as f32 + 0.5;
            while x <= room.x[1] as f32 - 0.5 {
                let mut z = room.z[0] as f32 + 0.5;
                while z <= room.z[1] as f32 - 0.5 {
                    let under_hole = holes.iter().any(|h| {
                        x > h.x[0] as f32
                            && x < h.x[1] as f32
                            && z > h.z[0] as f32
                            && z < h.z[1] as f32
                    });
                    if !under_hole {
                        let y = room.y[0] as f32 + 1.0;
                        let hit = own.iter().filter_map(|t| {
                            if t.normal[1] > -0.99 || t.p[0][1] <= y {
                                return None;
                            }
                            point_in_tri_xz(x, z, t)?;
                            Some(t.p[0][1])
                        });
                        let best = hit.fold(f32::MAX, |m, y2| m.min(y2));
                        assert!(
                            best < f32::MAX,
                            "{map} room {} at ({x}, {z}): no downward triangle above",
                            room.id
                        );
                    }
                    z += 1.0;
                }
                x += 1.0;
            }
        }
    }
}

/// Barycentric containment of (x, z) in a triangle projected to XZ.
fn point_in_tri_xz(x: f32, z: f32, t: &Tri) -> Option<()> {
    let a = t.p[0];
    let b = t.p[1];
    let c = t.p[2];
    let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
    if d.abs() < 1e-9 {
        return None;
    }
    let v = (b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2]);
    let w = (c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2]);
    let u = 1.0 - (v + w) / d;
    if u >= -1e-4 && v / d >= -1e-4 && w / d >= -1e-4 {
        Some(())
    } else {
        None
    }
}

/// Bug #57 test 2: no two triangles of different meshes lie in the same
/// plane, face the same direction and overlap by more than 0.01 m2. The
/// shadow proxy duplicates every face on purpose and is left out.
#[test]
fn no_two_meshes_fight_in_one_plane() {
    for map in MAPS {
        let (tris, names) = triangles(map);
        // Group by (direction, plane offset).
        let mut groups: Vec<((i32, i32), f32, Vec<usize>)> = Vec::new();
        for (ti, t) in tris.iter().enumerate() {
            if names[t.mesh] == "shadow_proxy" {
                continue;
            }
            let (dir, offset) = plane_of(t);
            match groups
                .iter_mut()
                .find(|(d, o, _)| *d == dir && *o == offset)
            {
                Some((_, _, list)) => list.push(ti),
                None => groups.push((dir, offset, vec![ti])),
            }
        }
        for (_, offset, list) in &groups {
            for i in 0..list.len() {
                for j in i + 1..list.len() {
                    let (a, b) = (&tris[list[i]], &tris[list[j]]);
                    if a.mesh == b.mesh {
                        continue;
                    }
                    let area = overlap_area(a, b);
                    assert!(
                        area <= 0.01,
                        "{map}: meshes {} and {} overlap by {area:.4} m2 in plane {offset}: {:?} {:?} {:?}",
                        names[a.mesh],
                        names[b.mesh],
                        a.p,
                        b.p,
                        a.normal
                    );
                }
            }
        }
    }
}

/// The plane of an axis-aligned triangle: its dominant axis and sign, and
/// the offset of the plane rounded to 1 mm so equal planes compare equal.
fn plane_of(t: &Tri) -> ((i32, i32), f32) {
    let n = t.normal;
    let (axis, sign) = if n[0].abs() > 0.99 {
        (0, (n[0] > 0.0) as i32)
    } else if n[1].abs() > 0.99 {
        (1, (n[1] > 0.0) as i32)
    } else {
        (2, (n[2] > 0.0) as i32)
    };
    let offset = match axis {
        0 => t.p[0][0],
        1 => t.p[0][1],
        _ => t.p[0][2],
    };
    ((axis, sign), (offset * 1000.0).round() / 1000.0)
}

/// The overlap area of two coplanar triangles, clipped in 2D
/// (Sutherland-Hodgman).
fn overlap_area(a: &Tri, b: &Tri) -> f32 {
    let (ax, ay) = match plane_of(a).0.0 {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let proj = |t: &Tri| -> Vec<[f32; 2]> { t.p.iter().map(|p| [p[ax], p[ay]]).collect() };
    let pa = proj(a);
    let pb = proj(b);
    let mut poly = pa.clone();
    for i in 0..3 {
        if poly.is_empty() {
            return 0.0;
        }
        let c0 = pb[i];
        let c1 = pb[(i + 1) % 3];
        let side = |p: [f32; 2]| -> f32 {
            (c1[0] - c0[0]) * (p[1] - c0[1]) - (c1[1] - c0[1]) * (p[0] - c0[0])
        };
        let mut out: Vec<[f32; 2]> = Vec::new();
        for k in 0..poly.len() {
            let cur = poly[k];
            let nxt = poly[(k + 1) % poly.len()];
            let sc = side(cur);
            let sn = side(nxt);
            if sc >= 0.0 {
                out.push(cur);
            }
            if (sc >= 0.0 && sn < 0.0) || (sc < 0.0 && sn >= 0.0) {
                let t = sc / (sc - sn);
                out.push([
                    cur[0] + t * (nxt[0] - cur[0]),
                    cur[1] + t * (nxt[1] - cur[1]),
                ]);
            }
        }
        poly = out;
    }
    if poly.len() < 3 {
        return 0.0;
    }
    let mut area = 0.0;
    for k in 0..poly.len() {
        let a0 = poly[k];
        let b0 = poly[(k + 1) % poly.len()];
        area += a0[0] * b0[1] - b0[0] * a0[1];
    }
    area.abs() / 2.0
}

/// A solid box as `(min, max)`, or `None` for wedges and hulls.
type SolidBox = Option<([f32; 3], [f32; 3])>;

/// Where a ray enters a box: distance and axis. `None` when it misses or
/// starts inside.
fn enter_box(o: [f32; 3], d: [f32; 3], min: [f32; 3], max: [f32; 3]) -> Option<(f32, usize)> {
    let (mut near, mut far, mut axis) = (f32::MIN, f32::MAX, 0);
    for i in 0..3 {
        let (a, b) = ((min[i] - o[i]) / d[i], (max[i] - o[i]) / d[i]);
        if a.min(b) > near {
            (near, axis) = (a.min(b), i);
        }
        far = far.min(a.max(b));
    }
    (near > 0.0 && near < far).then_some((near, axis))
}

/// Everything solid is drawn: rays from points inside every room, in 96
/// directions. Where a ray first meets a solid box, a triangle that faces
/// the ray lies within 3 mm of that face, in a mesh of the room it looks into. A missing jamb, wall end or
/// ceiling is a hole in the picture.
#[test]
fn everything_solid_is_drawn() {
    let mut errors: Vec<String> = Vec::new();
    for map in MAPS {
        let layout = ufg_map::load(map).expect("load");
        let geometry = ufg_map::geometry::build(&layout).expect("geometry");
        let (tris, names) = triangles(map);
        let tris: Vec<&Tri> = tris
            .iter()
            .filter(|t| names[t.mesh] != "shadow_proxy" && !names[t.mesh].starts_with("door_"))
            .collect();
        let solids: Vec<(&ufg_map::mapbin::Solid, SolidBox, [[f32; 3]; 2])> = geometry
            .solids
            .iter()
            .filter(|s| s.part != ufg_map::mapbin::Part::Opening)
            .map(|s| match &s.shape {
                ufg_map::mapbin::Shape::Box { min, max } => (s, Some((*min, *max)), [*min, *max]),
                ufg_map::mapbin::Shape::Wedge { min, max, .. } => (s, None, [*min, *max]),
                ufg_map::mapbin::Shape::Hull { points } => {
                    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
                    for p in points {
                        for i in 0..3 {
                            min[i] = min[i].min(p[i]);
                            max[i] = max[i].max(p[i]);
                        }
                    }
                    (s, None, [min, max])
                }
            })
            .collect();
        let (mut rays, mut holes) = (0, 0);
        for room in &layout.rooms {
            let [w, l] = [room.x[1] - room.x[0], room.z[1] - room.z[0]].map(|v| v as f32);
            for step in 0..24 {
                // Spread points and directions evenly (golden ratio steps).
                let s = step as f32 + 0.5;
                let o = [
                    room.x[0] as f32 + 0.2 + (w - 0.4) * (s * 0.618_034).fract(),
                    room.y[0] as f32 + if step % 2 == 0 { 0.4 } else { 1.6 },
                    room.z[0] as f32 + 0.2 + (l - 0.4) * (s / 24.0),
                ];
                if solids
                    .iter()
                    .any(|(_, _, [a, b])| (0..3).all(|i| o[i] > a[i] - 0.01 && o[i] < b[i] + 0.01))
                {
                    continue;
                }
                for k in 0..96 {
                    let k = k as f32 + 0.5;
                    let up = 1.0 - k / 48.0;
                    let turn = k * 2.399_963 + s;
                    let flat = (1.0 - up * up).sqrt();
                    let d = [flat * turn.cos(), up, flat * turn.sin()];
                    let first = solids
                        .iter()
                        .filter_map(|(s, exact, [a, b])| {
                            enter_box(o, d, *a, *b).map(|h| (h, *s, exact.is_some()))
                        })
                        .min_by(|a, b| a.0.0.total_cmp(&b.0.0));
                    let Some(((t, axis), solid, true)) = first else {
                        continue;
                    };
                    rays += 1;
                    let hit = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
                    // 6.7 can hide every room but the one the face looks into:
                    // that room's own mesh must have the face.
                    let mut front = hit;
                    front[axis] -= 0.01 * d[axis].signum();
                    let looks_into = layout.rooms.iter().find(|r| {
                        [r.x, r.y, r.z]
                            .iter()
                            .zip(front)
                            .all(|(range, v)| v > range[0] as f32 && v < range[1] as f32)
                    });
                    let prefix = looks_into.map_or(String::new(), |r| format!("{}__", r.id));
                    let drawn = tris.iter().any(|tri| {
                        names[tri.mesh].starts_with(&prefix)
                            && tri.normal[axis] * d[axis].signum() < -0.99
                            && (tri.p[0][axis] - hit[axis]).abs() < 0.003
                            && in_triangle(o, d, tri)
                    });
                    if !drawn {
                        holes += 1;
                        if holes <= 5 {
                            errors.push(format!(
                                "{map} {}: {:?} of {} not drawn at {hit:.2?}, axis {axis}",
                                room.id, solid.part, layout.rooms[solid.room as usize].id
                            ));
                        }
                    }
                }
            }
        }
        assert!(rays > 1000, "{map}: only {rays} rays");
        if holes > 0 {
            errors.push(format!("{map}: {holes} of {rays} rays see a hole"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// Does the ray from `o` along `d` cross the triangle?
fn in_triangle(o: [f32; 3], d: [f32; 3], t: &Tri) -> bool {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (e1, e2, s) = (sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]), sub(o, t.p[0]));
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-9 {
        return false;
    }
    let u = dot(s, h) / det;
    let v = dot(d, cross(s, e1)) / det;
    u >= -1e-3 && v >= -1e-3 && u + v <= 1.001
}

/// The leaves of every door fill its opening when closed, side by side.
#[test]
fn closed_leaves_fill_the_opening() {
    for map in MAPS {
        let layout = ufg_map::load(map).expect("load");
        let geometry = ufg_map::geometry::build(&layout).expect("geometry");
        let (tris, names) = triangles(map);
        for door in geometry.doors.iter().filter(|d| d.leaf) {
            let (along, start) = match door.axis {
                ufg_map::mapbin::Axis::X => (2, door.hinge[2]),
                ufg_map::mapbin::Axis::Z => (0, door.hinge[0]),
            };
            let count = if door.width >= 2.0 { 2 } else { 1 };
            let width = door.width / count as f32;
            for leaf in 0..count {
                let name = format!("door_{}_{leaf}", door.id);
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for t in tris.iter().filter(|t| names[t.mesh] == name) {
                    for p in &t.p {
                        (lo, hi) = (lo.min(p[along]), hi.max(p[along]));
                    }
                }
                let want = start + width * leaf as f32;
                assert!(
                    (lo - want).abs() < 0.002 && (hi - want - width).abs() < 0.002,
                    "{map} {name}: from {lo} to {hi}, want {want} to {}",
                    want + width
                );
            }
        }
    }
}
