//! WPN-02: the weapon state machine (SPEC 5.3).
//!
//! 15.7: expected values come from the specification tables (5.1 fire
//! rates, reload times, draw and holster times), the tests use the same
//! functions and data as the game (`load_all`).
#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]

use ufg_core::data::load_all;
use ufg_sim::inventory::{Gun, Inventory};
use ufg_sim::weapon::{Action, Held, WeaponInput, new_state, step_weapon};

/// 5.1 first table: index, id, rate rpm, magazine.
const FIREARMS: [(u8, &str, f64, u8); 10] = [
    (0, "ar556", 800.0, 30),
    (1, "ak762", 600.0, 30),
    (2, "smg9", 850.0, 30),
    (3, "smg45", 650.0, 25),
    (4, "sg12", 70.0, 7),
    (5, "dmr762", 360.0, 20),
    (6, "bolt762", 45.0, 5),
    (7, "p9", 420.0, 17),
    (8, "p45", 360.0, 12),
    (9, "r357", 180.0, 6),
];

/// 5.1 reload times: kept, empty seconds. sg12 uses the shell formula.
const RELOAD: [(u8, f64, f64); 10] = [
    (0, 2.10, 2.70),
    (1, 2.40, 3.10),
    (2, 2.00, 2.60),
    (3, 2.10, 2.70),
    (4, 0.0, 0.0), // 0.50 + 0.55/shell + 0.40, empty +0.50 pump
    (5, 2.50, 3.20),
    (6, 2.90, 3.60),
    (7, 1.60, 1.95),
    (8, 1.65, 2.00),
    (9, 2.90, 2.90),
];

fn ticks(seconds: f64) -> u32 {
    (seconds * 64.0).round().max(1.0) as u32
}

fn inventory(index: u8, magazine: u8, spare: [u8; 6], auto: bool) -> Inventory {
    Inventory {
        guns: [
            Gun {
                weapon: index,
                sight: 0,
                chambered: magazine > 0 || auto,
                magazine,
                spare,
                auto,
            },
            Gun {
                weapon: 7,
                sight: 0,
                chambered: true,
                magazine: 17,
                spare: [17, 17, 17, 0, 0, 0],
                auto: false,
            },
        ],
        grenades: [0, 1],
    }
}

/// 5.3: "the interval is 3840 / rpm ticks".
fn rate(index: u8) -> f64 {
    3840.0 / FIREARMS[index as usize].2
}

/// Runs the weapon with `fire` held and one press on every Ready tick.
/// Returns the ticks of the shots.
fn fire_ticks(index: u8, hold: bool, run: u32) -> Result<Vec<u32>, String> {
    let all = load_all().map_err(|e| e.to_string())?;
    let auto = matches!(index, 0..=3);
    let cap = FIREARMS[index as usize].3;
    let mut inv = inventory(index, cap, [cap, cap, cap, cap, 0, 0], auto);
    let mut state = new_state(Held::Primary);
    let mut shots = Vec::new();
    let mut seen = 0_u32;
    for tick in 1..=run {
        let mut input = WeaponInput::default();
        input.fire = hold;
        // A press on every tick: the state machine fires on the first
        // Ready tick, so the measured interval is the machine's own.
        input.fire_press = true;
        step_weapon(&mut state, &input, tick, &mut inv, &all).map_err(|e| e.to_string())?;
        if state.shots > seen {
            shots.push(tick);
            seen = state.shots;
        }
    }
    Ok(shots)
}

#[test]
fn fire_rate_is_exact_to_one_tick_for_every_weapon() {
    for (index, id, _, cap) in FIREARMS {
        let expected = rate(index);
        let shots = fire_ticks(index, true, 400).expect("fire ticks");
        assert!(shots.len() >= 3, "{id}: only {} shots", shots.len());
        for pair in shots.windows(2) {
            let gap = f64::from(pair[1] - pair[0]);
            assert!(
                (gap - expected).abs() <= 1.0,
                "{id}: interval {gap} ticks, expected {expected} ± 1, shots {shots:?}"
            );
        }
        let span = f64::from(shots[shots.len() - 1] - shots[0]) / (shots.len() - 1) as f64;
        assert!(
            (span - expected).abs() <= 1.0,
            "{id}: average {span}, expected {expected}"
        );
        let _ = cap;
    }
}

#[test]
fn reload_times_are_exact_to_one_tick() {
    for (index, kept, empty) in RELOAD {
        let cap = FIREARMS[index as usize].3;
        let id = FIREARMS[index as usize].1;
        // kept: one round in the tube, spares full.
        let run = 400;
        for (variant, seconds) in [
            (
                true,
                if index == 4 {
                    0.50 + 0.55 * f64::from(cap - 1) + 0.40
                } else {
                    kept
                },
            ),
            (
                false,
                if index == 4 {
                    0.50 + 0.55 * f64::from(cap) + 0.40 + 0.50
                } else {
                    empty
                },
            ),
        ] {
            let all = load_all().expect("load_all");
            let magazine = if variant { 1 } else { 0 };
            let spare = if index == 4 {
                [21, 0, 0, 0, 0, 0]
            } else {
                [cap, cap, cap, 0, 0, 0]
            };
            let mut inv = inventory(index, magazine, spare, false);
            inv.guns[0].chambered = variant;
            let mut state = new_state(Held::Primary);
            let mut input = WeaponInput::default();
            input.reload_press = true;
            step_weapon(&mut state, &input, 1, &mut inv, &all).expect("start reload");
            assert_eq!(state.action, Action::Reloading, "{id}");
            let want = ticks(seconds);
            let mut done = None;
            for tick in 2..=run {
                let idle = WeaponInput::default();
                step_weapon(&mut state, &idle, tick, &mut inv, &all).expect("step");
                if state.action != Action::Reloading {
                    done = Some(tick - 1);
                    break;
                }
            }
            let done = done.unwrap_or_else(|| panic!("{id}: reload never finished"));
            assert!(
                i64::from(done).abs_diff(i64::from(want)) <= 1,
                "{id} {} reload: {done} ticks, expected {want} ± 1",
                if variant { "kept" } else { "empty" }
            );
            assert_eq!(inv.guns[0].magazine, cap, "{id} reload fills the magazine");
        }
    }
}

#[test]
fn stress_changes_the_reload_time() {
    // 5.3 Stress: < 0.35 calm 1.00, 0.35 to 0.70 hurried 0.90, > 0.70
    // panicked 1.20. ar556 kept 2.10 s.
    for (stress, factor, want) in [
        (0.1_f32, 1.00_f32, ticks(2.10)),
        (0.5, 0.90, ticks(2.10 * 0.90)),
        (0.8, 1.20, ticks(2.10 * 1.20)),
    ] {
        let all = load_all().expect("load_all");
        let mut inv = inventory(0, 15, [30, 30, 30, 30, 0, 0], true);
        let mut state = new_state(Held::Primary);
        let mut input = WeaponInput::default();
        input.reload_press = true;
        input.stress = stress;
        step_weapon(&mut state, &input, 1, &mut inv, &all).expect("start");
        assert_eq!(u32::from(state.action_ticks), want, "stress {stress}");
        assert_eq!(
            state.reload_factor,
            if factor == 1.0 {
                0
            } else if factor == 0.9 {
                1
            } else {
                2
            }
        );
    }
}

#[test]
fn a_press_in_the_last_six_ticks_fires_on_ready() {
    // p9: 420 rpm → interval 9.14 ticks; whole 9.
    let all = load_all().expect("load_all");
    let mut inv = inventory(7, 17, [17, 17, 17, 0, 0, 0], false);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.fire_press = true;
    input.fire = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("shot 1");
    assert_eq!(state.shots, 1);
    assert_eq!(state.action, Action::Firing);
    // Press in the last 6 ticks (remaining <= 6).
    let mut press = WeaponInput::default();
    press.fire_press = true;
    step_weapon(&mut state, &press, 6, &mut inv, &all).expect("buffered press");
    assert!(state.fire_buffer_until > 0);
    // Run to the first Ready tick; the remembered press fires there.
    let mut shots = Vec::new();
    let mut seen = 1_u32;
    for tick in 7..=30 {
        let idle = WeaponInput::default();
        step_weapon(&mut state, &idle, tick, &mut inv, &all).expect("step");
        if state.shots > seen {
            shots.push(tick);
            seen = state.shots;
        }
    }
    assert_eq!(shots.len(), 1, "the buffered press fires");
    assert!(
        shots[0] <= 11,
        "fires on the first Ready tick, got {}",
        shots[0]
    );
}

#[test]
fn empty_chamber_is_a_dry_click() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(7, 0, [0, 0, 0, 0, 0, 0], false);
    inv.guns[0].chambered = false;
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.fire_press = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Ready, "dry click changes nothing");
    assert_eq!(state.shots, 0);
}

#[test]
fn fire_mode_toggles_auto_and_semi() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.fire_mode_press = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("toggle");
    assert!(!inv.guns[0].auto);
    // Holding fire now fires one shot per press only.
    let mut shots = 0_u32;
    for tick in 2..=40 {
        let mut input = WeaponInput::default();
        input.fire = true;
        input.fire_press = state.action == Action::Ready;
        step_weapon(&mut state, &input, tick, &mut inv, &all).expect("step");
        shots = shots.max(state.shots);
    }
    let shots = shots.max(state.shots);
    // 40 ticks at 4.8 ticks per shot would give ~8; semi gives a handful.
    assert!(
        shots < 8,
        "semi fires {} shots, expected fewer than 8",
        shots
    );
}

#[test]
fn holster_then_draw_uses_the_table_times() {
    // ar556 holster 0.40 s = 26 ticks; p9 draw 0.35 s = 22 ticks.
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.select = Some(Held::Secondary);
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("select");
    assert_eq!(state.action, Action::Holster);
    assert_eq!(u32::from(state.action_ticks), ticks(0.40));
    // Still holstering one tick before the end.
    let idle = WeaponInput::default();
    step_weapon(&mut state, &idle, 26, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Holster);
    step_weapon(&mut state, &idle, 27, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Draw);
    assert_eq!(u32::from(state.action_ticks), ticks(0.35));
    step_weapon(&mut state, &idle, 27 + ticks(0.35), &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Ready);
    assert_eq!(state.held, Held::Secondary);
}

#[test]
fn knife_draw_and_holster_are_fixed() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.select = Some(Held::Knife);
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("select");
    assert_eq!(state.action, Action::Holster);
    assert_eq!(u32::from(state.action_ticks), ticks(0.40));
    let idle = WeaponInput::default();
    step_weapon(&mut state, &idle, 27, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Draw);
    assert_eq!(
        u32::from(state.action_ticks),
        ticks(0.35),
        "knife draws in 0.35 s"
    );
}

#[test]
fn reload_cancel_rules() {
    // ar556 kept: magazine out at 0.55 s = 35 ticks.
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 15, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.reload_press = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("start");
    // Cancel before "magazine out": nothing changes.
    let mut cancel = WeaponInput::default();
    cancel.sprint_press = true;
    step_weapon(&mut state, &cancel, 10, &mut inv, &all).expect("cancel");
    assert_eq!(state.action, Action::Ready);
    assert_eq!(state.reload_stage, 0);
    assert_eq!(inv.guns[0].magazine, 15);
    // Reload again, cancel after "out": no magazine, next reload at "in".
    input = WeaponInput::default();
    input.reload_press = true;
    step_weapon(&mut state, &input, 20, &mut inv, &all).expect("start");
    let idle = WeaponInput::default();
    step_weapon(&mut state, &idle, 60, &mut inv, &all).expect("out");
    assert_eq!(state.reload_stage, 1);
    assert_eq!(inv.guns[0].magazine, 0);
    cancel = WeaponInput::default();
    cancel.melee_press = true;
    step_weapon(&mut state, &cancel, 70, &mut inv, &all).expect("cancel");
    assert_eq!(state.action, Action::Melee, "melee cancels the reload");
    assert_eq!(state.reload_stage, 2, "the next reload starts at in");
}

#[test]
fn select_beats_melee_in_the_same_tick() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.select = Some(Held::Secondary);
    input.melee_press = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Holster, "select wins");
}

#[test]
fn blocked_while_near_a_wall() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.blocked = true;
    input.fire = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::Blocked);
    assert_eq!(state.shots, 0, "no fire while blocked");
    let idle = WeaponInput::default();
    step_weapon(&mut state, &idle, 2, &mut inv, &all).expect("free");
    assert_eq!(state.action, Action::Ready);
}

#[test]
fn mag_check_last_1_2_s_and_fire_cancels() {
    let all = load_all().expect("load_all");
    let mut inv = inventory(0, 30, [30, 30, 30, 30, 0, 0], true);
    let mut state = new_state(Held::Primary);
    let mut input = WeaponInput::default();
    input.mag_check_press = true;
    step_weapon(&mut state, &input, 1, &mut inv, &all).expect("step");
    assert_eq!(state.action, Action::MagCheck);
    assert_eq!(u32::from(state.action_ticks), ticks(1.2));
    let mut fire = WeaponInput::default();
    fire.fire_press = true;
    step_weapon(&mut state, &fire, 10, &mut inv, &all).expect("fire cancels");
    assert_eq!(state.shots, 1, "FIRE cancels MagCheck");
}
