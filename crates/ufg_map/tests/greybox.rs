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
                        "{map}: meshes {} and {} overlap by {area:.4} m2 in plane {offset}",
                        names[a.mesh],
                        names[b.mesh]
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
