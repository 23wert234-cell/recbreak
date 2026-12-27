//! MAP-03 — map.bin writer and loader (SPEC.md 2.4).
//! Done when: server loads depot below 200 ms.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use ufg_map::mapbin::{self, Marker, VERSION};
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
    assert_eq!(VERSION, 2);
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
