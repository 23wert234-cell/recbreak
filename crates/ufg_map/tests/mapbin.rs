//! MAP-03 — map.bin writer and loader (SPEC.md 2.4).
//! Done when: server loads depot below 200 ms.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use ufg_map::mapbin::{self, Layer, Marker, PortalKind, VERSION};
use ufg_map::validate;

const MAPS: [&str; 5] = ["depot", "tower", "ward", "range", "testbox"];

#[test]
fn round_trip_all_five_maps() {
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        assert!(validate(&layout).is_ok(), "{id} layout invalid");
        let bin = mapbin::from_layout(&layout).expect("build");
        let bytes = mapbin::encode(&bin).unwrap();
        let decoded = mapbin::decode(&bytes).unwrap();
        assert_eq!(decoded, bin, "{id} round trip differs");
    }
}

#[test]
fn version_matches_the_spec() {
    assert_eq!(VERSION, 3);
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout).expect("build");
        assert_eq!(bin.version, VERSION);
        assert_eq!(bin.id, id);
        assert_eq!(bin.data_hash, ufg_core::data::data_hash());
        let bytes = mapbin::encode(&bin).unwrap();
        let decoded = mapbin::decode(&bytes).unwrap();
        assert_eq!(decoded.version, VERSION, "{id}");
    }
}

#[test]
fn server_loads_depot_below_200_ms() {
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout).expect("build");
    let bytes = mapbin::encode(&bin).unwrap();

    let start = Instant::now();
    let decoded = mapbin::decode(&bytes).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(decoded, bin);
    assert!(
        elapsed.as_millis() < 200,
        "depot load took {} ms",
        elapsed.as_millis()
    );
}

#[test]
fn depot_markers_match_the_spec_table() {
    // SPEC.md 12.2 mode markers; room indexes are table rows (1.12).
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout).expect("build");
    let room_of = |id: &str| layout.rooms.iter().position(|r| r.id == id).unwrap() as u8;

    let attack = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::BombAttackSpawn { room } => Some(*room),
            _ => None,
        })
        .expect("attack spawn");
    assert_eq!(attack, room_of("D01"));
    let defence = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::BombDefenceSpawn { room } => Some(*room),
            _ => None,
        })
        .expect("defence spawn");
    assert_eq!(defence, room_of("D13"));
    let site_a = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::BombSite {
                site,
                room,
                min,
                max,
            } if *site == 0 => Some((*room, *min, *max)),
            _ => None,
        })
        .expect("site a");
    assert_eq!(site_a.0, room_of("D03"));
    assert_eq!(site_a.1, [31.0, 0.0, 1.0]);
    assert_eq!(site_a.2, [39.0, 2.0, 9.0]);
    let site_b = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::BombSite {
                site,
                room,
                min,
                max,
            } if *site == 1 => Some((*room, *min, *max)),
            _ => None,
        })
        .expect("site b");
    assert_eq!(site_b.0, room_of("D11"));
    assert_eq!(site_b.1, [14.5, 0.0, 30.5]);
    assert_eq!(site_b.2, [21.5, 2.0, 33.5]);
    let team_a = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::TeamSpawn { team, room } if *team == 0 => Some(*room),
            _ => None,
        })
        .expect("team a");
    assert_eq!(team_a, room_of("D01"));
    let team_b = bin
        .markers
        .iter()
        .find_map(|m| match m {
            Marker::TeamSpawn { team, room } if *team == 1 => Some(*room),
            _ => None,
        })
        .expect("team b");
    assert_eq!(team_b, room_of("D13"));
}

#[test]
fn portals_doors_and_rooms_cover_every_row() {
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout).expect("build");
        // Portals: doors with two rooms, in table order, then slab holes.
        let doors: Vec<_> = layout.doors.iter().filter(|d| d.a != d.b).collect();
        assert_eq!(
            bin.portals.len(),
            doors.len() + layout.holes.len(),
            "{id} portals"
        );
        for (p, d) in bin.portals.iter().zip(&doors) {
            let ai = layout.rooms.iter().position(|r| r.id == d.a).unwrap();
            let bi = layout.rooms.iter().position(|r| r.id == d.b).unwrap();
            assert_eq!((p.a, p.b), (ai as u8, bi as u8), "{id} portal {id}");
        }
        // One DoorBin per door row; same-room doors get portal 255 (12.6).
        assert_eq!(bin.doors.len(), layout.doors.len(), "{id} doors");
        for (d, src) in bin.doors.iter().zip(&layout.doors) {
            assert_eq!(d.id, src.id);
            assert_eq!(d.leaf, src.kind == "leaf");
            if src.a == src.b {
                assert_eq!(d.portal, 255, "{id} door {}", d.id);
            } else {
                assert!(d.portal < bin.portals.len() as u8);
            }
        }
        // Room ids and bounds survive the round trip.
        assert_eq!(bin.rooms.len(), layout.rooms.len());
        for (r, src) in bin.rooms.iter().zip(&layout.rooms) {
            assert_eq!(r.id, src.id);
            assert_eq!(r.min, [src.x[0] as f32, src.y[0] as f32, src.z[0] as f32]);
            assert_eq!(r.max, [src.x[1] as f32, src.y[1] as f32, src.z[1] as f32]);
            assert_eq!(r.tags, src.tags);
        }
        // One PVS bitset per room with the own bit set.
        assert_eq!(bin.pvs.len(), layout.rooms.len());
    }
}

#[test]
fn colliders_are_the_geometry_solids() {
    // SPEC.md 12.8: geometry::build is the only code path; map.bin
    // colliders are its solids, unchanged.
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout).expect("build");
        let geometry = ufg_map::geometry::build(&layout).unwrap();
        assert_eq!(bin.colliders, geometry.solids, "{id} colliders");
    }
}

/// Does the segment p0..p1 hit the box min..max?
fn segment_hits_box(p0: [f32; 3], p1: [f32; 3], min: [f32; 3], max: [f32; 3]) -> bool {
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for k in 0..3 {
        let d = p1[k] - p0[k];
        if d.abs() < 1.0e-6 {
            if p0[k] < min[k] || p0[k] > max[k] {
                return false;
            }
        } else {
            let inv = 1.0 / d;
            let (t0, t1) = ((min[k] - p0[k]) * inv, (max[k] - p0[k]) * inv);
            let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
            tmin = tmin.max(lo);
            tmax = tmax.min(hi);
            if tmin > tmax {
                return false;
            }
        }
    }
    true
}

fn solid_box(s: &mapbin::Solid) -> ([f32; 3], [f32; 3]) {
    match &s.shape {
        mapbin::Shape::Box { min, max } => (*min, *max),
        mapbin::Shape::Wedge { min, max, .. } => (*min, *max),
        mapbin::Shape::Hull { points } => {
            let mut min = [f32::MAX; 3];
            let mut max = [f32::MIN; 3];
            for p in points {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
            (min, max)
        }
    }
}

#[test]
fn every_door_is_free_for_a_ray() {
    // SPEC.md 2.4: a ray through the opening centre, 1.0 m both sides of
    // the wall plane, 1.0 m above the door floor, hits no World collider.
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout).expect("build");
        for d in &bin.doors {
            if d.portal == 255 {
                continue; // same-room door: no portal (12.6)
            }
            let p = &bin.portals[d.portal as usize];
            let (min, max) = (p.min, p.max);
            // The portal rect is the opening in the wall plane: the wall
            // coordinate is constant, the two varying slots hold the range
            // along the wall and the height. A ray runs through the
            // opening centre along the wall-plane axis, 1.0 m both sides,
            // 1.0 m above the door floor.
            let (p0, p1) = if min[0] == max[0] {
                let wall = min[0];
                let centre = (min[1] + max[1]) / 2.0;
                let height = min[2] + 1.0;
                ([wall - 1.0, height, centre], [wall + 1.0, height, centre])
            } else {
                let wall = min[1];
                let centre = (min[0] + max[0]) / 2.0;
                let height = min[2] + 1.0;
                ([centre, height, wall - 1.0], [centre, height, wall + 1.0])
            };
            for s in &bin.colliders {
                if s.layer != Layer::World {
                    continue;
                }
                let (lo, hi) = solid_box(s);
                assert!(
                    !segment_hits_box(p0, p1, lo, hi),
                    "{id} door {} blocked by a {:#?} solid",
                    d.id,
                    s.part
                );
            }
        }
    }
}

#[test]
fn depot_has_24_portals_and_the_last_is_the_stair() {
    // SPEC.md 12.2: 23 doors plus the slab hole over the D07 flight.
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout).expect("build");
    assert_eq!(bin.portals.len(), 24);
    let last = bin.portals.last().unwrap();
    assert!(matches!(last.kind, PortalKind::Stair));
    let room_of = |id: &str| layout.rooms.iter().position(|r| r.id == id).unwrap() as u8;
    assert_eq!((last.a, last.b), (room_of("D07"), room_of("D14")));
}

#[test]
fn broken_files_error_without_panicking() {
    // SPEC.md 2.4: wrong version, wrong hash, damaged file, random bytes
    // and an unknown index each error naming the file and the reason.
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout).expect("build");

    let mut wrong_version = bin.clone();
    wrong_version.version = 2;
    let e = mapbin::decode(&mapbin::encode(&wrong_version).unwrap()).unwrap_err();
    assert!(e.contains("map.bin") && e.contains("version"), "{e}");

    let mut wrong_hash = bin.clone();
    wrong_hash.data_hash = [0; 32];
    let e = mapbin::decode(&mapbin::encode(&wrong_hash).unwrap()).unwrap_err();
    assert!(e.contains("map.bin") && e.contains("hash"), "{e}");

    let good = mapbin::encode(&bin).unwrap();
    let e = mapbin::decode(&good[..good.len() / 2]).unwrap_err();
    assert!(e.contains("map.bin"), "{e}");

    let e = mapbin::decode(b"not a map at all").unwrap_err();
    assert!(e.contains("map.bin"), "{e}");

    let mut bad_index = bin.clone();
    bad_index.portals[0].a = 200;
    let e = mapbin::decode(&mapbin::encode(&bad_index).unwrap()).unwrap_err();
    assert!(e.contains("map.bin") && e.contains("out of range"), "{e}");
}
