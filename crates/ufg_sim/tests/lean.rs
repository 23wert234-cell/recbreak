//! SPEC.md 4.4 and the "Lean" row of 4.9.
//!
//! 4.4: `LEAN_L`/`LEAN_R`, both pressed = no lean; range −1..+1 in
//! `lean`; full lean in 0.18 s; camera offset 0.32 m sideways and 0.06 m
//! down at full lean; camera roll 14°; not possible while sprinting,
//! vaulting or in air; the wall limit casts a sphere of 0.14 m from the
//! centre camera position to the leaned position and limits `lean` to
//! the free fraction.
//!
//! 4.9 Lean: "10 000 random positions, yaws and lean inputs on `depot`:
//! a sphere of 0.13 m at the camera position overlaps no `World` or
//! `Door` solid".
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! geometry::build).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Player;
use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::rng::draw_u32;
use ufg_sim::movement::{MotorState, MoveInput, World, camera_position, step_lean};

const LEAN_L: u32 = 1 << 7;
const LEAN_R: u32 = 1 << 8;

fn player_cfg() -> Player {
    ufg_core::data::load_all().expect("load_all").player
}

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

fn fmt3(p: [f32; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", p[0], p[1], p[2])
}

/// 4.4 table: every value compared with the spec.
#[test]
fn lean_values_match_spec_4_4() {
    let cfg = player_cfg();
    assert!((cfg.lean.full_lean_time - 0.18).abs() < 1e-9);
    assert!((cfg.lean.camera_offset_sideways - 0.32).abs() < 1e-9);
    assert!((cfg.lean.camera_offset_down - 0.06).abs() < 1e-9);
    assert!((cfg.lean.camera_roll_deg - 14.0).abs() < 1e-9);
    assert!((cfg.lean.wall_cast_radius - 0.14).abs() < 1e-9);
}

/// 4.4 "Range −1 (left) to +1 (right)" and "both pressed = no lean",
/// reached in open space where the wall limit does not act.
#[test]
fn lean_signs_and_both_pressed() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    let start = [20.0, 0.01, 20.0];
    for (buttons, want) in [
        (LEAN_R, 1.0f32),
        (LEAN_L, -1.0),
        (LEAN_L | LEAN_R, 0.0),
        (0, 0.0),
    ] {
        let input = PlayerInput {
            move_x: 0,
            move_y: 0,
            look_dx: 0,
            look_dy: 0,
            buttons: Buttons(buttons as u16),
            select: 0,
        };
        let mi = MoveInput {
            input: &input,
            view_yaw_deg: 0.0,
            ads_t: 0.0,
            weapon_mass_kg: 0.0,
        };
        let mut state = MotorState::new(start, 100.0);
        state.grounded = true;
        for _ in 0..12 {
            state = step_lean(&state, &mi, &cfg, &world);
        }
        assert!(
            (state.lean - want).abs() < 1e-3,
            "buttons {buttons:#05b}: lean {} want {want}",
            state.lean
        );
    }
}

/// 4.4 "Speed: full lean in 0.18 s": after 6 ticks (0.09375 s) the lean
/// is at 6/64/0.18 = 0.5208, not yet full.
#[test]
fn lean_rate_is_full_in_0_18_s() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    let input = PlayerInput {
        move_x: 0,
        move_y: 0,
        look_dx: 0,
        look_dy: 0,
        buttons: Buttons(LEAN_R as u16),
        select: 0,
    };
    let mi = MoveInput {
        input: &input,
        view_yaw_deg: 0.0,
        ads_t: 0.0,
        weapon_mass_kg: 0.0,
    };
    let mut state = MotorState::new([20.0, 0.01, 20.0], 100.0);
    state.grounded = true;
    for _ in 0..6 {
        state = step_lean(&state, &mi, &cfg, &world);
    }
    let want = 6.0 / 64.0 / cfg.lean.full_lean_time as f32;
    assert!(
        (state.lean - want).abs() < 1e-3,
        "after 6 ticks lean {} want {want:.4}",
        state.lean
    );
    assert!(
        state.lean < 0.9,
        "lean {} reached full before 0.18 s",
        state.lean
    );
}

/// 4.4 "Not possible while: sprinting, vaulting, in air": the lean
/// returns to 0.
#[test]
fn lean_not_possible_in_air_and_while_sprinting() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    let input = PlayerInput {
        move_x: 0,
        move_y: 0,
        look_dx: 0,
        look_dy: 0,
        buttons: Buttons(LEAN_R as u16),
        select: 0,
    };
    let mi = MoveInput {
        input: &input,
        view_yaw_deg: 0.0,
        ads_t: 0.0,
        weapon_mass_kg: 0.0,
    };
    for (grounded, sprinting) in [(false, false), (true, true)] {
        let mut state = MotorState::new([20.0, 0.01, 20.0], 100.0);
        state.grounded = grounded;
        state.sprinting = sprinting;
        for _ in 0..12 {
            state = step_lean(&state, &mi, &cfg, &world);
        }
        assert!(
            state.lean.abs() < 1e-6,
            "grounded {grounded} sprinting {sprinting}: lean {} want 0",
            state.lean
        );
    }
}

/// 4.4 wall limit: at (0.4, 0, 20) in testbox, yaw 180° (right = west,
/// toward the wall whose face is at x = 0), the sphere of 0.14 m cast
/// from the centre camera position touches the wall after 0.26 m of the
/// offset (centre 0.4 m away, radius 0.14 m): toi = 0.26/|(0.32, 0.06)|
/// = 0.7985, so `lean` is limited to 0.7985 and the camera ends 0.1445 m
/// from the wall: the sphere of 0.13 m does not overlap.
#[test]
fn lean_wall_limit() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    let input = PlayerInput {
        move_x: 0,
        move_y: 0,
        look_dx: 0,
        look_dy: 0,
        buttons: Buttons(LEAN_R as u16),
        select: 0,
    };
    let mi = MoveInput {
        input: &input,
        view_yaw_deg: 180.0,
        ads_t: 0.0,
        weapon_mass_kg: 0.0,
    };
    let mut state = MotorState::new([0.4, 0.01, 20.0], 100.0);
    state.grounded = true;
    for _ in 0..12 {
        state = step_lean(&state, &mi, &cfg, &world);
    }
    let dlen = (0.32f32 * 0.32 + 0.06 * 0.06).sqrt();
    let want_lean = 0.26 / 0.32;
    assert!(
        (state.lean - want_lean).abs() < 5e-3,
        "wall-limited lean {} want {want_lean:.4} (dlen {dlen:.4})",
        state.lean
    );
    let cam = camera_position(state.pos, state.stance_t, 180.0, state.lean, &cfg);
    let want_x = 0.4 - 0.32 * want_lean;
    assert!(
        (cam[0] - want_x).abs() < 5e-3,
        "camera x {} want {want_x:.4} at {}",
        cam[0],
        fmt3(cam)
    );
    assert!(
        !world.sphere_overlaps(cam, 0.13),
        "sphere at {} overlaps a solid",
        fmt3(cam)
    );
}

/// 4.9 "Lean": 10 000 random positions, yaws and lean inputs on depot;
/// a sphere of 0.13 m at the camera position overlaps no World or Door
/// solid. Positions sit 0.35 m inside each room and are valid body
/// positions (the standing capsule clear), so a full lean would put the
/// camera 0.03–0.05 m from a wall face: without the wall limit the
/// sphere overlaps and this test fails.
#[test]
fn lean_camera_sphere_never_overlaps() {
    let cfg = player_cfg();
    let world = world_of("depot");
    let rooms = world.rooms().to_vec();
    const MARGIN: f32 = 0.35;
    let mut leaned = 0u32;
    let mut limited = 0u32;
    let mut used = 0u32;
    for seed in 0..10_000u64 {
        // A random position that is a valid body position: the standing
        // capsule at `pos` intersects no solid.
        let mut attempt_no = 0u32;
        let draw = loop {
            let attempt = draw_u32(seed, 0, 0, attempt_no, 6);
            attempt_no += 1;
            let room = rooms[(attempt[0] as usize) % rooms.len()];
            let x = room[0][0]
                + MARGIN
                + ((attempt[1] & 0xFFFF) as f32 / 65535.0)
                    * (room[1][0] - room[0][0] - 2.0 * MARGIN);
            let z = room[0][2]
                + MARGIN
                + ((attempt[2] & 0xFFFF) as f32 / 65535.0)
                    * (room[1][2] - room[0][2] - 2.0 * MARGIN);
            if world.capsule_clear(
                [x, room[0][1] + 0.01, z],
                ufg_sim::movement::capsule_height(&cfg, 0.0),
                cfg.body.capsule_radius as f32,
            ) {
                break attempt;
            }
        };
        let room = rooms[(draw[0] as usize) % rooms.len()];
        let x = room[0][0]
            + MARGIN
            + ((draw[1] & 0xFFFF) as f32 / 65535.0) * (room[1][0] - room[0][0] - 2.0 * MARGIN);
        let z = room[0][2]
            + MARGIN
            + ((draw[2] & 0xFFFF) as f32 / 65535.0) * (room[1][2] - room[0][2] - 2.0 * MARGIN);
        let yaw = ((draw[3] & 0xFFFF) as f32 / 65535.0) * 360.0;
        let buttons = Buttons((draw[4] & 0x1F0) as u16);
        let input = PlayerInput {
            move_x: 0,
            move_y: 0,
            look_dx: 0,
            look_dy: 0,
            buttons,
            select: 0,
        };
        let mi = MoveInput {
            input: &input,
            view_yaw_deg: yaw,
            ads_t: 0.0,
            weapon_mass_kg: 0.0,
        };
        let mut state = MotorState::new([x, room[0][1] + 0.01, z], 100.0);
        state.grounded = true;
        for _ in 0..12 {
            state = step_lean(&state, &mi, &cfg, &world);
        }
        let leaning = state.lean.abs() > 0.5;
        if leaning {
            leaned += 1;
            if state.lean.abs() < 0.999 {
                limited += 1;
            }
        }
        let cam = camera_position(state.pos, state.stance_t, yaw, state.lean, &cfg);
        used += 1;
        if world.sphere_overlaps(cam, 0.13) {
            panic!(
                "seed {seed}: sphere of 0.13 m at {} (yaw {yaw:.1}, lean {:.3}) overlaps a solid",
                fmt3(cam),
                state.lean
            );
        }
    }
    assert_eq!(used, 10_000);
    assert!(leaned > 0, "no seed leaned past 0.5");
    assert!(limited > 0, "no seed hit the wall limit");
}
