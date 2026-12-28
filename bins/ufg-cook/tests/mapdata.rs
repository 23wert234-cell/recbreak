//! MAP-04 done-when tests (SPEC.md 16-tasks.md, MAP-04):
//! - every pair of rooms with a free line between 100 000 random point
//!   pairs is in the PVS;
//! - every spawn room has 8 or more points;
//! - no free line exists between the two team spawn rooms of a map.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_cook::{cook, roomdata};
use ufg_map::mapbin;

const MAPS: [&str; 5] = ["depot", "tower", "ward", "range", "testbox"];

/// Deterministic LCG so the random pairs never change.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn sample_point(rng: &mut Rng, room: &ufg_core::data::Room) -> [f64; 3] {
    let x = room.x[0] + 0.5 + (room.x[1] - room.x[0] - 1.0) * rng.unit();
    let z = room.z[0] + 0.5 + (room.z[1] - room.z[0] - 1.0) * rng.unit();
    [x, room.y[0] + 1.5, z]
}

#[test]
fn free_line_pairs_are_in_the_pvs() {
    let mut rng = Rng(0x4d41503034);
    for name in MAPS {
        let layout = ufg_map::load(name).expect("load");
        // A map with one room has no room pair, so the random draws can
        // never pick two rooms; the property holds vacuously and the
        // self-visibility bit is checked instead.
        if layout.rooms.len() < 2 {
            let pvs = roomdata::pvs(&layout);
            let chunks = roomdata::pvs_chunks(layout.rooms.len());
            assert!(
                roomdata::pvs_has(&pvs, chunks, 0, 0),
                "{name}: room 0 is not visible to itself"
            );
            continue;
        }
        let lines = roomdata::Lines::new(&layout);
        let pvs = roomdata::pvs(&layout);
        let chunks = roomdata::pvs_chunks(layout.rooms.len());

        // A room is always visible to itself.
        for (i, room) in layout.rooms.iter().enumerate() {
            assert!(
                roomdata::pvs_has(&pvs, chunks, i, i),
                "{name}: room {} is not visible to itself",
                room.id
            );
        }

        let mut checked = 0usize;
        let mut free_pairs = 0usize;
        while checked < 100_000 {
            let i = (rng.next() as usize) % layout.rooms.len();
            let j = (rng.next() as usize) % layout.rooms.len();
            if i == j {
                continue;
            }
            // Only pairs on one floor: a free line is a 2D statement and
            // slabs separate the floors.
            if layout.rooms[i].y[0] != layout.rooms[j].y[0] {
                continue;
            }
            checked += 1;
            let a = sample_point(&mut rng, &layout.rooms[i]);
            let b = sample_point(&mut rng, &layout.rooms[j]);
            if lines.free(a, b) {
                free_pairs += 1;
                assert!(
                    roomdata::pvs_has(&pvs, chunks, i, j),
                    "{name}: {} and {} have a free line {a:?} -> {b:?} but are not in each other's PVS",
                    layout.rooms[i].id,
                    layout.rooms[j].id
                );
            }
        }
        assert!(
            free_pairs > 0,
            "{name}: the 100 000 random pairs found no free line"
        );
    }
}

#[test]
fn spawn_counts_match_the_spec_table() {
    let spec = std::fs::read_to_string(repo_root().join("docs/spec/12-maps.md")).expect("spec");
    // The spawn.counts table (12.9) starts after its marker comment.
    let after_marker = spec
        .split("<!-- table:spawn.counts -->")
        .nth(1)
        .expect("the spawn.counts table marker");
    let row = |map: &str| -> Option<String> {
        after_marker
            .lines()
            .find(|l| l.starts_with(&format!("| {map} |")))
            .map(str::to_owned)
    };
    for name in MAPS {
        let line = row(name).unwrap_or_else(|| panic!("{name}: no row in the spawn.counts table"));
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let mut expected = std::collections::BTreeMap::new();
        for pair in cells[1].split(',') {
            let mut parts = pair.split_whitespace();
            let room = parts.next().unwrap_or_else(|| panic!("{name}: {pair:?}"));
            let count: usize = parts
                .next()
                .unwrap_or_else(|| panic!("{name}: {pair:?}"))
                .parse()
                .unwrap_or_else(|e| panic!("{name}: {pair:?}: {e}"));
            expected.insert(room.to_owned(), count);
        }
        let layout = ufg_map::load(name).expect("load");
        let points = roomdata::spawn_points(&layout).expect("spawn points");
        let mut actual = std::collections::BTreeMap::new();
        for p in &points {
            let id = layout.rooms[p.room as usize].id.clone();
            *actual.entry(id).or_insert(0usize) += 1;
        }
        assert_eq!(
            actual, expected,
            "{name}: spawn counts differ from the spec table"
        );
    }
}

#[test]
fn every_spawn_room_has_at_least_eight_points() {
    for name in MAPS {
        let layout = ufg_map::load(name).expect("load");
        let points = roomdata::spawn_points(&layout).expect("spawn points");
        let mut per_room = std::collections::BTreeMap::new();
        for p in &points {
            *per_room.entry(p.room as usize).or_insert(0usize) += 1;
        }
        for (index, room) in layout.rooms.iter().enumerate() {
            let spawn_room = room
                .tags
                .iter()
                .any(|t| t == "ffa" || t == "start" || t.starts_with("spawn"));
            if !spawn_room {
                continue;
            }
            let count = per_room.get(&index).copied().unwrap_or(0);
            assert!(
                count >= 8,
                "{name}: spawn room {} has {count} points, need 8",
                room.id
            );
        }
    }
}

#[test]
fn team_spawn_rooms_have_no_free_line() {
    for name in MAPS {
        let layout = ufg_map::load(name).expect("load");
        let lines = roomdata::Lines::new(&layout);
        let points = roomdata::spawn_points(&layout).expect("spawn points");
        let has_tag = |tag: &str| -> Option<usize> {
            layout
                .rooms
                .iter()
                .position(|r| r.tags.iter().any(|t| t == tag))
        };
        let (Some(a), Some(b)) = (has_tag("spawn_a"), has_tag("spawn_b")) else {
            continue; // ward and the FFA-only maps have no team spawns
        };
        // No pair of spawn points of the two teams has a free line.
        for p in points.iter().filter(|p| p.room as usize == a) {
            for q in points.iter().filter(|q| q.room as usize == b) {
                assert!(
                    !lines.free(p.pos.map(f64::from), q.pos.map(f64::from)),
                    "{name}: team spawn points {} {:?} and {} {:?} have a free line",
                    layout.rooms[a].id,
                    p.pos,
                    layout.rooms[b].id,
                    q.pos
                );
            }
        }
    }
}

#[test]
fn the_cook_writes_map_bin_with_pvs_and_spawns() {
    let root = repo_root();
    let out = root.join("target/map04-test-out");
    let _ = std::fs::remove_dir_all(&out);
    let report = cook::run(
        &cook::Kind::Map,
        None,
        &cook::Quality::Final,
        &root.join("data"),
        &out,
    )
    .expect("cook");
    assert!(!report.ran.is_empty(), "cook ran nothing");

    for name in MAPS {
        let path = out.join("maps").join(name).join("map.bin");
        let bytes = std::fs::read(&path).expect("map.bin");
        assert!(
            bytes.len() <= 16 * 1024 * 1024,
            "{name}: map.bin over 16 MB"
        );
        let bin = mapbin::decode(&bytes).expect("decode");
        let layout = ufg_map::load(name).expect("load");
        assert_eq!(bin.version, mapbin::VERSION);
        assert_eq!(bin.pvs, roomdata::pvs(&layout), "{name}: pvs mismatch");
        assert_eq!(
            bin.spawns,
            roomdata::spawn_points(&layout).expect("spawn points"),
            "{name}: spawn mismatch"
        );
        assert!(!bin.spawns.is_empty(), "{name}: no spawn points in map.bin");
    }

    // The second cook skips everything: same inputs, same bytes.
    let second = cook::run(
        &cook::Kind::Map,
        None,
        &cook::Quality::Final,
        &root.join("data"),
        &out,
    )
    .expect("cook again");
    assert!(
        second.ran.is_empty(),
        "second cook re-ran: {:?}",
        second.ran
    );
}
