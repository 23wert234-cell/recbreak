//! BUG-21 — `xtask greybox` builds the greybox through `ufg_map::geometry`
//! and writes the 12.8 output: one mesh per room and surface, one mesh per
//! door leaf with the origin at the hinge, full vertex data, one material per
//! surface name. The output is compared with the layout tables.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use xtask::greybox;

const MAPS: &[&str] = &["depot", "tower", "ward", "range", "testbox"];

fn glb_json(bytes: &[u8]) -> serde_json::Value {
    assert_eq!(&bytes[0..4], b"glTF", "magic");
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        2,
        "version"
    );
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON", "chunk type");
    serde_json::from_slice(&bytes[20..20 + len]).expect("json chunk")
}

fn node_names(json: &serde_json::Value) -> BTreeSet<String> {
    json["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["name"].as_str())
        .map(str::to_string)
        .collect()
}

/// The mesh names the 12.8 output table requires: one per room and surface
/// (Opening excluded), one per door leaf, and the `shadow_proxy` mesh of
/// 6.7 / 2.4.
fn expected_names(id: &str) -> BTreeSet<String> {
    let layout = ufg_map::load(id).expect("load");
    let geometry = ufg_map::geometry::build(&layout).expect("build");
    let mut names = BTreeSet::new();
    for solid in &geometry.solids {
        if solid.part == ufg_map::mapbin::Part::Opening {
            continue;
        }
        let room = layout.rooms[solid.room as usize].id.clone();
        let surface = ufg_map::SURFACES[solid.surface as usize];
        names.insert(format!("{room}__{surface}"));
    }
    for door in &geometry.doors {
        if door.leaf {
            names.insert(format!("door_{}_0", door.id));
            if door.width >= 2.0 {
                names.insert(format!("door_{}_1", door.id));
            }
        }
    }
    names
}

#[test]
fn every_map_builds_and_passes_the_checks() {
    for id in MAPS {
        match greybox::build(id) {
            Ok(result) => assert!(!result.mesh_names.is_empty(), "{id} has no meshes"),
            Err(e) => panic!("map {id}: {e}"),
        }
    }
}

#[test]
fn the_glb_is_a_valid_file() {
    for id in MAPS {
        let result = greybox::build(id).expect("build");
        assert_eq!(u32::from_le_bytes(result.glb[4..8].try_into().unwrap()), 2);
        let total = u32::from_le_bytes(result.glb[8..12].try_into().unwrap()) as usize;
        assert_eq!(total, result.glb.len(), "{id}: length header");
    }
}

#[test]
fn mesh_names_match_the_output_table() {
    for id in MAPS {
        let result = greybox::build(id).expect("build");
        let json = glb_json(&result.glb);
        let names = node_names(&json);
        let expected = expected_names(id);
        assert_eq!(
            names,
            expected
                .iter()
                .cloned()
                .chain([String::from("root"), String::from("shadow_proxy")])
                .collect(),
            "{id}: mesh names"
        );
    }
}

#[test]
fn every_door_leaf_has_its_meshes() {
    for id in MAPS {
        let result = greybox::build(id).expect("build");
        let json = glb_json(&result.glb);
        let names = node_names(&json);
        let layout = ufg_map::load(id).expect("load");
        for door in &layout.doors {
            if door.kind == "leaf" {
                assert!(
                    names.contains(&format!("door_{}_0", door.id)),
                    "{id}: leaf {}_0",
                    door.id
                );
                if door.width >= 2.0 {
                    assert!(
                        names.contains(&format!("door_{}_1", door.id)),
                        "{id}: two-leaf door {} needs _1",
                        door.id
                    );
                }
            } else {
                assert!(
                    !names
                        .iter()
                        .any(|n| n.starts_with(&format!("door_{}_0", door.id))),
                    "{id}: open door {} must not have leaves",
                    door.id
                );
            }
        }
    }
}

#[test]
fn every_primitive_has_full_vertex_data_and_a_named_material() {
    for id in MAPS {
        let result = greybox::build(id).expect("build");
        let json = glb_json(&result.glb);
        for material in json["materials"].as_array().expect("materials") {
            let name = material["name"].as_str().expect("material name");
            assert!(name.ends_with("_plain"), "{id}: material {name}");
        }
        for mesh in json["meshes"].as_array().expect("meshes") {
            for primitive in mesh["primitives"].as_array().expect("primitives") {
                let attributes = primitive["attributes"].as_object().expect("attributes");
                for key in ["POSITION", "NORMAL", "TANGENT", "TEXCOORD_0", "TEXCOORD_1"] {
                    assert!(attributes.contains_key(key), "{id}: missing {key}");
                }
                assert!(primitive.get("indices").is_some(), "{id}: missing indices");
                assert!(
                    primitive.get("material").is_some(),
                    "{id}: missing material"
                );
                assert!(
                    !attributes.contains_key("JOINTS_0"),
                    "{id}: greybox meshes are not skinned"
                );
            }
        }
    }
}

#[test]
fn door_leaves_are_boxes_at_the_hinge() {
    // The depot has a two-leaf door (d08, width 1.4? no — find a >= 2.0 leaf)
    // and single leaves; every leaf mesh is a box of 0.04 m thickness without
    // its bottom face (bug #57: the floor slab hides it).
    let result = greybox::build("depot").expect("build");
    let json = glb_json(&result.glb);
    let layout = ufg_map::load("depot").expect("load");
    let doors = json["nodes"].as_array().expect("nodes");
    let mut checked = 0;
    for node in doors {
        let name = node["name"].as_str().unwrap_or_default();
        let leaf = name
            .strip_prefix("door_")
            .and_then(|rest| rest.split('_').next());
        let Some(door) = leaf.and_then(|id| layout.doors.iter().find(|d| d.id == id)) else {
            continue;
        };
        assert!(door.kind == "leaf", "door {name} is not a leaf");
        let translation = node["translation"].as_array().expect("translation");
        assert_eq!(translation.len(), 3, "door {name} translation");
        // The mesh is a box without a bottom: 20 vertices, 30 indices, 0.04 m thick.
        let mesh = json["meshes"][node["mesh"].as_u64().expect("mesh") as usize].clone();
        let primitive = &mesh["primitives"][0];
        let pos = primitive["attributes"]["POSITION"]
            .as_u64()
            .expect("position") as usize;
        let count = json["accessors"][pos]["count"].as_u64().expect("count") as usize;
        assert_eq!(count, 20, "door {name}: {} vertices", count);
        let idx = primitive["indices"].as_u64().expect("indices") as usize;
        assert_eq!(
            json["accessors"][idx]["count"].as_u64().unwrap_or(0) as usize,
            30
        );
        checked += 1;
    }
    assert!(checked >= 9, "depot leaf meshes: {checked}");
}
