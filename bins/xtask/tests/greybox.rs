//! MAP-02 — greybox walls with door holes, slabs, stairs, platforms and
//! cover; all maps can be walked through (SPEC.md 2.2, 12). Values are
//! compared against the spec tables (12.1, 12.6).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use xtask::greybox::{Box, build_at, walkable_at};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const MAPS: &[&str] = &["depot", "tower", "ward", "range", "testbox"];

fn floats(line: &str) -> Vec<f64> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

fn spec_line(root: &Path, needle: &str) -> String {
    let text = std::fs::read_to_string(root.join("docs/spec/12-maps.md")).expect("read spec");
    text.lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("spec line containing {needle:?}"))
        .to_string()
}

fn thickness(b: &Box) -> f64 {
    let dx = b.hi[0] - b.lo[0];
    let dy = b.hi[1] - b.lo[1];
    let dz = b.hi[2] - b.lo[2];
    dx.min(dy).min(dz)
}

#[test]
fn all_maps_can_be_walked_through() {
    let root = repo_root();
    for id in MAPS {
        if let Err(errors) = walkable_at(&root, id) {
            panic!("map {id} is not walkable: {errors:?}");
        }
    }
}

#[test]
fn every_door_has_a_hole_in_the_wall() {
    let root = repo_root();
    for id in MAPS {
        let boxes = build_at(&root, id).expect("build");
        let text =
            std::fs::read_to_string(root.join(format!("data/maps/{id}.layout.ron"))).unwrap();
        let layout: serde_json::Value = ron::from_str(&text).unwrap();
        let doors = layout
            .get("doors")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        for door in &doors {
            let axis = door.get("axis").unwrap().as_str().unwrap();
            let wall = door.get("wall").unwrap().as_f64().unwrap();
            let at = door.get("at").unwrap().as_f64().unwrap();
            let y = door.get("y").unwrap().as_f64().unwrap();
            let width = door.get("width").unwrap().as_f64().unwrap();
            let height = if width < 2.0 { 2.1 } else { 2.8 };
            // The opening prism, inset so wall faces do not count.
            let (lo, hi) = if axis == "x" {
                (
                    [wall - 0.11, y + 0.05, at - width / 2.0 + 0.05],
                    [wall + 0.11, y + height - 0.05, at + width / 2.0 - 0.05],
                )
            } else {
                (
                    [at - width / 2.0 + 0.05, y + 0.05, wall - 0.11],
                    [at + width / 2.0 - 0.05, y + height - 0.05, wall + 0.11],
                )
            };
            let blocking: Vec<&str> = boxes
                .iter()
                .filter(|b| {
                    b.lo[0] < hi[0]
                        && lo[0] < b.hi[0]
                        && b.lo[1] < hi[1]
                        && lo[1] < b.hi[1]
                        && b.lo[2] < hi[2]
                        && lo[2] < b.hi[2]
                        && !b.name.starts_with("door_")
                })
                .map(|b| b.name.as_str())
                .collect();
            assert!(
                blocking.is_empty(),
                "door of {id} is blocked by {blocking:?}"
            );
        }
    }
}

#[test]
fn leaf_doors_have_a_leaf_and_open_doors_do_not() {
    let root = repo_root();
    for id in MAPS {
        let boxes = build_at(&root, id).expect("build");
        let text =
            std::fs::read_to_string(root.join(format!("data/maps/{id}.layout.ron"))).unwrap();
        let layout: serde_json::Value = ron::from_str(&text).unwrap();
        let doors = layout
            .get("doors")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        for door in &doors {
            let door_id = door.get("id").unwrap().as_str().unwrap();
            let kind = door.get("kind").unwrap().as_str().unwrap();
            let leaf = boxes.iter().any(|b| b.name == format!("door_{door_id}"));
            if kind == "leaf" {
                assert!(leaf, "{id}: leaf door {door_id} has no leaf box");
            } else {
                assert!(!leaf, "{id}: open door {door_id} should have no leaf");
            }
        }
    }
}

#[test]
fn geometry_matches_the_spec_table() {
    let root = repo_root();
    let wall_line = spec_line(&root, "Wall thickness");
    let wall = floats(&wall_line);
    assert_eq!(wall[0], 0.20, "interior wall thickness");
    assert_eq!(wall[1], 0.30, "exterior wall thickness");
    let slab_line = spec_line(&root, "Slab thickness between floors");
    assert_eq!(floats(&slab_line)[0], 0.40, "slab thickness");
    let height_line = spec_line(&root, "Door height");
    let heights = floats(&height_line);
    assert_eq!(heights[0], 2.1, "narrow door height");
    assert_eq!(heights[1], 2.0, "height threshold");
    assert_eq!(heights[2], 2.8, "wide door height");

    let boxes = build_at(&root, "depot").expect("build");
    // Interior walls are 0.20 m thick, exterior 0.30 m, slabs 0.40 m.
    assert!(
        boxes.iter().any(|b| (thickness(b) - 0.20).abs() < 1e-9),
        "an interior wall is 0.20 m"
    );
    assert!(
        boxes.iter().any(|b| (thickness(b) - 0.30).abs() < 1e-9),
        "an exterior wall is 0.30 m"
    );
    assert!(
        boxes
            .iter()
            .any(|b| b.name.starts_with("floor_") && (thickness(b) - 0.40).abs() < 1e-9),
        "a floor slab is 0.40 m"
    );
    // Every material is a surface id or the prop tag (1 m checker per surface).
    let surfaces = std::fs::read_to_string(root.join("data/surfaces.ron")).unwrap();
    let parsed: serde_json::Value = ron::from_str(&surfaces).unwrap();
    let ids: Vec<String> = parsed
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.get("id").and_then(|i| i.as_str()).map(str::to_string))
        .collect();
    for b in &boxes {
        assert!(
            ids.contains(&b.material) || b.material == "prop",
            "material {:?} is not a surface id",
            b.material
        );
    }
}

#[test]
fn testbox_is_generated_by_greybox() {
    let root = repo_root();
    let boxes = build_at(&root, "testbox").expect("build");
    let names: Vec<&str> = boxes.iter().map(|b| b.name.as_str()).collect();
    // Ramps of 15, 30, 45 and 50 degrees (12.6).
    for deg in ["15.0", "30.0", "45.0", "50.0"] {
        assert!(
            names.iter().any(|n| n.starts_with(&format!("ramp_{deg}"))),
            "ramp {deg}"
        );
    }
    // Steps of 0.10, 0.20, 0.35 and 0.45 m (12.6).
    for h in ["0.1", "0.2", "0.35", "0.45"] {
        assert!(names.iter().any(|n| n == &format!("step_{h}")), "step {h}");
    }
    // Vault blocks of 0.4, 0.5, 1.0, 1.25 and 1.4 m (12.6).
    for h in ["0.4", "0.5", "1.0", "1.25", "1.4"] {
        let name = format!("vault_block_{h}");
        let b = boxes
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("vault block {h}"));
        assert!(
            (b.hi[1] - b.lo[1] - h.parse::<f64>().unwrap()).abs() < 1e-9,
            "vault block {h} height"
        );
    }
    // One door of each type (12.6): the leaf gets a leaf box, the open door a
    // hole in the east wall and no leaf.
    assert!(names.contains(&"door_gen_leaf"), "generated leaf door");
    assert!(!names.contains(&"door_gen_open"), "open door has no leaf");
    for at in [10.0, 20.0] {
        let lo = [40.0 - 0.11, 0.05, at - 0.6 + 0.05];
        let hi = [40.0 + 0.11, 2.1 - 0.05, at + 0.6 - 0.05];
        let blocking: Vec<&str> = boxes
            .iter()
            .filter(|b| {
                !b.name.starts_with("door_")
                    && b.lo[0] < hi[0]
                    && lo[0] < b.hi[0]
                    && b.lo[1] < hi[1]
                    && lo[1] < b.hi[1]
                    && b.lo[2] < hi[2]
                    && lo[2] < b.hi[2]
            })
            .map(|b| b.name.as_str())
            .collect();
        assert!(
            blocking.is_empty(),
            "generated door at {at} blocked by {blocking:?}"
        );
    }
    // One wall panel of every surface at 100 mm (12.6).
    let panels: Vec<&Box> = boxes
        .iter()
        .filter(|b| b.name.starts_with("panel_"))
        .collect();
    assert_eq!(panels.len(), 13, "one panel per surface");
    for p in &panels {
        assert!(
            (p.hi[0] - p.lo[0] - 0.1).abs() < 1e-9,
            "panel {} is 100 mm",
            p.name
        );
    }
    // A 2-storey stair (12.6).
    assert!(
        names.iter().any(|n| n.starts_with("two_storey_stair")),
        "2-storey stair"
    );
}
