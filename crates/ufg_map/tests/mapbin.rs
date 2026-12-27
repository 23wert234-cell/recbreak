//! MAP-03 — map.bin writer and loader (SPEC.md 2.4).
//! Done when: server loads depot below 200 ms.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Instant;

use ufg_map::mapbin::{self, VERSION};
use ufg_map::validate;

const MAPS: [&str; 5] = ["depot", "tower", "ward", "range", "testbox"];

#[test]
fn round_trip_all_five_maps() {
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        assert!(validate(&layout).is_ok(), "{id} layout invalid");
        let bin = mapbin::from_layout(&layout);
        let bytes = mapbin::encode(&bin).unwrap();
        let decoded = mapbin::decode(&bytes).unwrap();
        assert_eq!(decoded, bin, "{id} round trip differs");
    }
}

#[test]
fn version_matches_the_spec() {
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout);
        assert_eq!(bin.version, VERSION);
        let bytes = mapbin::encode(&bin).unwrap();
        let decoded = mapbin::decode(&bytes).unwrap();
        assert_eq!(decoded.version, VERSION, "{id}");
    }
}

#[test]
fn server_loads_depot_below_200_ms() {
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout);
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
fn depots_markers_match_the_spec_table() {
    // SPEC.md 12.2 mode markers.
    let layout = ufg_map::load("depot").unwrap();
    let bin = mapbin::from_layout(&layout);
    let marker = |key: &str| bin.markers.iter().find(|m| m.key == key).expect(key);

    assert_eq!(marker("bomb_attack_spawn").rooms, ["D01"]);
    assert_eq!(marker("bomb_defence_spawn").rooms, ["D13"]);
    assert_eq!(marker("bomb_site_a").rooms, ["D03"]);
    assert_eq!(marker("bomb_site_a").volumes, [[31.0, 39.0, 1.0, 9.0]]);
    assert_eq!(marker("bomb_site_b").rooms, ["D11"]);
    assert_eq!(marker("bomb_site_b").volumes, [[14.5, 21.5, 30.5, 33.5]]);
    assert_eq!(marker("tdm_team_a").rooms, ["D01"]);
    assert_eq!(marker("tdm_team_b").rooms, ["D13"]);
}

#[test]
fn colliders_and_portals_cover_every_room_and_door() {
    for id in MAPS {
        let layout = ufg_map::load(id).unwrap();
        let bin = mapbin::from_layout(&layout);
        // One floor + four walls per room.
        assert_eq!(
            bin.colliders.len(),
            layout.rooms.len() * 5,
            "{id} collider count"
        );
        // One portal per door, except same-room doors (12.6: they stand
        // in a free wall and create no portal).
        let doors: Vec<_> = layout.doors.iter().filter(|d| d.a != d.b).collect();
        assert_eq!(bin.portals.len(), doors.len(), "{id} portal count");
        for (p, d) in bin.portals.iter().zip(&doors) {
            assert_eq!(
                (p.a.as_str(), p.b.as_str(), p.id.as_str()),
                (d.a.as_str(), d.b.as_str(), d.id.as_str())
            );
        }
        // Room ids and bounds survive the round trip.
        assert_eq!(bin.rooms.len(), layout.rooms.len());
        for (r, src) in bin.rooms.iter().zip(&layout.rooms) {
            assert_eq!(r.id, src.id);
            assert_eq!(r.x, [src.x[0], src.x[1]]);
            assert_eq!(r.z, [src.z[0], src.z[1]]);
            assert_eq!(r.y, [src.y[0], src.y[1]]);
        }
    }
}
