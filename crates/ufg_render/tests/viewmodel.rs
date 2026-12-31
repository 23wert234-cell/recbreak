//! REN-05 (SPEC.md 7.4, 6.3): the weapon in first person, the sight
//! zoom and the scope mask.
//!
//! 15.7: expected values come from the specification; the tests use the
//! same functions and data as the game (`load_all`, `ufg_sim::shot`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ufg_core::data::{Weapon, load_all};
use ufg_render::viewmodel::*;

fn weapons() -> Vec<Weapon> {
    load_all().expect("load_all").weapons
}

/// 7.4: "Impact is within 0.1° of the sight picture at 25 m for every
/// weapon" — the done-when column of REN-05.
#[test]
fn impact_within_0_1_degree_of_the_sight_picture() {
    for w in weapons() {
        let angle = impact_angle_at_25m(&w);
        assert!(
            angle <= 0.001,
            "{}: impact {angle:.4}° from the sight picture at 25 m",
            w.id
        );
    }
}

/// 7.4: the hip position `(0.11, −0.16, −0.34)` m and the aiming
/// distances 0.32 m rifles, 0.45 m pistols, value by value.
#[test]
fn poses_match_the_spec() {
    assert_eq!(HIP_POSITION, [0.11, -0.16, -0.34]);
    for w in weapons() {
        let pistol = w.class == "Pistol" || w.class == "Revolver";
        let want = if pistol { 0.45 } else { 0.32 };
        assert!(
            (aim_distance_m(&w) - want).abs() < f32::EPSILON,
            "{}: {}",
            w.id,
            aim_distance_m(&w)
        );
    }
    // At ads_t = 0 the weapon is at the hip position.
    for w in weapons() {
        let p = weapon_position(&w, 0.0);
        for i in 0..3 {
            assert!((p[i] - HIP_POSITION[i]).abs() < f32::EPSILON, "{}", w.id);
        }
    }
    // At ads_t = 1 the sight socket is on the camera axis: x = 0 and the
    // weapon MUZZLE_BELOW_PIVOT_M below it, at the aim distance in front.
    for w in weapons() {
        let p = weapon_position(&w, 1.0);
        assert!(p[0].abs() < f32::EPSILON, "{} x", w.id);
        assert!(
            (p[1] + MUZZLE_BELOW_PIVOT_M).abs() < f32::EPSILON,
            "{} y",
            w.id
        );
        assert!(
            (p[2] + aim_distance_m(&w)).abs() < f32::EPSILON,
            "{} z",
            w.id
        );
    }
    // smoothstep in between: monotone, ends exact.
    let w = &weapons()[0];
    let mut prev = weapon_position(w, 0.0)[0];
    for t in [0.1_f32, 0.3, 0.5, 0.7, 0.9] {
        let x = weapon_position(w, t)[0];
        assert!(x < prev, "monotone at {t}");
        prev = x;
    }
}

/// 6.3: iron and dot use `lerp(1, 1.25, ads_t)`; a scope uses 4.0 or
/// 6.0 from `ads_t = 0.8` to 1.0; the mask is drawn from 0.9.
#[test]
fn zoom_matches_the_spec() {
    let f = 106.0;
    // Iron at ads_t = 0: no zoom.
    assert!((zoom_fov_deg(f, Sight::Iron, 0.0) - f).abs() < 1.0e-9);
    // Iron at ads_t = 1: F' = 2·atan(tan(F/2)/1.25).
    let want = 2.0 * ((f.to_radians() / 2.0).tan() / 1.25).atan().to_degrees();
    assert!((zoom_fov_deg(f, Sight::Dot, 1.0) - want).abs() < 1.0e-9);
    // Scope 4x below the start: no zoom; at 1.0: 2·atan(tan(F/2)/4).
    assert!((zoom_fov_deg(f, Sight::Scope4, 0.7) - f).abs() < 1.0e-9);
    let want4 = 2.0 * ((f.to_radians() / 2.0).tan() / 4.0).atan().to_degrees();
    assert!((zoom_fov_deg(f, Sight::Scope4, 1.0) - want4).abs() < 1.0e-9);
    let want6 = 2.0 * ((f.to_radians() / 2.0).tan() / 6.0).atan().to_degrees();
    assert!((zoom_fov_deg(f, Sight::Scope6, 1.0) - want6).abs() < 1.0e-9);
    // The mask: 0 below 0.9, 1 at 1.0.
    assert_eq!(scope_mask(0.89), 0.0);
    assert_eq!(scope_mask(0.9), 0.0);
    assert_eq!(scope_mask(1.0), 1.0);
    assert!((scope_mask(0.95) - 0.5).abs() < 1.0e-6);
}

/// 7.4: kick back 14 mm per shot returning in 0.09 s, ×0.35 while
/// aiming; the cosmetic limits (12 mm inertia, 6 mm step, 2° roll).
#[test]
fn cosmetic_motion_matches_the_spec() {
    assert!((kick_offset_m(0.0, 0.0) - 0.014).abs() < 1.0e-6);
    assert!((kick_offset_m(0.0, 0.09) - 0.0).abs() < 1.0e-6);
    assert!((kick_offset_m(1.0, 0.0) - 0.014 * 0.35).abs() < 1.0e-6);
    assert_eq!(INERTIA_LIMIT_M, 0.012);
    assert_eq!(STEP_MOTION_M, 0.006);
    assert_eq!(STRAFE_ROLL_DEG, 2.0);
}

/// The sight of every weapon comes from its `sights` entries
/// (1.12: iron 0, dot 1, scope 2); dmr762 has scope 4x, bolt762 scope
/// 6x, the rest iron or dot.
#[test]
fn sight_of_matches_the_data() {
    for w in weapons() {
        let s = sight_of(&w).expect("every weapon has a known sight");
        match w.id.as_str() {
            "dmr762" => assert_eq!(s, Sight::Scope4),
            "bolt762" => assert_eq!(s, Sight::Scope6),
            _ => assert!(matches!(s, Sight::Iron | Sight::Dot), "{}", w.id),
        }
    }
}
