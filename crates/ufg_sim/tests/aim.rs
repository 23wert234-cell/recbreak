//! SPEC.md 4.9 — the aim rows: free aim (4.6), sway (4.6), the points
//! and the wall check (4.6), plus the constants of the 4.6 tables.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! World::new).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Player;
use ufg_core::quant::ANGLE_UNIT_DEG;
use ufg_core::rng;
use ufg_sim::aim::{
    AimState, DT, SwayInput, barrel_dir_deg, muzzle_position, shoulder_point, step_aim, sway_deg,
    wall_retraction, weapon_pivot,
};
use ufg_sim::movement::{World, camera_position, free_length_world_and_doors};

fn player_cfg() -> Player {
    ufg_core::data::load_all().expect("load_all").player
}

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

/// A deterministic pseudo-random f32 in [-0.5, 0.5) from a seed.
fn rand_unit(seed: &mut u64) -> f32 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*seed >> 13) & 0xFFFF) as f32 / 65536.0 - 0.5
}

/// 4.9 rows 1 and 2: 1000 ticks of random look input, 10 seeds, hip and
/// aiming. Row 1 starts with no offset and no input... run with input
/// off for row 1, on for row 2.
fn aim_rows(ads_t: f32, with_input: bool) {
    let cfg = player_cfg();
    let limits = if ads_t > 0.5 {
        cfg.free_aim.offset_limit_aiming.clone()
    } else {
        cfg.free_aim.offset_limit_hip.clone()
    };
    for seed in 1..=10u64 {
        let mut rng_state = seed * 7919;
        let mut state = AimState::default();
        let mut sum_in = [0.0f64; 2];
        for t in 0..1000u32 {
            let delta = if with_input && t > 0 {
                // Small input keeps the pitch inside its limits.
                [
                    rand_unit(&mut rng_state) * 0.1,
                    rand_unit(&mut rng_state) * 0.1,
                ]
            } else {
                [0.0, 0.0]
            };
            for i in 0..2 {
                sum_in[i] += delta[i] as f64;
            }
            state = step_aim(&state, delta, ads_t, DT, &cfg);
            let sum = [
                state.view_yaw_deg as f64 + state.off_yaw_deg as f64,
                state.view_pitch_deg as f64 + state.off_pitch_deg as f64,
            ];
            if !with_input {
                // Row 1: without input the sum stays exactly at the start.
                assert_eq!(sum, [0.0, 0.0], "row 1 seed {seed} tick {t}");
            }
            // Row 2: the elliptical limit.
            let e2 = (state.off_yaw_deg as f64 / limits[0]).powi(2)
                + (state.off_pitch_deg as f64 / limits[1]).powi(2);
            assert!(e2 <= 1.001, "row 2 seed {seed} tick {t}: e2 {e2}");
        }
        if with_input {
            // Row 3: the input is not lost — the sum changes by exactly
            // the sum of all input (pitch inside its limits throughout).
            let sum = [
                state.view_yaw_deg as f64 + state.off_yaw_deg as f64,
                state.view_pitch_deg as f64 + state.off_pitch_deg as f64,
            ];
            assert!(
                (sum[0] - sum_in[0]).abs() < 1e-3 && (sum[1] - sum_in[1]).abs() < 1e-3,
                "row 3 seed {seed}: sum {sum:?} vs input {sum_in:?}"
            );
            assert!(state.view_pitch_deg.abs() <= cfg.free_aim.view_pitch_limit as f32);
        }
    }
}

#[test]
fn aim_49_rows_1_2_3_hip() {
    aim_rows(0.0, true);
}

#[test]
fn aim_49_rows_1_2_3_aiming() {
    aim_rows(1.0, true);
}

#[test]
fn aim_49_row_4_follow_rate() {
    let cfg = player_cfg();
    // Offset 8 degrees at hip, no input, 64 ticks (1 s): 8 · exp(−1.5).
    let mut state = AimState {
        off_yaw_deg: 8.0,
        ..AimState::default()
    };
    for _ in 0..64 {
        state = step_aim(&state, [0.0, 0.0], 0.0, DT, &cfg);
    }
    let expected = 8.0 * (-1.5f64).exp();
    assert!(
        (state.off_yaw_deg as f64 - expected).abs() <= 0.05,
        "follow rate: off {} expected {}",
        state.off_yaw_deg,
        expected
    );
}

#[test]
fn sway_matches_the_46_formula() {
    let cfg = player_cfg();
    // A: 0.35 · lerp(1, 0.6, 0) = 0.35; speed: 1 + 2.6/2.6 = 2;
    // stamina: 1 + (30 − 25)/20 = 1.25; stress: 1.5. A = 1.3125.
    let speed = 2.6f32 as f64;
    let stamina = 25.0f32 as f64;
    let stress = 0.5f32 as f64;
    let expected_a = 0.35 * (1.0 + speed / 2.6) * (1.0 + (30.0 - stamina) / 20.0) * (1.0 + stress);
    let draws = rng::draw_u32(7, 4, 3, 0, 4);
    let mut p = [0.0f64; 4];
    for i in 0..4 {
        p[i] = ((draws[i] >> 8) as f32 / 16777216.0) as f64 * std::f64::consts::TAU;
    }
    let t = 100.0 / 64.0;
    let tau = std::f64::consts::TAU;
    let yaw = expected_a * ((tau * 0.31 * t + p[0]).sin() + 0.5 * (tau * 0.83 * t + p[1]).sin());
    let pitch = expected_a * ((tau * 0.27 * t + p[2]).sin() + 0.5 * (tau * 0.71 * t + p[3]).sin());
    let got = sway_deg(
        &SwayInput {
            match_seed: 7,
            slot: 3,
            tick: 100,
            ads_t: 0.0,
            stance_t: 0.0,
            speed_m_s: 2.6,
            stamina: 25.0,
            stress: 0.5,
        },
        &cfg,
    );
    assert!(
        (got[0] - yaw).abs() < 1e-12 && (got[1] - pitch).abs() < 1e-12,
        "sway: got {got:?} expected [{yaw}, {pitch}]"
    );
}

#[test]
fn the_46_constant_tables_match_the_spec() {
    let all = ufg_core::data::load_all().expect("load_all");
    let fa = &all.player.free_aim;
    assert_eq!(fa.offset_limit_hip, vec![9.0, 6.0]);
    assert_eq!(fa.offset_limit_aiming, vec![2.0, 1.5]);
    assert_eq!(fa.view_follow_rate_hip, 1.5);
    assert_eq!(fa.view_follow_rate_aiming, 6.0);
    assert_eq!(fa.view_pitch_limit, 80.0);
    assert_eq!(fa.barrel_pitch_limit, 85.0);
    assert_eq!(fa.sway_amplitude_hip, 0.35);
    assert_eq!(fa.sway_amplitude_aiming, 0.12);
    assert_eq!(fa.sway_frequencies, vec![0.31, 0.83, 0.27, 0.71]);
    assert_eq!(fa.sway_crouch_still_multiplier, 0.6);
    assert_eq!(fa.sway_stamina_threshold, 30.0);
    assert_eq!(fa.wall_check_radius, 0.04);
    assert_eq!(fa.wall_retraction_max, 0.25);
    assert_eq!(fa.wall_tilt_deg, 60.0);
    assert_eq!(fa.wall_tilt_time, 0.15);
    // 4.6: the quantised unit is 360/65536 degrees.
    assert_eq!(ANGLE_UNIT_DEG, 360.0 / 65536.0);
    // 4.6 muzzle table: rifles/SMG/shotgun/marksman/bolt use their
    // length; the pistols and revolver are the spec values.
    let muzzles: Vec<(&str, f64)> = all
        .weapons
        .iter()
        .map(|w| (w.id.as_str(), w.muzzle_m))
        .collect();
    let expected = [
        ("ar556", 0.84),
        ("ak762", 0.88),
        ("smg9", 0.60),
        ("smg45", 0.64),
        ("sg12", 0.95),
        ("dmr762", 1.02),
        ("bolt762", 1.12),
        ("p9", 0.62),
        ("p45", 0.63),
        ("r357", 0.68),
    ];
    for (id, m) in &expected {
        assert_eq!(
            muzzles.iter().find(|(w, _)| w == id).map(|(_, v)| *v),
            Some(*m),
            "muzzle_m of {id}"
        );
    }
    assert_eq!(muzzles.len(), 10);
    // 4.6 points: shoulder = camera + (0.16, −0.18, 0.05) at yaw 0.
    let shoulder = shoulder_point([10.0, 20.0, 30.0], 0.0);
    assert_eq!(shoulder, [10.16, 19.82, 30.05]);
    // 4.6 pivot: lerp(shoulder, camera, smoothstep(1)) = camera.
    let pivot = weapon_pivot([10.16, 19.82, 30.05], [10.0, 20.0, 30.0], 1.0);
    assert_eq!(pivot, [10.0, 20.0, 30.0]);
    // 4.6 muzzle: pivot + (0, −0.04, −muzzle_m) at zero angles.
    let muzzle = muzzle_position([10.0, 20.0, 30.0], [0.0, 0.0], 0.5);
    assert_eq!(muzzle, [10.0, 19.96, 29.5]);
    // 4.6 barrel: view + offset (+ sway + recoil), pitch clamped ±85.
    let cfg = player_cfg();
    let state = AimState {
        view_yaw_deg: 30.0,
        view_pitch_deg: 90.0,
        off_yaw_deg: -5.0,
        off_pitch_deg: 2.0,
    };
    let dir = barrel_dir_deg(&state, [0.0, 0.0], [0.0, 0.0], &cfg);
    assert_eq!(dir[0], 25.0);
    assert_eq!(dir[1], 85.0);
}

#[test]
fn wall_retraction_and_tilt_follow_46() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    // panel_concrete spans x 2..3, z 24..24.1, y 0..2. Stand at
    // (2.5, 1.62, 23.5) facing +Z; the panel is just ahead.
    let camera = camera_position([2.66, 0.0, 23.5], 0.0, 180.0, 0.0, &cfg);
    let shoulder = shoulder_point(camera, 180.0);
    let dir = [180.0f32, 0.0];

    // Free length for the full ar556 weapon length.
    let free = free_length_world_and_doors(&world, shoulder, [0.0, 0.0, 0.84], 0.04);
    assert!(free > 0.0 && free < 0.84, "free length {free}");

    // Partial retraction with a short weapon: retracted = blocked < 0.25.
    let short = wall_retraction(shoulder, dir, 0.60, &world, &cfg, 0.0, DT);
    let blocked = 0.60 - free;
    assert!(
        (short.retracted_m - blocked).abs() < 1e-3 && blocked <= 0.25,
        "short: retracted {} blocked {}",
        short.retracted_m,
        blocked
    );
    assert!(!short.over_max && short.can_fire);

    // Over the cap with the full ar556: tilt reaches 60° in 0.15 s and
    // the weapon cannot fire.
    let tilt = 0.0;
    let mut last = wall_retraction(shoulder, dir, 0.84, &world, &cfg, tilt, DT);
    assert!(last.over_max && !last.can_fire);
    let mut expected = DT / 0.15;
    for _ in 1..10u32 {
        last = wall_retraction(shoulder, dir, 0.84, &world, &cfg, last.tilt_t, DT);
        expected = (expected + DT / 0.15).min(1.0);
        assert!(
            (last.tilt_t - expected).abs() < 1e-6,
            "tilt {} vs {}",
            last.tilt_t,
            expected
        );
    }
    assert_eq!(last.tilt_t, 1.0);
    assert!(
        (last.retracted_m - 0.25).abs() < 1e-6,
        "retraction cap {}",
        last.retracted_m
    );

    // The game path composes: barrel at view yaw 180 hits the same wall.
    let aim = AimState {
        view_yaw_deg: 180.0,
        ..AimState::default()
    };
    let full = wall_retraction(
        shoulder,
        barrel_dir_deg(&aim, [0.0, 0.0], [0.0, 0.0], &cfg),
        0.84,
        &world,
        &cfg,
        0.0,
        DT,
    );
    assert!(full.over_max);
    assert!((full.retracted_m - 0.25).abs() < 1e-6);
}
