//! DMG-03: Stress (SPEC 5.3).
//!
//! 15.7: expected values come from the specification tables (the event
//! increase table and the reload variant table of 5.3 Stress), the
//! tests use the same functions and data as the game.
#![allow(clippy::unwrap_used)]

use ufg_core::data::load_all;
use ufg_sim::inventory::{Gun, Inventory};
use ufg_sim::stress::{DECAY_PER_SECOND, Stress, TICKS_PER_SECOND};
use ufg_sim::weapon::{Action, Held, WeaponInput, new_state, step_weapon};

fn ticks(seconds: f64) -> u32 {
    (seconds * 64.0).round().max(1.0) as u32
}

fn inventory() -> Inventory {
    Inventory {
        guns: [
            Gun {
                weapon: 0,
                sight: 0,
                chambered: true,
                magazine: 15,
                spare: [30, 30, 30, 30, 0, 0],
                auto: true,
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

/// 5.3 Stress: "falls by 0.12 per second".
#[test]
fn decay_is_exact() {
    let mut s = Stress { value: 1.0 };
    // One second (64 ticks, 1.6): falls by exactly 0.12.
    s.decay(64);
    assert!(
        (s.value - (1.0 - DECAY_PER_SECOND)).abs() < 1e-6,
        "after 1 s: {}",
        s.value
    );
    // Half a second: 0.06.
    let mut s2 = Stress { value: 1.0 };
    s2.decay(32);
    assert!(
        (s2.value - 0.94).abs() < 1e-6,
        "after 32 ticks: {}",
        s2.value
    );
    // Never below 0.
    let mut s3 = Stress { value: 0.05 };
    s3.decay(640);
    assert_eq!(s3.value, 0.0);
    assert_eq!(TICKS_PER_SECOND as u32, 64);
}

/// 5.3 Stress event table, value by value.
#[test]
fn event_increases_match_the_table() {
    // Enemy bullet passes within 1.5 m of the camera, once per bullet:
    // 0.10.
    let mut s = Stress::new();
    s.bullet_near_pass();
    assert!((s.value - 0.10).abs() < 1e-6, "near pass: {}", s.value);
    // Once per bullet: two bullets give 0.20.
    s.bullet_near_pass();
    assert!((s.value - 0.20).abs() < 1e-6, "two passes: {}", s.value);

    // Bullet impact within 1.0 m: 0.08. At 1.0 m it still counts.
    let mut s = Stress::new();
    s.bullet_impact(0.5);
    assert!((s.value - 0.08).abs() < 1e-6, "impact: {}", s.value);
    let mut s = Stress::new();
    s.bullet_impact(1.0);
    assert!(
        (s.value - 0.08).abs() < 1e-6,
        "impact at 1.0 m: {}",
        s.value
    );
    // Outside 1.0 m: nothing.
    let mut s = Stress::new();
    s.bullet_impact(1.5);
    assert_eq!(s.value, 0.0, "impact at 1.5 m");

    // Taking damage: 0.30.
    let mut s = Stress::new();
    s.took_damage();
    assert!((s.value - 0.30).abs() < 1e-6, "damage: {}", s.value);
}

/// 5.3 Stress: explosion gives `0.6 · sat(1 − distance / 15 m)`.
#[test]
fn explosion_follows_the_formula() {
    for (distance_m, want) in [
        (0.0_f32, 0.6_f32), // sat(1) = 1
        (3.75, 0.45),       // sat(1 − 0.25) = 0.75
        (7.5, 0.30),        // sat(0.5)
        (11.25, 0.15),      // sat(0.25)
        (15.0, 0.0),        // sat(0)
        (30.0, 0.0),        // sat(−1) = 0, never negative
    ] {
        let mut s = Stress::new();
        s.explosion(distance_m);
        assert!(
            (s.value - want).abs() < 1e-6,
            "explosion at {distance_m} m: {} expected {want}",
            s.value
        );
    }
}

/// 5.3: `Stress.value` is 0..1 — the value clamps at both ends.
#[test]
fn value_stays_in_0_to_1() {
    let mut s = Stress::new();
    for _ in 0..20 {
        s.took_damage();
    }
    assert_eq!(s.value, 1.0, "clamps at 1");
    s.explosion(0.0);
    assert_eq!(s.value, 1.0, "still 1");
}

/// 5.3 Stress reload variant table: < 0.35 calm 1.00, 0.35 to 0.70
/// hurried 0.90, > 0.70 panicked 1.20, tested through the real reload
/// start in `step_weapon`. ar556 kept reload 2.10 s (5.1).
#[test]
fn stress_selects_the_reload_variant() {
    let all = load_all().expect("load_all");
    for (value, factor, code) in [
        (0.34_f32, 1.0_f32, 0_u8), // just under 0.35: calm
        (0.35, 0.9, 1),            // 0.35: hurried
        (0.70, 0.9, 1),            // 0.70: hurried
        (0.71, 1.2, 2),            // just over 0.70: panicked
        (1.0, 1.2, 2),
    ] {
        let mut inv = inventory();
        let mut state = new_state(Held::Primary);
        let input = WeaponInput {
            reload_press: true,
            stress: value,
            ..Default::default()
        };
        step_weapon(&mut state, &input, 1, &mut inv, &all).expect("start");
        assert_eq!(state.action, Action::Reloading, "stress {value}");
        assert_eq!(state.reload_factor, code, "stress {value}");
        let want = ticks(2.10 * f64::from(factor));
        assert_eq!(u32::from(state.action_ticks), want, "stress {value}: time");
    }
}

/// The reload variant is chosen at reload start from the accumulated
/// events (5.3: "Stress at reload start").
#[test]
fn stress_builds_up_from_events_to_panicked_reload() {
    let mut s = Stress::new();
    // Two bullets passing near the camera (0.20) plus taking damage
    // (0.30) gives 0.50: hurried at reload start.
    s.bullet_near_pass();
    s.bullet_near_pass();
    s.took_damage();
    assert!((s.value - 0.50).abs() < 1e-6);
    assert!((0.35..=0.70).contains(&s.value), "hurried band");

    // An explosion close by (0.6 · 1 = 0.60, clamped to 1.0) pushes it
    // to panicked.
    s.explosion(0.0);
    assert_eq!(s.value, 1.0);
    assert!(s.value > 0.70, "panicked band");
}
