//! SPEC.md 5.5 — projectiles with drag, drop and sub-steps.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! World::new).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::{Capsule, Weapon};
use ufg_sim::movement::World;
use ufg_sim::projectile::{
    BodyHitboxes, Hit, MAX_PROJECTILES, Projectile, spawn_projectile, step_projectile,
    sub_step_count,
};

fn weapons() -> Vec<Weapon> {
    ufg_core::data::load_all().expect("load_all").weapons
}

/// A fixed match seed for the `PENETRATION` stream (1.9).
const SEED: u64 = 0x51e7;

/// The 5.5 surface table, in file order (1.12).
fn surfaces() -> Vec<ufg_core::data::Surface> {
    ufg_core::data::load_all().expect("load_all").surfaces
}

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

fn projectile_of(w: &Weapon, speed: f64) -> Projectile {
    Projectile {
        pos: [0.0, 3.0, 0.0],
        vel: [speed as f32, 0.0, 0.0],
        drag_k: w.drag_k,
        damage: w.damage as f32,
        penetration: w.penetration as f32,
        initial_penetration: w.penetration as f32,
        net_id: 0,
        delay_ticks: 0.0,
        shooter: 0,
        weapon: 0,
        travelled: 0.0,
        penetrations: 0,
        alive: true,
    }
}

/// 5.5 table `ballistics`: a horizontal shot. The test compares at the
/// end of the sub-step that passes the distance, with the formulas at
/// the real distance `x`: speed `v0·exp(−k·x)`, drop
/// `9.81·(exp(2kx) − 1 − 2kx) / (4 k² v0²)`. Tolerance 1 %, drop of
/// `sg12` 3 %. The table values are checked against the same formulas
/// at the exact distances.
#[test]
fn ballistics_table_passes() {
    let table: [(&str, [f64; 3], [f64; 3]); 10] = [
        ("ar556", [856.0, 833.0, 788.0], [4.0, 16.4, 68.3]),
        ("ak762", [692.0, 670.0, 628.0], [6.1, 25.1, 104.8]),
        ("smg9", [379.0, 358.0, 321.0], [19.9, 82.6, 356.9]),
        ("smg45", [279.0, 268.0, 247.0], [37.4, 153.9, 650.8]),
        ("sg12", [344.0, 296.0, 220.0], [21.2, 94.6, 476.9]),
        ("dmr762", [804.0, 788.0, 757.0], [4.6, 18.7, 77.0]),
        ("bolt762", [835.0, 821.0, 793.0], [4.3, 17.4, 71.2]),
        ("p9", [355.0, 336.0, 301.0], [22.6, 94.0, 406.1]),
        ("p45", [245.0, 235.0, 217.0], [48.4, 199.1, 841.7]),
        ("r357", [414.0, 390.0, 346.0], [16.5, 68.7, 299.3]),
    ];
    for (id, speeds, drops) in table {
        let w = weapons().into_iter().find(|w| w.id == id).unwrap();
        let v0 = w.muzzle_speed;
        let k = w.drag_k;
        let tol = if id == "sg12" { 0.03 } else { 0.01 };
        // The table values against the formulas at the exact distances.
        for (i, d) in [25.0_f64, 50.0, 100.0].into_iter().enumerate() {
            let want_speed = v0 * (-k * d).exp();
            let want_drop =
                9.81 * ((2.0 * k * d).exp() - 1.0 - 2.0 * k * d) / (4.0 * k * k * v0 * v0) * 1000.0;
            assert!(
                (speeds[i] - want_speed).abs() <= tol * want_speed,
                "{id}: table speed at {d} m {}, formula {want_speed}",
                speeds[i]
            );
            assert!(
                (drops[i] - want_drop).abs() <= tol * want_drop + 0.05,
                "{id}: table drop at {d} m {} mm, formula {want_drop}",
                drops[i]
            );
        }
        // The simulation against the formulas at the real distance.
        let mut p = projectile_of(&w, v0);
        let targets = [25.0_f64, 50.0, 100.0];
        let mut ti = 0;
        for _ in 1..=200u32 {
            step_projectile(&mut p, 1.0 / 64.0, None, &[], SEED, &surfaces());
            let x = f64::from(p.pos[0]);
            if ti < targets.len() && x >= targets[ti] {
                let speed = (f64::from(p.vel[0]).powi(2)
                    + f64::from(p.vel[1]).powi(2)
                    + f64::from(p.vel[2]).powi(2))
                .sqrt();
                let want_speed = v0 * (-k * x).exp();
                let drop_mm = (3.0 - f64::from(p.pos[1])) * 1000.0;
                let want_drop = 9.81 * ((2.0 * k * x).exp() - 1.0 - 2.0 * k * x)
                    / (4.0 * k * k * v0 * v0)
                    * 1000.0;
                assert!(
                    (speed - want_speed).abs() <= tol * want_speed,
                    "{id} at {x} m: speed {speed}, want {want_speed} ± {tol}"
                );
                assert!(
                    (drop_mm - want_drop).abs() <= tol * want_drop + 0.05,
                    "{id} at {x} m: drop {drop_mm} mm, want {want_drop} ± {tol}"
                );
                ti += 1;
            }
        }
        assert_eq!(ti, 3, "{id}: all three distances passed");
    }
}

/// 5.5: 1 to 4 equal sub-steps so that no step is longer than 8 m.
#[test]
fn sub_steps_are_at_most_8_m_and_capped_at_4() {
    assert_eq!(sub_step_count(32.0, 1.0 / 64.0), 1);
    assert_eq!(sub_step_count(880.0, 1.0 / 64.0), 2);
    assert_eq!(sub_step_count(880.0 * 4.0, 1.0 / 64.0), 4);
    assert_eq!(sub_step_count(880.0 * 40.0, 1.0 / 64.0), 4);
    for speed in [60.0, 300.0, 880.0, 3000.0] {
        let n = sub_step_count(speed, 1.0 / 64.0);
        assert!(
            speed as f64 / 64.0 / n as f64 <= 8.0 || n == 4,
            "step over 8 m"
        );
    }
}

/// 5.5 step 3: remove when speed < 60 m/s, after 300 m, after 3
/// penetrations, or when stopped. And the room-box rule: outside every
/// room box by more than 2 m the projectile is removed.
#[test]
fn removal_rules() {
    let w = &weapons()[0];
    // Speed below 60 m/s.
    let mut p = projectile_of(w, 50.0);
    step_projectile(&mut p, 1.0 / 64.0, None, &[], SEED, &surfaces());
    assert!(!p.alive);
    // After 300 m.
    let mut p = projectile_of(w, 880.0);
    let mut ticks = 0;
    while p.alive && p.travelled <= 300.0 {
        step_projectile(&mut p, 1.0 / 64.0, None, &[], SEED, &surfaces());
        ticks += 1;
    }
    assert!(!p.alive);
    assert!(p.travelled > 300.0);
    assert!(ticks <= 40, "300 m in {ticks} ticks");
    // After 3 penetrations.
    let mut p = projectile_of(w, 880.0);
    p.penetrations = 4;
    step_projectile(&mut p, 1.0 / 64.0, None, &[], SEED, &surfaces());
    assert!(!p.alive);
    // Outside every room box by more than 2 m (testbox: x 0..40).
    let world = world_of("testbox");
    let mut p = projectile_of(w, 880.0);
    p.pos = [20.0, 3.0, 15.0];
    let mut ticks = 0;
    while p.alive && p.pos[0] < 42.5 {
        step_projectile(&mut p, 1.0 / 64.0, Some(&world), &[], SEED, &surfaces());
        ticks += 1;
        assert!(ticks < 20);
    }
    assert!(!p.alive, "removed outside the room boxes");
    // Inside the box: alive.
    let mut p = projectile_of(w, 880.0);
    p.pos = [20.0, 3.0, 15.0];
    step_projectile(&mut p, 1.0 / 64.0, Some(&world), &[], SEED, &surfaces());
    assert!(p.alive);
}

/// 5.5: the maximum is 512 live projectiles; the oldest is removed
/// first.
#[test]
fn oldest_projectile_is_removed_first() {
    let w = &weapons()[0];
    let mut list = Vec::new();
    for i in 0..=(MAX_PROJECTILES as u32) {
        let mut p = projectile_of(w, 880.0);
        p.damage = i as f32;
        spawn_projectile(&mut list, p);
    }
    assert_eq!(list.len(), MAX_PROJECTILES);
    assert_eq!(list[0].damage, 1.0, "the oldest is removed first");
    assert_eq!(list[MAX_PROJECTILES - 1].damage, MAX_PROJECTILES as f32);
}

/// 5.5 step 2: a world hit stops the projectile; the hit is reported
/// with its point and normal.
#[test]
fn world_hit_stops_the_projectile() {
    let w = &weapons()[0];
    let world = world_of("testbox");
    let mut p = projectile_of(w, 880.0);
    p.pos = [20.0, 3.0, 15.0];
    p.vel = [880.0, 0.0, 0.0];
    let mut hits = Vec::new();
    let mut ticks = 0;
    while p.alive && ticks < 10 {
        hits.extend(step_projectile(
            &mut p,
            1.0 / 64.0,
            Some(&world),
            &[],
            SEED,
            &surfaces(),
        ));
        ticks += 1;
    }
    assert!(!p.alive);
    assert_eq!(hits.len(), 1);
    let Hit::World { point, normal, .. } = hits[0] else {
        panic!("expected a world hit, got {:?}", hits[0]);
    };
    // The east wall stands outside the room box (12.8: 0.30 m exterior),
    // so its face is at x = 40.0 and the hit is at the face.
    assert!((39.9..=40.0).contains(&point[0]), "hit at x {}", point[0]);
    assert!(normal[0].abs() > 0.9, "normal {normal:?}");
}

/// 5.5 step 2 and 3.5: the projectile segment is tested against the
/// player hitboxes; the shooter's own body is excluded.
#[test]
fn hitboxes_are_tested_and_the_shooter_is_excluded() {
    let w = &weapons()[0];
    let capsule = Capsule {
        name: "chest".into(),
        a: vec![10.0, 2.5, -0.2],
        b: vec![10.0, 3.5, -0.2],
        radius: 0.3,
    };
    let mut p = projectile_of(w, 880.0);
    p.shooter = 7;
    let bodies = [BodyHitboxes {
        slot: 7,
        capsules: std::slice::from_ref(&capsule),
    }];
    let hits = step_projectile(&mut p, 1.0 / 64.0, None, &bodies, SEED, &surfaces());
    assert_eq!(hits.len(), 0, "the shooter is excluded: {:?}", hits);
    // Another body: the hit is reported at the capsule.
    let bodies = [BodyHitboxes {
        slot: 8,
        capsules: std::slice::from_ref(&capsule),
    }];
    let mut p = projectile_of(w, 880.0);
    p.shooter = 7;
    let hits = step_projectile(&mut p, 1.0 / 64.0, None, &bodies, SEED, &surfaces());
    assert_eq!(hits.len(), 1);
    let Hit::Hitbox {
        slot,
        capsule: name,
        point,
    } = hits[0].clone()
    else {
        panic!("expected a hitbox hit, got {:?}", hits[0]);
    };
    assert_eq!(slot, 8);
    assert_eq!(name, "chest");
    assert!((point[0] - 9.7).abs() < 0.4, "hit at x {}", point[0]);
}

/// 5.5: a new projectile makes its first step in the tick in which it
/// was fired.
#[test]
fn first_step_happens_on_the_firing_tick() {
    let w = &weapons()[0];
    let mut p = projectile_of(w, w.muzzle_speed);
    step_projectile(&mut p, 1.0 / 64.0, None, &[], SEED, &surfaces());
    let moved = f64::from(p.pos[0]);
    let want = w.muzzle_speed / 64.0;
    assert!(
        (moved - want).abs() < 0.01 * want,
        "first step {moved} m, want {want}"
    );
    assert!(p.travelled > 0.0);
}

/// 5.5 penetration: the 100 mm table. Each panel in `testbox` is
/// 100 mm of one surface at z 24..24.1; a shot entered at right angles
/// at the muzzle speed penetrates exactly the weapons the table lists.
#[test]
fn penetration_100mm_table_passes() {
    let all = [
        "ar556", "ak762", "smg9", "smg45", "sg12", "dmr762", "bolt762", "p9", "p45", "r357",
    ];
    let expected: &[(&str, &[&str])] = &[
        ("concrete", &[]),
        ("brick", &[]),
        ("tile", &[]),
        ("metal_sheet", &[]),
        ("metal", &[]),
        ("dirt", &[]),
        ("wood", &["ak762", "dmr762", "bolt762"]),
        ("plastic", &["ak762", "dmr762", "bolt762", "ar556"]),
        ("flesh", &["ak762", "dmr762", "bolt762", "ar556", "r357"]),
        (
            "drywall",
            &["ar556", "ak762", "smg9", "dmr762", "bolt762", "p9", "r357"],
        ),
        (
            "glass",
            &[
                "ar556", "ak762", "smg9", "smg45", "dmr762", "bolt762", "p9", "p45", "r357",
            ],
        ),
        (
            "carpet",
            &[
                "ar556", "ak762", "smg9", "smg45", "dmr762", "bolt762", "p9", "p45", "r357",
            ],
        ),
        ("fabric", &all),
    ];
    let centers: [(&str, f32); 13] = [
        ("concrete", 2.5),
        ("brick", 4.0),
        ("drywall", 5.5),
        ("tile", 7.0),
        ("wood", 8.5),
        ("metal_sheet", 10.0),
        ("metal", 11.5),
        ("glass", 13.0),
        ("plastic", 14.5),
        ("carpet", 16.0),
        ("fabric", 17.5),
        ("dirt", 19.0),
        ("flesh", 20.5),
    ];
    let world = world_of("testbox");
    let surfaces = surfaces();
    for (surface, want) in expected {
        let xc = centers
            .iter()
            .find(|(s, _)| s == surface)
            .map(|(_, x)| *x)
            .unwrap();
        for id in all {
            let w = weapons().into_iter().find(|w| w.id == id).unwrap();
            let mut p = projectile_of(&w, w.muzzle_speed);
            p.pos = [xc, 1.0, 20.0];
            p.vel = [0.0, 0.0, w.muzzle_speed as f32];
            let mut ticks = 0;
            while p.alive && p.penetrations == 0 && ticks < 30 {
                step_projectile(&mut p, 1.0 / 64.0, Some(&world), &[], SEED, &surfaces);
                ticks += 1;
            }
            let passed = p.penetrations >= 1;
            assert_eq!(
                passed,
                want.contains(&id),
                "{surface} / {id}: penetrations {}, pen {}",
                p.penetrations,
                p.penetration
            );
        }
    }
}

/// 5.5: "A door leaf is a wall of 40 mm wood." The closed leaf of door
/// `b02` in `testbox` (x 29.9..31.1 at z 20) stops what 40 mm wood
/// stops.
#[test]
fn door_leaf_is_a_wood_wall() {
    let world = world_of("testbox");
    let surfaces = surfaces();
    for (id, want) in [
        ("ak762", true),
        ("dmr762", true),
        ("bolt762", true),
        ("ar556", true),
        ("r357", true),
        ("smg9", false),
        ("sg12", false),
    ] {
        let w = weapons().into_iter().find(|w| w.id == id).unwrap();
        let mut p = projectile_of(&w, w.muzzle_speed);
        p.pos = [30.5, 1.5, 16.0];
        p.vel = [0.0, 0.0, w.muzzle_speed as f32];
        let mut ticks = 0;
        while p.alive && p.penetrations == 0 && ticks < 30 {
            step_projectile(&mut p, 1.0 / 64.0, Some(&world), &[], SEED, &surfaces);
            ticks += 1;
        }
        assert_eq!(p.penetrations >= 1, want, "{id} through the leaf");
    }
}
