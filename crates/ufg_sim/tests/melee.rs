//! SPEC.md 5.9 — melee: range and back stab. Task WPN-07.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! World::new).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_sim::melee::{KNIFE_DAMAGE, MELEE_DAMAGE, MeleeBody, melee_attack};
use ufg_sim::movement::World;

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

fn hitboxes() -> ufg_core::data::Hitboxes {
    ufg_core::data::load_all().expect("load_all").hitboxes
}

/// The done-when of 16-tasks: the range. The cast reaches 1.6 m; a body
/// whose contact lies beyond it is not hit.
#[test]
fn melee_range() {
    let world = world_of("testbox");
    let hb = hitboxes();
    // Camera at chest height (1.3 m) looking along +z; the chest capsule
    // (r 0.165) widened by the 0.15 m sphere touches at 0.315 m before
    // its axis.
    let camera = [25.0, 1.3, 30.0];
    let dir = [0.0, 0.0, 1.0];

    // 1.5 m: contact at 1.185 m, inside the range.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit = melee_attack(&world, camera, dir, &[b], false).expect("hit at 1.5 m");
    assert_eq!(hit.slot, 1);
    assert!(
        (hit.damage - MELEE_DAMAGE) < 1e-6,
        "damage {:?}",
        hit.damage
    );
    assert!(!hit.back);

    // 1.9 m: contact at 1.585 m, still inside.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 31.9],
    };
    assert!(melee_attack(&world, camera, dir, &[b], false).is_some());

    // 2.0 m: contact at 1.685 m, beyond the 1.6 m range.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 32.0],
    };
    assert!(melee_attack(&world, camera, dir, &[b], false).is_none());
}

/// The done-when of 16-tasks: the back stab. From behind (within 60° of
/// the target's back) the damage is 100 with both; in front it is 55
/// with a firearm and 100 with the knife.
#[test]
fn melee_back_stab() {
    let world = world_of("testbox");
    let hb = hitboxes();
    let camera = [25.0, 1.3, 30.0];
    let dir = [0.0, 0.0, 1.0];

    // Facing away (yaw 180): the attacker is behind → 100 with a firearm.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 180.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit = melee_attack(&world, camera, dir, &[b], false).expect("hit");
    assert!(hit.back);
    assert!(
        (hit.damage - KNIFE_DAMAGE) < 1e-6,
        "damage {:?}",
        hit.damage
    );

    // Facing the attacker (yaw 0): front → 55 with a firearm.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit = melee_attack(&world, camera, dir, &[b], false).expect("hit");
    assert!(!hit.back);
    assert!(
        (hit.damage - MELEE_DAMAGE) < 1e-6,
        "damage {:?}",
        hit.damage
    );

    // Side (yaw 90): 90° off the back, beyond the 60° window → front.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 90.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit = melee_attack(&world, camera, dir, &[b], false).expect("hit");
    assert!(!hit.back);

    // Front with the knife: 100.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit = melee_attack(&world, camera, dir, &[b], true).expect("hit");
    assert!(!hit.back);
    assert!(
        (hit.damage - KNIFE_DAMAGE) < 1e-6,
        "damage {:?}",
        hit.damage
    );
}

/// The first hit counts (5.9): a world hit before the body means no
/// body damage.
#[test]
fn melee_world_blocks() {
    let world = world_of("testbox");
    let hb = hitboxes();
    // The wood panel (x 8..9, z 24..24.1) stands between the camera and
    // the body.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [8.5, 0.0, 24.5],
    };
    assert!(melee_attack(&world, [8.5, 1.3, 23.0], [0.0, 0.0, 1.0], &[b], false).is_none());
}

/// Zones do not matter (5.9): a hit on the pelvis counts like any zone.
#[test]
fn melee_zones_do_not_matter() {
    let world = world_of("testbox");
    let hb = hitboxes();
    // Aim at pelvis height (0.92 m): only the pelvis capsule is on the
    // line.
    let b = MeleeBody {
        slot: 1,
        capsules: &hb.stand,
        yaw_deg: 0.0,
        pos: [25.0, 0.0, 31.5],
    };
    let hit =
        melee_attack(&world, [25.0, 0.92, 30.0], [0.0, 0.0, 1.0], &[b], false).expect("pelvis hit");
    assert!(
        (hit.damage - MELEE_DAMAGE) < 1e-6,
        "damage {:?}",
        hit.damage
    );
}
