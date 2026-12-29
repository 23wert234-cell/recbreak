//! Bug #46 tests: every cooked .glb has outward-facing triangles and unit
//! normals in every mesh of all five maps, and every spawn point faces the
//! nearest door centre (SPEC.md 1.12, 12.9).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ufg_cook::cook::{Kind, Quality};

const MAPS: [&str; 5] = ["depot", "tower", "ward", "range", "testbox"];

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_out() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ufg-cook-bug46-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Cooks all maps to a temp dir and checks every mesh of every .glb:
/// every index below the vertex count, every triangle facing outward
/// (dot(cross(p1-p0, p2-p0), normal) > 0) and every normal unit length.
#[test]
fn every_map_glb_has_outward_triangles_and_unit_normals() {
    let out = temp_out();
    ufg_cook::cook::run(&Kind::Map, None, &Quality::Final, &data_dir(), &out).expect("cook maps");

    for id in MAPS {
        let glb_path = out.join("maps").join(id).join("rooms.glb");
        let bytes = std::fs::read(&glb_path).expect("read rooms.glb");
        let (document, buffers, _images) = gltf::import_slice(&bytes).expect("parse glb");
        for mesh in document.meshes() {
            for prim in mesh.primitives() {
                let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d[..]));
                let positions: Vec<[f32; 3]> =
                    reader.read_positions().expect("positions").collect();
                let normals: Vec<[f32; 3]> = reader.read_normals().expect("normals").collect();
                let indices: Vec<u32> =
                    reader.read_indices().expect("indices").into_u32().collect();

                for i in &indices {
                    assert!(
                        (*i as usize) < positions.len(),
                        "{id} {:?} index {i} beyond {} vertices",
                        mesh.name(),
                        positions.len()
                    );
                }
                for t in indices.chunks(3) {
                    let p = |k: usize| positions[t[k] as usize];
                    let n = normals[t[0] as usize];
                    let u: [f32; 3] = [p(1)[0] - p(0)[0], p(1)[1] - p(0)[1], p(1)[2] - p(0)[2]];
                    let v: [f32; 3] = [p(2)[0] - p(0)[0], p(2)[1] - p(0)[1], p(2)[2] - p(0)[2]];
                    let cross = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    let dot: f32 = cross.iter().zip(n).map(|(a, b)| a * b).sum();
                    assert!(
                        dot > 0.0,
                        "{id} {:?} {} triangle faces inward",
                        mesh.name(),
                        t[0]
                    );
                    let len: f32 = n.iter().map(|a| a * a).sum::<f32>().sqrt();
                    assert!(
                        (len - 1.0).abs() < 0.001,
                        "{id} {:?} normal length {len}",
                        mesh.name()
                    );
                }
            }
        }
    }
}

/// Bug #46: every spawn point of every map faces the nearest door centre
/// (1.12 yaw, pitch 0), and the point (1, 0, 1) of depot D01 faces door d01
/// at yaw 109.98 ±0.1 (12.9).
#[test]
fn every_spawn_faces_its_nearest_door() {
    for id in MAPS {
        let layout = ufg_map::load(id).expect("load layout");
        let spawns = ufg_cook::roomdata::spawn_points(&layout).expect("spawns");
        assert!(!spawns.is_empty(), "{id} has no spawn points");
        for sp in &spawns {
            let room = &layout.rooms[sp.room as usize];
            let mut best: Option<(f64, f64)> = None;
            let mut best_dist = f64::MAX;
            for d in layout
                .doors
                .iter()
                .filter(|d| d.a == room.id || d.b == room.id)
            {
                let (dx, dz) = if d.axis == "x" {
                    (d.wall - f64::from(sp.pos[0]), d.at - f64::from(sp.pos[2]))
                } else {
                    (d.at - f64::from(sp.pos[0]), d.wall - f64::from(sp.pos[2]))
                };
                let dist = dx * dx + dz * dz;
                if dist < best_dist {
                    best_dist = dist;
                    best = Some((dx, dz));
                }
            }
            let (dx, dz) = match best {
                // 12.9: a room without a door keeps yaw 0.
                None => {
                    assert!(
                        sp.yaw_deg.abs() < 1e-6,
                        "{id} spawn {:?} in doorless room faces {} deg, want 0",
                        sp.pos,
                        sp.yaw_deg
                    );
                    continue;
                }
                Some(v) => v,
            };
            let yaw = f64::from(sp.yaw_deg).to_radians();
            let fwd = [yaw.sin(), -yaw.cos()];
            let len = (dx * dx + dz * dz).sqrt();
            let dot = (fwd[0] * dx + fwd[1] * dz) / len;
            assert!(
                dot > 0.99,
                "{id} spawn {:?} yaw {} does not face its nearest door",
                sp.pos,
                sp.yaw_deg
            );
        }
    }

    let depot = ufg_map::load("depot").expect("load depot");
    let spawns = ufg_cook::roomdata::spawn_points(&depot).expect("depot spawns");
    let at_origin = spawns
        .iter()
        .find(|s| {
            (f64::from(s.pos[0]) - 1.0).abs() < 0.01 && (f64::from(s.pos[2]) - 1.0).abs() < 0.01
        })
        .expect("depot has a spawn at (1, 0, 1)");
    assert!(
        (f64::from(at_origin.yaw_deg) - 109.98).abs() < 0.1,
        "depot (1, 0, 1) yaw {} wants 109.98 ±0.1",
        at_origin.yaw_deg
    );
}
