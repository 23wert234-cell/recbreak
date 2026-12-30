//! MAP-05 done-when tests (SPEC.md 16-tasks.md, MAP-05; rules 12.1, 3.3):
//! - a leaf opens away from the user in 29 ticks;
//! - both doors of testbox behave as the spec says;
//! - a Body in the way keeps the leaf open;
//! - a ray through the opening is free after 29 ticks.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_map::mapbin::{Axis, DoorBin};
use ufg_sim::doors::{
    Body, DoorSim, MOVE_TICKS, OPEN_DEG, USE_CONE_DEG, USE_REACH_M, leaf_blocks_ray, leaf_bounds,
    leaf_hits_body, segment_hits_aabb, step_door, use_door,
};

fn testbox() -> (DoorBin, DoorBin) {
    let layout = ufg_map::load("testbox").expect("load testbox");
    let geom = ufg_map::geometry::build(&layout).expect("build testbox");
    let b01 = geom
        .doors
        .iter()
        .find(|d| d.id == "b01")
        .cloned()
        .expect("b01");
    let b02 = geom
        .doors
        .iter()
        .find(|d| d.id == "b02")
        .cloned()
        .expect("b02");
    (b01, b02)
}

/// 0.45 s at 64 Hz, rounded: the spec's own numbers (12.1, 1.12).
#[test]
fn constants_match_the_spec() {
    assert_eq!(MOVE_TICKS, ((0.45_f32 * 64.0).round()) as u32);
    assert_eq!(OPEN_DEG, 100.0);
    assert_eq!(USE_REACH_M, 1.5);
    assert_eq!(USE_CONE_DEG, 40.0);
}

/// A leaf opens away from the user in 29 ticks (12.1).
#[test]
fn leaf_opens_away_from_the_user_in_29_ticks() {
    let (_, b02) = testbox();
    assert!(b02.leaf);
    assert_eq!(b02.axis, Axis::Z);
    // The user stands north of the wall (z < 20) and looks south.
    let cam = [30.5, 1.6, 19.0];
    let yaw = 180.0; // south (+Z), 1.12 convention
    let side = ufg_sim::doors::side_of(&b02, cam);
    assert_eq!(side, -1.0);

    let mut sim = DoorSim::new();
    let state = use_door(&mut sim, cam, yaw, &b02, side).expect("use takes effect");
    assert!(state.open);
    assert_eq!(state.dir, 1); // away from the user at -Z: swing to +Z

    // 28 ticks: not yet fully open.
    for _ in 0..28 {
        step_door(&mut sim, &b02, &[]);
    }
    assert_eq!(sim.ticks, 28);
    assert!(sim.angle_deg() < OPEN_DEG);
    assert!(sim.moving());

    // The 29th tick settles the leaf at 100 degrees.
    step_door(&mut sim, &b02, &[]);
    assert_eq!(sim.ticks, MOVE_TICKS);
    assert!(!sim.moving());
    assert!((sim.angle_deg() - OPEN_DEG).abs() < 1e-3);

    // The leaf swung to the +Z side, away from the user at -Z.
    let (min, max) = leaf_bounds(&b02, (0.0, b02.width), state.dir, sim.angle_deg());
    assert!(
        max[2] > b02.hinge[2] + 0.5,
        "leaf must swing away from the user"
    );
    assert!(
        min[0] < b02.hinge[0] + b02.width,
        "leaf rotated off the wall"
    );
}

/// Both doors of testbox: b01 is an opening with no leaf, b02 is a
/// leaf door (12.1 table testbox.doors).
#[test]
fn both_testbox_doors_behave_as_specified() {
    let (b01, b02) = testbox();
    assert!(!b01.leaf, "b01 is an open door");
    assert!(b02.leaf, "b02 is a leaf door");
    assert_eq!(b01.width, 1.2);
    assert_eq!(b02.width, 1.2);
    assert!((b01.height - 2.1).abs() < 1e-3, "door height for width 1.2");

    // b01: the opening is free from the start, no leaf ever blocks it.
    assert!(
        !leaf_blocks_ray(&b01, 0, 0.0, [27.5, 1.0, 18.0], [27.5, 1.0, 22.0]),
        "the open door b01 is free"
    );
    // b02 closed: the leaf covers the whole opening and blocks the ray.
    assert!(
        leaf_blocks_ray(&b02, 1, 0.0, [30.5, 1.0, 18.0], [30.5, 1.0, 22.0]),
        "the closed leaf covers the opening"
    );
    let mut sim = DoorSim::new();
    let cam = [30.5, 1.6, 19.0];
    use_door(
        &mut sim,
        cam,
        180.0,
        &b02,
        ufg_sim::doors::side_of(&b02, cam),
    );
    for _ in 0..MOVE_TICKS {
        step_door(&mut sim, &b02, &[]);
    }
    assert!(
        !leaf_blocks_ray(
            &b02,
            sim.state.dir,
            sim.angle_deg(),
            [30.5, 1.0, 18.0],
            [30.5, 1.0, 22.0]
        ),
        "the opened leaf leaves the ray free"
    );
}

/// A Body in the way keeps the leaf open (12.1: the moving leaf is a
/// kinematic collider on layer Door).
#[test]
fn a_body_in_the_way_keeps_the_leaf_open() {
    let (_, b02) = testbox();
    let cam = [30.5, 1.6, 19.0];
    let side = ufg_sim::doors::side_of(&b02, cam);

    let mut sim = DoorSim::new();
    use_door(&mut sim, cam, 180.0, &b02, side).expect("open");
    for _ in 0..MOVE_TICKS {
        step_door(&mut sim, &b02, &[]);
    }
    assert!((sim.angle_deg() - OPEN_DEG).abs() < 1e-3);

    // A Body stands in the closing path of the leaf.
    let body = Body {
        pos: [30.5, 0.0, 20.15],
        radius: 0.35,
        height: 1.8,
    };
    assert!(
        leaf_hits_body(&b02, sim.state.dir, 0.0, &[body]),
        "test setup"
    );

    // Closing: the Body keeps the leaf open.
    use_door(&mut sim, cam, 180.0, &b02, side).expect("close takes effect");
    assert!(!sim.state.open);
    let changed = step_door(&mut sim, &b02, &[body]);
    assert_eq!(changed.map(|s| s.open), Some(true), "the leaf stays open");
    assert_eq!(sim.ticks, 0);
}

/// A ray through the opening is free after 29 ticks (12.1).
#[test]
fn ray_through_the_opening_is_free_after_29_ticks() {
    let (_, b02) = testbox();
    let cam = [30.5, 1.6, 19.0];
    let ray = ([30.5, 1.0, 17.0], [30.5, 1.0, 23.0]);

    let mut sim = DoorSim::new();
    let side = ufg_sim::doors::side_of(&b02, cam);
    use_door(&mut sim, cam, 180.0, &b02, side).expect("open");
    // Closed: the leaf covers the opening.
    assert!(leaf_blocks_ray(&b02, 1, 0.0, ray.0, ray.1));

    for _ in 0..MOVE_TICKS {
        step_door(&mut sim, &b02, &[]);
    }
    assert_eq!(sim.ticks, MOVE_TICKS);
    assert!(
        !leaf_blocks_ray(&b02, sim.state.dir, sim.angle_deg(), ray.0, ray.1),
        "the opened leaf must leave the ray free"
    );

    // The wall itself carries the ray only through the opening: the
    // doorwall boxes of testbox block a ray beside the door.
    let layout = ufg_map::load("testbox").expect("load testbox");
    let geom = ufg_map::geometry::build(&layout).expect("build testbox");
    let blocked = |ray: ([f32; 3], [f32; 3])| -> bool {
        let (a, b) = ray;
        geom.solids.iter().any(|s| {
            if let ufg_map::mapbin::Shape::Box { min, max } = &s.shape {
                segment_hits_aabb(a, b, *min, *max)
            } else {
                false
            }
        })
    };
    assert!(
        !blocked(ray),
        "the ray through the opening must miss every wall solid"
    );
    // A ray one metre east still hits the doorwall.
    assert!(
        blocked(([31.5, 1.0, 17.0], [31.5, 1.0, 23.0])),
        "the wall beside the door must block"
    );
}

/// USE limits (12.1): 1.5 m reach, 40 degrees cone, nothing while the
/// leaf moves.
#[test]
fn use_limits() {
    let (_, b02) = testbox();
    let cam = [30.5, 1.6, 19.0];
    let side = ufg_sim::doors::side_of(&b02, cam);

    // Too far: 3 m north.
    let mut far = DoorSim::new();
    assert!(use_door(&mut far, [30.5, 1.6, 17.0], 180.0, &b02, side).is_none());

    // Out of the cone: look east (90 degrees) from beside the door.
    let mut cone = DoorSim::new();
    assert!(use_door(&mut cone, cam, 90.0, &b02, side).is_none());

    // While the leaf moves: no effect.
    let mut moving = DoorSim::new();
    use_door(&mut moving, cam, 180.0, &b02, side).expect("open");
    step_door(&mut moving, &b02, &[]);
    assert!(moving.moving());
    assert!(use_door(&mut moving, cam, 180.0, &b02, side).is_none());
}

/// 12.1 "Door leaf": the double door w03 of ward has two leaves that close
/// the opening together and both swing away from the user.
#[test]
fn double_door_has_two_leaves() {
    let layout = ufg_map::load("ward").unwrap();
    let geometry = ufg_map::geometry::build(&layout).unwrap();
    let w03 = geometry.doors.iter().find(|d| d.id == "w03").unwrap();
    let leaves = ufg_sim::doors::leaves(w03);
    assert_eq!(leaves.len(), 2);
    let closed: Vec<_> = leaves
        .iter()
        .map(|&l| leaf_bounds(w03, l, 1, 0.0))
        .collect();
    let x = w03.hinge[0];
    assert!((closed[0].0[0] - x).abs() < 1e-3 && (closed[0].1[0] - x - 1.2).abs() < 1e-3);
    assert!((closed[1].0[0] - x - 1.2).abs() < 1e-3 && (closed[1].1[0] - x - 2.4).abs() < 1e-3);
    for &l in &leaves {
        let (min, max) = leaf_bounds(w03, l, 1, OPEN_DEG);
        assert!(max[2] > w03.hinge[2] + 1.0 && min[2] > w03.hinge[2] - 0.3);
    }
    let (a, b) = ([x + 1.2, 1.0, 19.0], [x + 1.2, 1.0, 21.0]);
    assert!(leaf_blocks_ray(
        w03,
        1,
        0.0,
        [x + 0.6, 1.0, 19.0],
        [x + 0.6, 1.0, 21.0]
    ));
    assert!(
        !leaf_blocks_ray(w03, 1, OPEN_DEG, a, b),
        "the middle is free"
    );
}
