//! SPEC.md 5.5 (Damage) and 5.7 (Health) — damage, death, regeneration
//! and friendly fire. Task DMG-02.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (`load_all`, `shot_damage`,
//! `regen`, `damage_factor`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::{AllData, Hitboxes, Mode, Weapon};
use ufg_sim::dmg::{
    Health, MAX_HP, REGEN_DELAY_TICKS, apply_damage, best_zone_factor, damage_factor, is_dead,
    regen, shot_damage,
};

fn all() -> AllData {
    ufg_core::data::load_all().expect("load_all")
}

fn weapon<'a>(all: &'a AllData, id: &str) -> &'a Weapon {
    all.weapons.iter().find(|w| w.id == id).expect(id)
}

fn hitboxes() -> Hitboxes {
    all().hitboxes
}

fn mode<'a>(all: &'a AllData, id: &str) -> &'a Mode {
    all.modes.modes.iter().find(|m| m.id == id).expect(id)
}

/// The rows of the `stk` table of the spec: id, distance, the four
/// shot counts (Head, Chest, Abdomen, Leg).
fn stk_rows() -> Vec<(String, f64, [u32; 4])> {
    let spec = include_str!("../../../docs/spec/05-combat.md");
    let mut rows = Vec::new();
    let mut collecting = false;
    let mut header = true;
    for line in spec.lines() {
        if line.starts_with("<!-- table:") {
            collecting = line == "<!-- table:stk -->";
            header = true;
            continue;
        }
        if !collecting {
            continue;
        }
        if !line.starts_with('|') {
            if !rows.is_empty() {
                break;
            }
            continue;
        }
        if header {
            header = false;
            continue;
        }
        if line.replace(['|', '-', ' ', ':'], "").is_empty() {
            continue;
        }
        let cells: Vec<&str> = line
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().trim_matches('`'))
            .collect();
        rows.push((
            cells[0].to_string(),
            cells[1].parse().expect("distance"),
            [
                cells[2].parse().expect("head"),
                cells[3].parse().expect("chest"),
                cells[4].parse().expect("abdomen"),
                cells[5].parse().expect("leg"),
            ],
        ));
    }
    rows
}

/// The done-when of 16-tasks: the shots-to-kill table. For every row,
/// the damage of one hit is `base · zone · max(0.35, (speed / muzzle)^1.5)`
/// with the 5.5 speed formula `v0 · exp(−k·x)` at the real distance,
/// rounded up; the shots to kill 100 HP are `ceil(100 / damage)`.
#[test]
fn shots_to_kill_table() {
    let all = all();
    let hb = hitboxes();
    let rows = stk_rows();
    assert_eq!(rows.len(), 11, "the stk table has 11 rows");

    // Column order of the table: Head, Chest, Abdomen, Leg.
    let zones = ["head", "chest", "abdomen", "leg"];
    for (id, distance, expected) in rows.iter() {
        let w = weapon(&all, id);
        for (col, zone) in zones.iter().enumerate() {
            let speed = w.muzzle_speed * (-w.drag_k * distance).exp();
            let dmg = shot_damage(w, zone_factor_of(&hb, zone), speed, false);
            let shots = (f64::from(MAX_HP) / f64::from(dmg)).ceil() as u32;
            assert_eq!(
                shots, expected[col],
                "{id} at {distance} m in {zone}: {shots} shots, damage {dmg}"
            );
        }
    }
}

fn zone_factor_of(hb: &Hitboxes, zone: &str) -> f64 {
    hb.zones.iter().find(|z| z.name == zone).expect(zone).factor
}

/// 5.5 Damage: one projectile damages a player at most once, at the
/// hitbox with the highest factor along its path through the body.
#[test]
fn one_hit_at_the_highest_factor() {
    let hb = hitboxes();
    // A path through abdomen and chest: chest (1.25) is the best hit.
    let factor = best_zone_factor(&hb, &["abdomen", "chest"]);
    assert!((factor - 1.25).abs() < 1e-9);
    // A path through foot, chest and head: head (4.0) is the best hit.
    let factor = best_zone_factor(&hb, &["foot", "chest", "head"]);
    assert!((factor - 4.0).abs() < 1e-9);
    // The capsule-to-zone mapping of the table: upper arm and forearm
    // are Arm (0.7), thigh and calf are Leg (0.7), foot is Foot (0.5).
    use ufg_sim::dmg::zone_factor;
    for capsule in ["upper_arm_l", "upper_arm_r", "forearm_l", "forearm_r"] {
        assert!((zone_factor(&hb, capsule) - 0.7).abs() < 1e-9, "{capsule}");
    }
    for capsule in ["thigh_l", "thigh_r", "calf_l", "calf_r"] {
        assert!((zone_factor(&hb, capsule) - 0.7).abs() < 1e-9, "{capsule}");
    }
    assert!((zone_factor(&hb, "foot_r") - 0.5).abs() < 1e-9);
}

/// 5.5 Damage: the formula itself. The speed factor has the floor 0.35
/// and a passing shot is multiplied by 0.7; the result is rounded up.
#[test]
fn damage_formula() {
    let all = all();
    let w = weapon(&all, "p9");
    // At the muzzle speed the factor is 1: 31 · 1.0 = 31.
    assert_eq!(shot_damage(w, 1.0, w.muzzle_speed, false), 31);
    // Half the muzzle speed: (0.5)^1.5 = 0.3536 > 0.35, so 31 · 0.3536
    // = 10.96 → 11.
    assert_eq!(shot_damage(w, 1.0, w.muzzle_speed * 0.5, false), 11);
    // The floor: at 0.1 of the muzzle speed (0.0316 < 0.35) the factor
    // is 0.35: 31 · 0.35 = 10.85 → 11.
    assert_eq!(shot_damage(w, 1.0, w.muzzle_speed * 0.1, false), 11);
    // Through a surface: 31 · 0.7 = 21.7 → 22.
    assert_eq!(shot_damage(w, 1.0, w.muzzle_speed, true), 22);
}

/// 5.7 Health: damage, death and regeneration. Regeneration starts
/// 6 s after the last damage; with `n` ticks since the start health
/// increases by 1 in every tick in which `floor(n · 10 / 64)` increases.
#[test]
fn health_damage_and_regeneration() {
    let mut h = Health::new();
    assert_eq!(h.hp, MAX_HP);

    // A chest hit of 22: 100 − 22 = 78, and the body is not dead.
    h = apply_damage(&h, 22.0, 100);
    assert_eq!(h.hp, 78.0);
    assert!(!is_dead(&h));

    // Death at 0: 78 − 78 = 0.
    h = apply_damage(&h, 78.0, 200);
    assert_eq!(h.hp, 0.0);
    assert!(is_dead(&h));

    // Regeneration: no gain before the 6 s delay; then floor(n·10/64).
    let h = Health {
        hp: 50.0,
        last_damage_tick: 0,
    };
    assert_eq!(regen(&h, REGEN_DELAY_TICKS, true).hp, 50.0);
    assert_eq!(regen(&h, REGEN_DELAY_TICKS + 1, true).hp, 50.0); // floor(10/64) = 0
    assert_eq!(regen(&h, REGEN_DELAY_TICKS + 7, true).hp, 51.0); // floor(70/64) = 1
    assert_eq!(regen(&h, REGEN_DELAY_TICKS + 64, true).hp, 60.0); // floor(640/64) = 10
    assert_eq!(regen(&h, REGEN_DELAY_TICKS + 700, true).hp, MAX_HP); // capped at 100
    // Bomb: no regeneration at all.
    assert_eq!(regen(&h, REGEN_DELAY_TICKS + 700, false).hp, 50.0);
}

/// 5.7 Health: friendly fire. Bomb 100 %, Team Deathmatch 0 % for the
/// same team, a mode without teams damages everyone, own grenades
/// always damage the thrower.
#[test]
fn friendly_fire_rules() {
    let all = all();
    let bomb = mode(&all, "bomb");
    let tdm = mode(&all, "tdm");
    let ffa = mode(&all, "ffa");

    // Bomb: 100 % for the same team.
    assert!((damage_factor(bomb, Some(0), Some(0), false) - 1.0).abs() < 1e-9);
    // Team Deathmatch: 0 % for the same team, 100 % for another.
    assert!((damage_factor(tdm, Some(0), Some(0), false) - 0.0).abs() < 1e-9);
    assert!((damage_factor(tdm, Some(0), Some(1), false) - 1.0).abs() < 1e-9);
    // Free-for-all (no teams): everyone takes damage.
    assert!((damage_factor(ffa, Some(0), Some(0), false) - 1.0).abs() < 1e-9);
    // Own grenades always damage the thrower, in every mode.
    for m in [bomb, tdm, ffa] {
        assert!((damage_factor(m, Some(0), Some(0), true) - 1.0).abs() < 1e-9);
    }
    // Bomb has no regeneration, the other modes do (5.7).
    assert!(!bomb.regeneration);
    assert!(tdm.regeneration);
}
