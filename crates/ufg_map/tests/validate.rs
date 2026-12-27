//! MAP-01 — the validator over every map and each 12.1 rule (SPEC.md 12).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;
use ufg_map::{
    DOOR_CLEARANCE_M, EXTERIOR_WALL_THICKNESS_M, SLAB_THICKNESS_M, WALL_THICKNESS_M, door_height,
    validate,
};

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn layout(rooms: &str, doors: &str) -> ufg_map::Layout {
    ron::from_str(&format!(
        "(id: \"t\", rooms: [{rooms}], doors: [{doors}], cover: [])"
    ))
    .expect("layout parses")
}

fn room(id: &str, x: [f64; 2], z: [f64; 2], y: [f64; 2]) -> String {
    format!(
        "(id: \"{id}\", name: \"{id}\", x: ({}, {}), z: ({}, {}), y: ({}, {}), floor: \"concrete\", wall: \"brick\", tags: [])",
        x[0], x[1], z[0], z[1], y[0], y[1]
    )
}

fn door(id: &str, a: &str, b: &str, axis: &str, wall: f64, at: f64, width: f64) -> String {
    format!(
        "(id: \"{id}\", a: \"{a}\", b: \"{b}\", axis: \"{axis}\", wall: {wall}, at: {at}, y: 0.0, width: {width}, kind: \"open\", cost: 0)"
    )
}

#[test]
fn validator_passes_for_all_five_maps() {
    for id in ["depot", "tower", "ward", "range", "testbox"] {
        let map = ufg_map::load(id).expect("map loads");
        validate(&map).unwrap_or_else(|e| panic!("{id}: {e:?}"));
    }
}

#[test]
fn load_rejects_unknown_ids() {
    assert!(ufg_map::load("nope").is_err());
}

#[test]
fn overlapping_rooms_fail() {
    let map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [5.0, 15.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        "",
    );
    let err = validate(&map).expect_err("overlap fails");
    assert!(err.iter().any(|e| e.contains("overlap")), "{err:?}");
}

#[test]
fn touching_rooms_do_not_overlap() {
    let map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [10.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 10.0, 5.0, 1.2),
    );
    validate(&map).expect("touching rooms and a door on the shared wall pass");
}

#[test]
fn door_off_the_shared_wall_fails() {
    let map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [12.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 11.0, 5.0, 1.2),
    );
    let err = validate(&map).expect_err("a door in the gap fails");
    assert!(
        err.iter().any(|e| e.contains("not the shared wall")),
        "{err:?}"
    );
}

#[test]
fn door_opening_outside_the_overlap_fails() {
    let map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [10.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 10.0, 9.5, 1.2),
    );
    let err = validate(&map).expect_err("an opening past the corner fails");
    assert!(err.iter().any(|e| e.contains("leaves")), "{err:?}");
}

#[test]
fn door_height_must_fit_both_rooms() {
    // Width 1.2 needs 2.1 m; the room only has 2.0 m.
    let map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 2.0]),
            room("B", [10.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 10.0, 5.0, 1.2),
    );
    let err = validate(&map).expect_err("a tall door in a low room fails");
    assert!(err.iter().any(|e| e.contains("does not fit")), "{err:?}");
}

#[test]
fn cover_within_one_metre_of_a_door_fails() {
    let mut map = layout(
        &format!(
            "{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [10.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 10.0, 5.0, 1.2),
    );
    let near = ron::from_str::<ufg_map::Cover>(
        "(room: \"A\", x: 9.0, z: 5.0, w: 0.5, d: 0.5, h: 1.0, prop: \"crate\")",
    )
    .expect("cover parses");
    map.cover.push(near);
    let err = validate(&map).expect_err("cover at the door fails");
    assert!(err.iter().any(|e| e.contains("m from door")), "{err:?}");

    let far = ron::from_str::<ufg_map::Cover>(
        "(room: \"A\", x: 11.5, z: 5.0, w: 0.5, d: 0.5, h: 1.0, prop: \"crate\")",
    )
    .expect("cover parses");
    map.cover.clear();
    map.cover.push(far);
    validate(&map).expect("cover beyond 1.0 m passes");
}

#[test]
fn disconnected_room_fails() {
    let map = layout(
        &format!(
            "{},{},{}",
            room("A", [0.0, 10.0], [0.0, 10.0], [0.0, 3.0]),
            room("B", [10.0, 20.0], [0.0, 10.0], [0.0, 3.0]),
            room("C", [20.0, 30.0], [0.0, 10.0], [0.0, 3.0]),
        ),
        &door("d1", "A", "B", "x", 10.0, 5.0, 1.2),
    );
    let err = validate(&map).expect_err("an unreachable room fails");
    assert!(err.iter().any(|e| e.contains("not reachable")), "{err:?}");
}

/// Every 12.1 convention constant matches the spec table (AGENTS.md rule).
#[test]
fn convention_values_match_the_spec_table() {
    let spec = fs::read_to_string(
        workspace_root()
            .join("docs")
            .join("spec")
            .join("12-maps.md"),
    )
    .expect("read 12-maps.md");
    let line = |needle: &str| {
        spec.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("spec line {needle:?}"))
            .to_owned()
    };
    let floats = |text: &str| -> Vec<f64> {
        let mut out = Vec::new();
        for word in text.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-') {
            if let Ok(v) = word.parse::<f64>() {
                out.push(v);
            }
        }
        out
    };
    let wall = floats(&line("| Wall thickness |"));
    assert_eq!(wall[0], WALL_THICKNESS_M);
    assert_eq!(wall[1], EXTERIOR_WALL_THICKNESS_M);
    let slab = floats(&line("| Slab thickness"));
    assert_eq!(slab[0], SLAB_THICKNESS_M);
    let clearance = floats(&line("| Player clearance |"));
    assert_eq!(clearance[0], DOOR_CLEARANCE_M);
    let heights = floats(&line("| Door height |"));
    assert_eq!(heights[0], door_height(1.0));
    assert_eq!(heights[1], 2.0);
    assert_eq!(heights[2], door_height(2.0));
    assert_eq!(heights[3], 2.0);
    let ids = line("| Map IDs in 1.0 |");
    for id in ["depot", "tower", "ward", "range", "testbox"] {
        assert!(ids.contains(id), "spec lists {id}");
    }
}
