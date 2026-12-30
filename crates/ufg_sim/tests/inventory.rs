//! WPN-01: inventory, loadout, magazines (SPEC 5.2).
//!
//! 15.7: expected values come from the specification tables, the tests use
//! the same data as the game (`load_all` reads `data/weapons.ron`).
#![allow(clippy::unwrap_used)]

use ufg_core::data::load_all;
use ufg_sim::inventory::{
    GRENADE_FLASH, GRENADE_FRAG, Gun, SIGHT_DOT, SIGHT_IRON, default_loadout, inventory_at_spawn,
    mag_word, reload,
};

fn gun(index: u8, magazine: u8, spare: [u8; 6]) -> Gun {
    Gun {
        weapon: index,
        sight: SIGHT_IRON,
        chambered: true,
        magazine,
        spare,
        auto: false,
    }
}

/// 5.1 first table, value by value: index, id, magazine, spare mags.
const SPEC_TABLE: [(u8, &str, i32, i32); 10] = [
    (0, "ar556", 30, 4),
    (1, "ak762", 30, 4),
    (2, "smg9", 30, 4),
    (3, "smg45", 25, 4),
    (4, "sg12", 7, 21),
    (5, "dmr762", 20, 3),
    (6, "bolt762", 5, 5),
    (7, "p9", 17, 3),
    (8, "p45", 12, 3),
    (9, "r357", 6, 3),
];

#[test]
fn weapons_ron_matches_the_spec_table() {
    let all = load_all().expect("load_all");
    for (index, id, magazine, spare_mags) in SPEC_TABLE {
        let w = all.weapons.get(index as usize).expect("row exists");
        assert_eq!(w.id, id, "index {index}");
        assert_eq!(w.magazine, magazine, "{id} magazine");
        assert_eq!(w.spare_mags, spare_mags, "{id} spare mags");
    }
}

#[test]
fn default_loadout_is_ar556_dot_p9_frag_flash() {
    let l = default_loadout();
    assert_eq!((l.primary, l.primary_sight, l.secondary), (0, SIGHT_DOT, 7));
    assert_eq!((l.grenade_a, l.grenade_b), (GRENADE_FRAG, GRENADE_FLASH));

    let inv = inventory_at_spawn(&l, &load_all().expect("load_all")).expect("default loadout");
    let primary = inv.guns[0];
    assert_eq!((primary.weapon, primary.sight), (0, SIGHT_DOT));
    assert!(primary.chambered);
    assert_eq!(primary.magazine, 30);
    assert_eq!(primary.spare, [30, 30, 30, 30, 0, 0]);
    assert!(primary.auto, "ar556 has the mode auto (5.1)");
    let secondary = inv.guns[1];
    assert_eq!((secondary.weapon, secondary.sight), (7, SIGHT_IRON));
    assert_eq!(secondary.magazine, 17);
    assert_eq!(secondary.spare, [17, 17, 17, 0, 0, 0]);
    assert_eq!(inv.grenades, [GRENADE_FRAG, GRENADE_FLASH]);
}

#[test]
fn every_weapon_is_available_from_the_first_start() {
    let all = load_all().expect("load_all");
    for (index, id, _, _) in SPEC_TABLE {
        if index > 6 {
            continue; // p9, p45, r357 are secondaries only (5.2)
        }
        let w = all.weapons.get(index as usize).expect("row exists");
        let sight = if w.sights.iter().any(|s| s == "iron") {
            SIGHT_IRON
        } else if w.sights.iter().any(|s| s == "dot") {
            SIGHT_DOT
        } else {
            2 // scope
        };
        let l = ufg_sim::inventory::Loadout {
            primary: index,
            primary_sight: sight,
            secondary: 8, // p45
            grenade_a: GRENADE_FRAG,
            grenade_b: GRENADE_FLASH,
        };
        let inv =
            inventory_at_spawn(&l, &all).unwrap_or_else(|e| panic!("{id} not available: {e}"));
        assert_eq!(inv.guns[0].weapon, index, "{id}");
        assert_eq!(inv.guns[0].magazine, u8::try_from(w.magazine).unwrap());
    }
}

#[test]
fn only_p9_p45_r357_are_secondary() {
    let all = load_all().expect("load_all");
    for index in [7_u8, 8, 9] {
        let l = ufg_sim::inventory::Loadout {
            primary: 1, // ak762
            primary_sight: SIGHT_IRON,
            secondary: index,
            grenade_a: GRENADE_FRAG,
            grenade_b: GRENADE_FLASH,
        };
        inventory_at_spawn(&l, &all).expect("pistol secondary");
    }
    for index in [0_u8, 5] {
        let l = ufg_sim::inventory::Loadout {
            primary: 1,
            primary_sight: SIGHT_IRON,
            secondary: index,
            grenade_a: GRENADE_FRAG,
            grenade_b: GRENADE_FLASH,
        };
        assert!(
            inventory_at_spawn(&l, &all).is_err(),
            "index {index} is no secondary"
        );
    }
    // A pistol is no primary (5.2: rifle, SMG, shotgun, marksman or bolt).
    let l = ufg_sim::inventory::Loadout {
        primary: 7,
        primary_sight: SIGHT_IRON,
        secondary: 7,
        grenade_a: GRENADE_FRAG,
        grenade_b: GRENADE_FLASH,
    };
    assert!(inventory_at_spawn(&l, &all).is_err());
}

#[test]
fn reload_takes_the_fullest_spare_and_returns_the_removed() {
    let all = load_all().expect("load_all");
    // Magazine 3 of 30, spares 30, 25, 20, chamber loaded.
    let g = gun(0, 3, [30, 25, 20, 0, 0, 0]);
    let n = reload(0, &all, &g).expect("reload");
    // The fullest spare (30) goes in; the removed magazine (3) returns to
    // the first unused entry; the chamber keeps its round: 30 + 1.
    assert_eq!(n.magazine, 30);
    assert_eq!(n.spare, [3, 25, 20, 0, 0, 0]);
    assert!(
        n.chambered,
        "reloaded with a round in the chamber holds magazine + 1"
    );
}

#[test]
fn reload_with_an_empty_magazine_returns_nothing() {
    let all = load_all().expect("load_all");
    let g = gun(0, 0, [20, 10, 0, 0, 0, 0]);
    let n = reload(0, &all, &g).expect("reload");
    assert_eq!(n.magazine, 20);
    assert_eq!(n.spare, [0, 10, 0, 0, 0, 0]);
}

#[test]
fn reload_needs_a_spare_and_a_magazine_not_full() {
    let all = load_all().expect("load_all");
    let no_spare = gun(0, 5, [0; 6]);
    assert!(reload(0, &all, &no_spare).is_err());
    let full = gun(0, 30, [30, 30, 30, 30, 0, 0]);
    assert!(reload(0, &all, &full).is_err());
}

#[test]
fn sg12_fills_the_tube_from_loose_shells() {
    let all = load_all().expect("load_all");
    // Tube 2 of 7, one entry of 21 loose shells.
    let g = gun(4, 2, [21, 0, 0, 0, 0, 0]);
    let n = reload(4, &all, &g).expect("reload");
    assert_eq!(n.magazine, 7, "tube full");
    assert_eq!(
        n.spare[0], 18,
        "five shells went in, the two tube shells return"
    );
}

#[test]
fn r357_takes_one_speed_loader_and_drops_the_rest() {
    let all = load_all().expect("load_all");
    // Cylinder 2 of 6, three full loaders.
    let g = gun(9, 2, [6, 6, 6, 0, 0, 0]);
    let n = reload(9, &all, &g).expect("reload");
    assert_eq!(n.magazine, 6);
    assert_eq!(
        n.spare,
        [0, 6, 6, 0, 0, 0],
        "one loader used, cylinder rounds dropped"
    );
}

#[test]
fn mag_check_shows_one_word_by_ratio() {
    // 5.2 table: >= 0.95 Full, >= 0.65 More than half, >= 0.35 About
    // half, > 0 Low, 0 Empty. Capacity 20 gives exact boundaries.
    assert_eq!(mag_word(20, 20), "Full");
    assert_eq!(mag_word(19, 20), "Full");
    assert_eq!(mag_word(18, 20), "More than half");
    assert_eq!(mag_word(13, 20), "More than half");
    assert_eq!(mag_word(12, 20), "About half");
    assert_eq!(mag_word(7, 20), "About half");
    assert_eq!(mag_word(6, 20), "Low");
    assert_eq!(mag_word(1, 20), "Low");
    assert_eq!(mag_word(0, 20), "Empty");
}
