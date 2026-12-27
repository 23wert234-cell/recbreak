//! SPEC.md 2.3 done-when: every data file loads and validates; a broken
//! range reports the file, the line and the rule.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data;

#[test]
fn every_data_file_loads_and_validates() {
    let all = data::load_all().expect("every data file must load and validate");
    // Spot-check spec values a broken file would change.
    assert_eq!(all.player.movement.walk, 2.6);
    assert_eq!(all.weapons.len(), 10);
    assert_eq!(all.maps.len(), 5);
    assert_eq!(all.modes.modes.len(), 4);
    assert_eq!(all.zombies.kinds.len(), 4);
}

#[test]
fn broken_range_reports_file_line_and_rule() {
    let broken = data::PLAYER_RON.replace("walk: 2.6", "walk: -1.0");
    let err = match data::parse_file("player.ron", &broken) {
        Err(e) => e,
        Ok(_) => panic!("expected a DataError"),
    };
    assert_eq!(err.file, "player.ron");
    assert!(
        err.rule.contains("walk"),
        "rule names the field, got: {}",
        err.rule
    );
    let expected = broken
        .lines()
        .position(|l| l.contains("walk: -1.0"))
        .expect("needle present")
        + 1;
    assert_eq!(err.line, expected, "line of the broken range");
}

#[test]
fn broken_syntax_reports_file_line_and_rule() {
    let broken = format!("{}\n((( }}\n", data::CAMERA_RON); // stray tokens after the top-level map
    let err = match data::parse_file("camera.ron", &broken) {
        Err(e) => e,
        Ok(_) => panic!("expected a DataError"),
    };
    assert_eq!(err.file, "camera.ron");
    assert!(
        err.rule.starts_with("parse error"),
        "rule marks the parse failure: {}",
        err.rule
    );
    assert!(err.line >= 1);
}

#[test]
fn broken_door_reference_reports_file_line_and_rule() {
    let broken = data::DEPOT_RON.replace("b: \"D02\"", "b: \"D99\"");
    let err = match data::parse_file("depot", &broken) {
        Err(e) => e,
        Ok(_) => panic!("expected a DataError"),
    };
    assert_eq!(err.file, "depot");
    assert!(
        err.rule.contains("endpoint"),
        "rule names the door endpoint, got {:?} at line {}",
        err.rule,
        err.line
    );
    let expected = broken
        .lines()
        .position(|l| l.contains("b: \"D99\""))
        .expect("needle present")
        + 1;
    assert_eq!(err.line, expected);
}

#[test]
fn data_hash_is_stable_and_excludes_presentation_files() {
    let h = data::data_hash();
    assert_eq!(h, data::data_hash(), "hash is deterministic");
    assert_ne!(h, [0u8; 32]);
}

/// Every data file except the six presentation files (2.3) is in DATA_HASH.
#[test]
fn gameplay_files_are_every_data_file_except_presentation() {
    let strings_en = include_str!("../../../data/strings/en.ron");
    let all: Vec<(&str, &str)> = vec![
        ("player.ron", data::PLAYER_RON),
        ("camera.ron", data::CAMERA_RON),
        ("weapons.ron", data::WEAPONS_RON),
        ("surfaces.ron", data::SURFACES_RON),
        ("grenades.ron", data::GRENADES_RON),
        ("hitboxes.ron", data::HITBOXES_RON),
        ("quality.ron", data::QUALITY_RON),
        ("lens.ron", data::LENS_RON),
        ("materials.ron", data::MATERIALS_RON),
        ("anims.ron", data::ANIMS_RON),
        ("sounds.ron", data::SOUNDS_RON),
        ("bots.ron", data::BOTS_RON),
        ("modes.ron", data::MODES_RON),
        ("zombies.ron", data::ZOMBIES_RON),
        ("maps/depot.layout.ron", data::DEPOT_RON),
        ("maps/tower.layout.ron", data::TOWER_RON),
        ("maps/ward.layout.ron", data::WARD_RON),
        ("maps/range.layout.ron", data::RANGE_RON),
        ("maps/testbox.layout.ron", data::TESTBOX_RON),
        ("strings/en.ron", strings_en),
    ];
    let presentation = [
        "quality.ron",
        "lens.ron",
        "materials.ron",
        "anims.ron",
        "sounds.ron",
        "strings/en.ron",
    ];
    let mut expected: Vec<&str> = all
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| !presentation.contains(n))
        .collect();
    expected.sort_unstable();
    let mut actual: Vec<&str> = data::GAMEPLAY_FILES.iter().map(|(n, _)| *n).collect();
    actual.sort_unstable();
    assert_eq!(expected, actual, "DATA_HASH file list");
}

/// `.gitattributes` keeps line endings uniform so Windows and Linux agree on
/// every hash (fix 4).
#[test]
fn gitattributes_normalises_and_no_data_file_has_cr() {
    let gitattributes = include_str!("../../../.gitattributes");
    assert!(
        gitattributes.contains("* text=auto eol=lf"),
        "gitattributes rule"
    );
    let strings_en = include_str!("../../../data/strings/en.ron");
    let all: Vec<(&str, &str)> = vec![
        ("player.ron", data::PLAYER_RON),
        ("camera.ron", data::CAMERA_RON),
        ("weapons.ron", data::WEAPONS_RON),
        ("surfaces.ron", data::SURFACES_RON),
        ("grenades.ron", data::GRENADES_RON),
        ("hitboxes.ron", data::HITBOXES_RON),
        ("quality.ron", data::QUALITY_RON),
        ("lens.ron", data::LENS_RON),
        ("materials.ron", data::MATERIALS_RON),
        ("anims.ron", data::ANIMS_RON),
        ("sounds.ron", data::SOUNDS_RON),
        ("bots.ron", data::BOTS_RON),
        ("modes.ron", data::MODES_RON),
        ("zombies.ron", data::ZOMBIES_RON),
        ("maps/depot.layout.ron", data::DEPOT_RON),
        ("maps/tower.layout.ron", data::TOWER_RON),
        ("maps/ward.layout.ron", data::WARD_RON),
        ("maps/range.layout.ron", data::RANGE_RON),
        ("maps/testbox.layout.ron", data::TESTBOX_RON),
        ("strings/en.ron", strings_en),
    ];
    for (name, text) in all {
        assert!(!text.contains('\r'), "{name} contains CR");
    }
}
