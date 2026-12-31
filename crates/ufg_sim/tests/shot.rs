//! SPEC.md 5.4 — firing a shot: the origin, the direction with the
//! cone, the zeroing angle and the recoil spring.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! World::new).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Weapon;
use ufg_sim::aim::{muzzle_position, shoulder_point, weapon_pivot};
use ufg_sim::movement::World;
use ufg_sim::shot::{
    RecoilState, apply_shot, cone_offsets, height_at, kick_multiplier, shot_direction, shot_origin,
    step_recoil, zero_angle, zero_angles,
};

fn weapons() -> Vec<Weapon> {
    ufg_core::data::load_all().expect("load_all").weapons
}

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

/// 5.4: a single shot peaks at K · (1 − climb) after 1/ω seconds and
/// returns. Every weapon, pitch with r = 0 and yaw with r = 1, within
/// 2 % of the kick value; the peak tick is near 1/ω (about 3.6 ticks).
#[test]
fn single_shot_peaks_within_2_percent_of_the_kick() {
    for w in weapons() {
        let mut state = RecoilState::default();
        let mut view = [0.0_f32; 2];
        apply_shot(&mut state, &w, 0.0, 1.0, &mut view);
        let mut peak = 0.0_f64;
        let mut peak_tick = 0;
        for tick in 1..=600u32 {
            step_recoil(&mut state, 1.0 / 64.0);
            let x = (state.x[0] as f64 / 1024.0).abs();
            if x > peak {
                peak = x;
                peak_tick = tick;
            }
        }
        let want = w.kick_pitch_deg * (1.0 - w.climb_share);
        assert!(
            (peak - want).abs() <= 0.02 * want,
            "{}: pitch peak {peak} deg, want {want} ± 2 %",
            w.id
        );
        assert!(
            (1..=8).contains(&peak_tick),
            "{}: pitch peaks at tick {peak_tick}, want near 1/ω",
            w.id
        );

        let mut state = RecoilState::default();
        apply_shot(&mut state, &w, 1.0, 1.0, &mut [0.0; 2]);
        let mut peak = 0.0_f64;
        for _ in 1..=600u32 {
            step_recoil(&mut state, 1.0 / 64.0);
            peak = peak.max((state.x[1] as f64 / 1024.0).abs());
        }
        let want = w.kick_yaw_deg * (1.0 - w.climb_share);
        assert!(
            (peak - want).abs() <= 0.02 * want,
            "{}: yaw peak {peak} deg, want {want} ± 2 %",
            w.id
        );
    }
}

/// 5.4: the spring returns — after the peak the angle and rate go to
/// zero.
#[test]
fn recoil_returns_to_zero() {
    let w = &weapons()[0];
    let mut state = RecoilState::default();
    apply_shot(&mut state, w, 0.7, 1.0, &mut [0.0; 2]);
    for _ in 0..600 {
        step_recoil(&mut state, 1.0 / 64.0);
    }
    assert!((state.x[0] as f32 / 1024.0).abs() < 0.05);
    assert!((state.x[1] as f32 / 1024.0).abs() < 0.05);
    assert!((state.v[0] as f32 / 16.0).abs() < 0.5);
    assert!((state.v[1] as f32 / 16.0).abs() < 0.5);
}

/// The climb share goes to the view: view pitch += K_pitch · climb,
/// view yaw += r · K_yaw · climb (5.4).
#[test]
fn climb_goes_to_the_view() {
    let all_ws = weapons();
    let w = all_ws.iter().find(|w| w.id == "ar556").unwrap();
    let mut state = RecoilState::default();
    let mut view = [0.0_f32; 2];
    apply_shot(&mut state, w, 0.5, 1.0, &mut view);
    assert!((view[1] - (w.kick_pitch_deg * w.climb_share) as f32).abs() < 1e-4);
    assert!(
        (view[0] - (0.5 * w.kick_yaw_deg * w.climb_share) as f32).abs() < 1e-4,
        "view yaw {}",
        view[0]
    );
}

/// 5.4: "Crouched and still: kick ×0.8. Hip: kick ×1.25."
#[test]
fn stance_kick_multipliers() {
    assert!((kick_multiplier(1.0, 0.0) - 0.8).abs() < 1e-6);
    assert!((kick_multiplier(0.0, 0.0) - 1.25).abs() < 1e-6);
    assert!((kick_multiplier(1.0, 2.0) - 1.0).abs() < 1e-6);
}

/// 5.5 table cross-check: the horizontal drop at 25 m matches the
/// `ballistics` table (tolerance 1 %), and the zeroing angle makes the
/// projectile cross the line of sight at 25 m. Values from the table.
#[test]
fn zeroing_angle_cancels_the_drop_at_25_m() {
    let all = ufg_core::data::load_all().expect("load_all");
    let drops_mm = [4.0, 6.1, 19.9, 37.4, 21.2, 4.6, 4.3, 22.6, 48.4, 16.5];
    let angles = zero_angles(&all);
    assert_eq!(angles.len(), 10);
    for (i, w) in all.weapons.iter().enumerate() {
        let drop = -height_at(w, 0.0, 25.0) * 1000.0;
        assert!(
            (drop - drops_mm[i]).abs() <= 0.01 * drops_mm[i],
            "{}: drop at 25 m {drop} mm, want {} ± 1 %",
            w.id,
            drops_mm[i]
        );
        // The muzzle is 40 mm below the line of sight (4.6).
        let after = height_at(w, zero_angle(w) as f64, 25.0) * 1000.0 - 40.0;
        assert!(
            after.abs() <= 0.1,
            "{}: zeroed shot is {after} mm off the line of sight at 25 m",
            w.id
        );
        assert!(
            zero_angle(w) > 0.0,
            "{}: zero angle {}",
            w.id,
            zero_angle(w)
        );
    }
}

/// 5.4 step 3: the cone. One point per pellet, uniform over the disc of
/// radius lerp(hip, aiming, ads_t), from the (match_seed, SHOT, slot,
/// shot counter) stream (1.9). Deterministic; every point inside the
/// disc; `sg12` spawns 9.
#[test]
fn cone_points_are_deterministic_and_inside_the_disc() {
    let all = ufg_core::data::load_all().expect("load_all");
    let w = all.weapons.iter().find(|w| w.id == "sg12").unwrap();
    let a = cone_offsets(w, 0.0, 42, 3, 7);
    let b = cone_offsets(w, 0.0, 42, 3, 7);
    assert_eq!(a, b, "the same stream gives the same points");
    assert_eq!(a.len(), 9);
    for p in &a {
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!(r <= w.cone_hip_deg as f32 + 1e-4, "sg12 hip point r {r}");
    }
    // A different counter is a different stream.
    assert_ne!(a, cone_offsets(w, 0.0, 42, 3, 8));

    let rifle = all.weapons.iter().find(|w| w.id == "ar556").unwrap();
    let pts = cone_offsets(rifle, 1.0, 42, 3, 7);
    assert_eq!(pts.len(), 1);
    let r = (pts[0][0] * pts[0][0] + pts[0][1] * pts[0][1]).sqrt();
    assert!(
        r <= rifle.cone_aiming_deg as f32 + 1e-4,
        "ar556 aiming point r {r}"
    );
    assert!(rifle.cone_aiming_deg < rifle.cone_hip_deg);

    // The mean of many points is near the centre (uniform over the disc).
    let mut sum = [0.0_f64; 2];
    for counter in 0..2000_u32 {
        let p = cone_offsets(rifle, 0.0, 42, 3, counter)[0];
        sum[0] += p[0] as f64;
        sum[1] += p[1] as f64;
    }
    let mean = [sum[0] / 2000.0, sum[1] / 2000.0];
    let std = rifle.cone_hip_deg as f64 / (2.0 * 2000_f64.sqrt());
    assert!(
        mean[0].abs() < 4.0 * std && mean[1].abs() < 4.0 * std,
        "cone mean {mean:?}, std {std}"
    );
}

/// 5.4 step 3: the direction is the barrel direction plus the cone
/// point; with a zero offset it is the barrel direction.
#[test]
fn shot_direction_is_barrel_plus_cone() {
    let barrel = [30.0_f32, 10.0];
    let dir = shot_direction(barrel, [0.0, 0.0]);
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    assert!((len - 1.0).abs() < 1e-5, "length {len}");
    let yaw = dir[0].atan2(-dir[2]).to_degrees();
    assert!((yaw - 30.0).abs() < 1e-3, "yaw {yaw}");
    let pitch = dir[1].asin().to_degrees();
    assert!((pitch - 10.0).abs() < 1e-3, "pitch {pitch}");
    let off = shot_direction(barrel, [1.0, 0.5]);
    let oyaw = off[0].atan2(-off[2]).to_degrees();
    assert!((oyaw - 31.0).abs() < 0.05, "offset yaw {oyaw}");
}

/// 5.4 step 2: the origin is the muzzle from the simulation pose; when
/// the line from the camera to the muzzle is blocked, the shot starts
/// at the camera position.
#[test]
fn origin_is_the_muzzle_or_the_camera_when_blocked() {
    let all = ufg_core::data::load_all().expect("load_all");
    let w = &all.weapons[0];
    let world = world_of("testbox");
    let camera = [20.0, 1.5, 20.0];
    let shoulder = shoulder_point(camera, 0.0);
    let pivot = weapon_pivot(shoulder, camera, 1.0);
    let muzzle = muzzle_position(pivot, [0.0, 0.0], w.muzzle_m as f32);
    // In the open: the muzzle itself.
    assert_eq!(shot_origin(camera, muzzle, &world), muzzle);
    // A muzzle behind a far wall: the line is blocked, so the camera.
    let behind = [camera[0], camera[1], -40.0];
    let blocked = shot_origin(camera, behind, &world);
    assert_eq!(blocked, camera);
}
