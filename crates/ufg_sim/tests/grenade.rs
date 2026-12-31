//! SPEC.md 5.8 — grenades: throw, bounce, frag, flash, smoke. Task WPN-06.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! World::new, World::from_mapbin).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_sim::grenade::{
    ADS_SPEED_MPS, FLASH, FRAG, Grenade, GrenadeBody, GrenadeBurst, SMOKE, SMOKE_RADIUS_M,
    THROW_SPEED_MPS, flash_effects, frag_damage, smoke_blocks, smoke_life_ticks, smoke_radius,
    step_grenade, step_smoke, throw_grenade,
};
use ufg_sim::movement::World;

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

fn hitboxes() -> ufg_core::data::Hitboxes {
    ufg_core::data::load_all().expect("load_all").hitboxes
}

/// Throw one grenade and step it until it bursts; return the burst, the
/// tick it came to rest on (if any) and the grenade at the burst.
fn throw_and_burst(
    world: &World,
    kind: u8,
    camera: [f32; 3],
    dir: [f32; 3],
    ads: bool,
) -> (GrenadeBurst, Option<u32>, Grenade) {
    let mut g = throw_grenade(world, kind, camera, dir, ads);
    let mut rest_tick = None;
    for ticks in 1..=2000 {
        if let Some(b) = step_grenade(&mut g, world) {
            return (b, rest_tick, g);
        }
        if g.at_rest && rest_tick.is_none() {
            rest_tick = Some(ticks);
        }
    }
    panic!("grenade never burst");
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The done-when of 16-tasks: the same landing point within 1 cm in 100
/// runs. The throw and the physics are deterministic; this pins that.
#[test]
fn landing_point_is_the_same_in_100_runs() {
    let world = world_of("testbox");
    let camera = [35.0, 1.6, 10.0];
    let dir = [0.0, 0.0, 1.0];

    let (first, first_rest, first_g) = throw_and_burst(&world, FRAG, camera, dir, false);
    // 5.8: the fuse runs from release: 3.5 s = 224 ticks; the grenade
    // lands (rests) long before that.
    assert_eq!(first_g.fuse_ticks, 224);
    assert!(first_g.at_rest);
    let rest = first_rest.expect("the grenade comes to rest before the fuse");
    assert!(rest < 224, "rests at tick {rest}");

    for _ in 0..100 {
        let (b, rest2, g) = throw_and_burst(&world, FRAG, camera, dir, false);
        assert!(
            dist(b.pos, first.pos) <= 0.01,
            "landing points differ: {:?} vs {:?}",
            b.pos,
            first.pos
        );
        assert!(g.at_rest);
        assert!(rest2.expect("rests") < 224);
    }
}

/// The throw itself (5.8): 14 m/s along the barrel, tilted 8° up.
#[test]
fn throw_speed_and_angle() {
    let world = world_of("testbox");
    let g = throw_grenade(&world, FRAG, [35.0, 1.6, 10.0], [0.0, 0.0, 1.0], false);
    let speed = (g.vel[0] as f64).powi(2) + (g.vel[1] as f64).powi(2) + (g.vel[2] as f64).powi(2);
    let speed = speed.sqrt();
    assert!(
        (speed - THROW_SPEED_MPS as f64).abs() < 1e-3,
        "speed {speed}"
    );
    let up_deg = (g.vel[1] as f64 / speed).asin().to_degrees();
    assert!((up_deg - 8.0).abs() < 0.1, "elevation {up_deg}");
    assert_eq!(g.fuse_ticks, 224);
}

/// ADS held: 6 m/s underhand, no tilt (5.8).
#[test]
fn ads_throw_is_underhand() {
    let world = world_of("testbox");
    let g = throw_grenade(&world, FRAG, [35.0, 1.6, 10.0], [0.0, 0.0, 1.0], true);
    let speed = (g.vel[0] as f64).powi(2) + (g.vel[1] as f64).powi(2) + (g.vel[2] as f64).powi(2);
    let speed = speed.sqrt();
    assert!((speed - ADS_SPEED_MPS as f64).abs() < 1e-3, "speed {speed}");
    assert_eq!(g.vel[1], 0.0);
}

fn frag_burst(pos: [f32; 3], kind: u8) -> GrenadeBurst {
    GrenadeBurst { kind, pos }
}

fn body(slot: u32, pos: [f32; 3], team: u8, living: bool) -> GrenadeBody {
    GrenadeBody {
        slot,
        pos,
        yaw_deg: 0.0,
        team,
        living,
    }
}

/// Frag damage (5.8): 120 up to 2 m, linear to 0 at 8 m; the friendly
/// fire rule of 5.7 applies (Bomb 1.0, TDM 0.0, Zombies 0.0); the
/// thrower always takes damage.
#[test]
fn frag_damage_values_and_friendly_fire() {
    let world = world_of("testbox");
    let hb = hitboxes();
    let burst = frag_burst([25.0, 1.0, 30.0], FRAG);
    let bodies = [
        body(0, [25.0, 1.0, 33.0], 1, true), // thrower, 3.0 m: 120·5/6 = 100, ff 1.0
        body(1, [25.0, 1.0, 31.0], 0, true), // 1.0 m: 120, TDM ff 0.5
        body(2, [25.0, 1.0, 35.0], 0, true), // 5.0 m: 120·3/6 = 60, ff 0.5
        body(3, [25.0, 1.0, 38.0], 0, true), // 8.0 m: 0, dropped
        body(4, [25.0, 1.0, 34.0], 0, false), // dead, dropped
    ];
    let out = frag_damage(&burst, &bodies, &world, &hb, 0, 0.5);
    let by_slot: std::collections::HashMap<u32, f32> =
        out.into_iter().map(|d| (d.slot, d.damage)).collect();
    assert_eq!(by_slot.len(), 3);
    assert!(
        (by_slot[&0] - 100.0).abs() < 0.5,
        "thrower {:?}",
        by_slot[&0]
    );
    assert!(
        (by_slot[&1] - 60.0).abs() < 0.5,
        "1 m body {:?}",
        by_slot[&1]
    );
    assert!(
        (by_slot[&2] - 30.0).abs() < 0.5,
        "5 m body {:?}",
        by_slot[&2]
    );
}

/// Frag damage stops at closed doors (the done-when of 16-tasks): a
/// closed leaf is a collider; an open door lets the damage pass. The
/// body origin sits on the ground so all three rays (head 1.66 m, chest
/// 1.27 m, pelvis 0.92 m) stay below the 2.1 m leaf top.
#[test]
fn frag_damage_stops_at_closed_doors() {
    let layout = ufg_map::load("testbox").expect("load");
    let map = ufg_map::mapbin::from_layout(&layout).expect("from_layout");
    let closed = World::from_mapbin(&map, &[false, true]);
    let open = World::from_mapbin(&map, &[false, false]);
    let hb = hitboxes();
    let burst = frag_burst([30.5, 1.0, 15.5], FRAG);
    let bodies = [body(0, [30.5, 0.0, 22.5], 0, true)];

    // Distance √(1² + 7²) = √50 m: 120·(8 − √50)/6 for the thrower (ff 1.0).
    let dist = (1.0f64 + 49.0).sqrt();
    let base = 120.0 * (8.0 - dist) / 6.0;

    let got = frag_damage(&burst, &bodies, &closed, &hb, 0, 0.0);
    assert!(got.is_empty(), "damage passed the closed door: {got:?}");

    let got = frag_damage(&burst, &bodies, &open, &hb, 0, 0.0);
    assert_eq!(got.len(), 1);
    assert!(
        (got[0].damage as f64 - base).abs() < 0.1,
        "open door damage {:?}, expected {base}",
        got[0].damage
    );
}

/// Flash (5.8): strength `sat(1.2 − distance/12) · facing`; facing 1.0
/// within 60°, 0.5 up to 100°, 0.2 beyond; 0 without line of sight. The
/// duration is `4.5 s · strength` in ticks.
#[test]
fn flash_strength_facing_and_duration() {
    let world = world_of("testbox");
    let burst = frag_burst([25.0, 0.5, 25.5], FLASH);
    // Facing the flash (yaw 180 looks toward +z): 18° off view → 1.0.
    // Distance √(0.5² + 1.5²) = 1.58 → sat = 1.2 − 0.13 = 1.07 → 1.0.
    let mut b = body(0, [25.0, 0.0, 24.0], 0, true);
    b.yaw_deg = 180.0;
    let out = flash_effects(&burst, &[b], &world);
    assert_eq!(out.len(), 1);
    assert!(
        (out[0].strength - 1.0).abs() < 0.01,
        "strength {:?}",
        out[0].strength
    );
    assert_eq!(out[0].duration_ticks, 288); // round(4.5·64)

    // Back to the flash: 180° → facing 0.2, same distance.
    let mut c = body(0, [25.0, 0.0, 24.0], 0, true);
    c.yaw_deg = 0.0;
    let out = flash_effects(&burst, &[c], &world);
    assert_eq!(out.len(), 1);
    assert!(
        (out[0].strength - 0.2).abs() < 0.01,
        "strength {:?}",
        out[0].strength
    );
    assert_eq!(out[0].duration_ticks, 58); // round(4.5·0.2·64)

    // Dead bodies take no flash.
    let mut d = body(0, [25.0, 0.0, 24.0], 0, false);
    d.yaw_deg = 180.0;
    assert!(flash_effects(&burst, &[d], &world).is_empty());
}

/// Flash without line of sight: 0 (5.8). The drywall panel blocks the
/// ray from the body to the flash.
#[test]
fn flash_needs_line_of_sight() {
    let world = world_of("testbox");
    let burst = frag_burst([5.5, 1.5, 26.0], FLASH);
    let mut b = body(0, [5.5, 0.0, 22.0], 0, true);
    b.yaw_deg = 0.0; // facing −z, away from the flash
    assert!(flash_effects(&burst, &[b], &world).is_empty());
}

/// Smoke (5.8): grows to the full radius in 1.0 s, lasts 15 s, fades in
/// 2.0 s; the cloud blocks bot vision while it lives.
#[test]
fn smoke_grows_lasts_and_blocks() {
    let mut cloud = ufg_sim::grenade::SmokeCloud {
        pos: [20.0, 1.0, 30.0],
        age_ticks: 0,
    };
    assert_eq!(smoke_radius(&cloud), 0.0);
    cloud.age_ticks = 32; // 0.5 s: half grown
    assert!((smoke_radius(&cloud) - SMOKE_RADIUS_M / 2.0).abs() < 0.01);
    cloud.age_ticks = 64; // 1.0 s: full
    assert_eq!(smoke_radius(&cloud), SMOKE_RADIUS_M);

    // The cloud blocks a line through it and not one past it.
    let clouds = vec![cloud];
    assert!(smoke_blocks([18.0, 1.0, 30.0], [22.0, 1.0, 30.0], &clouds));
    assert!(!smoke_blocks([18.0, 1.0, 36.0], [22.0, 1.0, 36.0], &clouds));

    // Life: 15 s + 2 s fade = 17 s = 1088 ticks; the cloud dies on the
    // tick its age reaches 1088.
    assert_eq!(smoke_life_ticks(), 1088);
    cloud.age_ticks = 1086;
    let mut clouds = vec![cloud];
    step_smoke(&mut clouds);
    assert_eq!(clouds[0].age_ticks, 1087);
    step_smoke(&mut clouds);
    assert!(clouds.is_empty());
}

/// Smoke kind fuses (5.8): flash and smoke 1.5 s = 96 ticks.
#[test]
fn fuse_ticks_per_kind() {
    let world = world_of("testbox");
    let g = throw_grenade(&world, FLASH, [35.0, 1.6, 10.0], [0.0, 0.0, 1.0], false);
    assert_eq!(g.fuse_ticks, 96);
    let g = throw_grenade(&world, SMOKE, [35.0, 1.6, 10.0], [0.0, 0.0, 1.0], false);
    assert_eq!(g.fuse_ticks, 96);
}
