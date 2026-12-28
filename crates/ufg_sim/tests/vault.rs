//! SPEC.md 4.9 — the vault rows: the vault table (4.5) and the 4.4/4.5
//! constants.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! geometry::build, ufg_testkit::InputPlayer).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Player;
use ufg_core::input::{Buttons, PlayerInput};
use ufg_sim::movement::{MotorState, MoveInput, World, step_lean, step_move};
use ufg_testkit::input::{InputLog, InputPlayer, RecordedInput};

fn player_cfg() -> Player {
    ufg_core::data::load_all().expect("load_all").player
}

fn world_of(map: &str) -> World {
    let layout = ufg_map::load(map).expect("load");
    let geom = ufg_map::geometry::build(&layout).expect("build");
    World::new(&layout, &geom)
}

/// Run `ticks` ticks from `start` at `yaw_deg` with a per-tick
/// `(move_x, move_y, buttons)` through the recorded-input player.
/// Returns the final state and every tick's position.
fn run(
    map: &str,
    start: [f32; 3],
    yaw_deg: f32,
    ticks: u32,
    per_tick: impl Fn(u32) -> (i8, i8, u32),
) -> (MotorState, Vec<[f32; 3]>) {
    let cfg = player_cfg();
    let world = world_of(map);
    let entries: Vec<RecordedInput> = (0..ticks)
        .map(|t| {
            let (move_x, move_y, buttons) = per_tick(t);
            RecordedInput {
                tick: t,
                buttons,
                mouse_x: 0,
                mouse_y: 0,
                move_x,
                move_y,
            }
        })
        .collect();
    let mut player = InputPlayer::new(InputLog { inputs: entries });
    let mut state = MotorState::new(start, 100.0);
    let mut positions = Vec::new();
    for t in 0..ticks {
        let rec = player.input_for(t);
        let input = PlayerInput {
            move_x: rec.move_x,
            move_y: rec.move_y,
            look_dx: 0,
            look_dy: 0,
            buttons: Buttons(rec.buttons as u16),
            select: 0,
        };
        state = step_move(
            &state,
            &MoveInput {
                input: &input,
                view_yaw_deg: yaw_deg,
                ads_t: 0.0,
                weapon_mass_kg: 0.0,
            },
            &cfg,
            &world,
        );
        positions.push(state.pos);
    }
    (state, positions)
}

const JUMP: u32 = 1 << 3;
const LEAN_R: u32 = 1 << 8;

/// The 4.5 constants, compared with the spec (15.7).
#[test]
fn vault_constants_match_spec_4_5() {
    let cfg = player_cfg();
    let v = &cfg.vault;
    let cases: [(&str, f64, f64); 8] = [
        ("detection box length", v.detection_ahead, 0.85),
        ("obstacle height min", v.obstacle_height_min, 0.45),
        ("obstacle height max", v.obstacle_height_max, 1.25),
        ("depth to vault", v.depth_to_vault, 0.70),
        ("vault duration", v.duration_vault, 0.55),
        ("climb duration", v.duration_climb, 0.65),
        ("arc point above top", v.arc_point_above_top, 0.25),
        ("exit speed", v.exit_speed, 2.0),
    ];
    for (name, got, want) in cases {
        assert!((got - want).abs() < 1e-9, "{name}: {got} != {want}");
    }
    assert!((cfg.stamina.vault_cost - 10.0).abs() < 1e-9, "vault cost");
}

/// 4.9 vault rows: approach from z = 1.2 at the block centre, yaw 180°,
/// Forward + JUMP at tick 8. Heights 0.50, 1.00 and 1.25 vault:
/// z = 2.85 ±0.1 and y = 0 when the vault completes, 37 ticks after the
/// start (tick 8 + 36 = 44).
#[test]
fn vault_rows() {
    let rows: [(&str, f32, f32); 3] = [
        ("vault_050", 29.0, 0.50),
        ("vault_100", 31.5, 1.00),
        ("vault_125", 34.0, 1.25),
    ];
    for (name, centre, top) in rows {
        let (state, positions) = run("testbox", [centre, 0.0, 1.2], 180.0, 60, |t| {
            (0, 127, if t == 8 { JUMP } else { 0 })
        });
        let end = positions[44];
        assert!(
            (end[2] - 2.85).abs() <= 0.1,
            "{name}: vault ends at z {}, expected 2.85 ±0.1",
            end[2]
        );
        assert!(
            end[1].abs() <= 0.02,
            "{name}: vault ends at y {}, expected 0",
            end[1]
        );
        assert!(!state.vaulting, "{name}: vault still active at tick 44");
        assert!(
            (100.0 - state.stamina - 10.0).abs() <= 0.5,
            "{name}: stamina {} expected 90 ±0.5",
            state.stamina
        );
        let _ = top;
    }
}

/// 4.9 climb rows: approach from z = 5.2, Forward + JUMP at tick 8.
/// Heights 0.50, 1.00 and 1.25 climb: y = block height ±0.02, 43 ticks
/// after the start (tick 8 + 42 = 50).
#[test]
fn climb_rows() {
    let rows: [(&str, f32, f32); 3] = [
        ("climb_050", 29.0, 0.50),
        ("climb_100", 31.5, 1.00),
        ("climb_125", 34.0, 1.25),
    ];
    for (name, centre, top) in rows {
        let (state, _positions) = run("testbox", [centre, 0.0, 5.2], 180.0, 70, |t| {
            (0, 127, if t == 8 { JUMP } else { 0 })
        });
        assert!(!state.vaulting, "{name}: climb still active at tick 50");
        assert!(
            (state.pos[1] - top).abs() <= 0.02,
            "{name}: climb ends at y {} expected {top} ±0.02",
            state.pos[1]
        );
        assert!(
            (100.0 - state.stamina - 10.0).abs() <= 0.5,
            "{name}: stamina expected 90 ±0.5"
        );
    }
}

/// 4.9 table: 0.40 m is too low and 1.40 m too high — neither a vault
/// nor a climb. The JUMP edge is a plain jump instead.
#[test]
fn too_low_and_too_high_no_vault() {
    let rows: [(&str, f32, f32); 2] = [("vault_040", 26.5, 0.40), ("vault_140", 36.5, 1.40)];
    for (name, centre, _top) in rows {
        let (state, positions) = run("testbox", [centre, 0.0, 1.2], 180.0, 60, |t| {
            (0, 127, if t == 8 { JUMP } else { 0 })
        });
        assert!(!state.vaulting, "{name}: vault started");
        assert!(state.vault_t == 0.0, "{name}: vault_t moved");
        let highest = positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(
            highest > 0.1,
            "{name}: expected a jump, highest y {highest}"
        );
    }
}

/// 4.4: lean is not possible while vaulting.
#[test]
fn lean_blocked_while_vaulting() {
    let cfg = player_cfg();
    let world = world_of("testbox");
    let mut state = MotorState::new([29.0, 0.0, 1.2], 100.0);
    let walk = PlayerInput {
        move_y: 127,
        ..PlayerInput::neutral()
    };
    let jump = PlayerInput {
        move_y: 127,
        buttons: Buttons(JUMP as u16),
        ..PlayerInput::neutral()
    };
    let lean = PlayerInput {
        buttons: Buttons(LEAN_R as u16),
        ..PlayerInput::neutral()
    };
    // Ground the player, then press JUMP with move_y > 0.
    for _ in 0..8 {
        state = step_move(
            &state,
            &MoveInput {
                input: &walk,
                view_yaw_deg: 180.0,
                ads_t: 0.0,
                weapon_mass_kg: 0.0,
            },
            &cfg,
            &world,
        );
    }
    state = step_move(
        &state,
        &MoveInput {
            input: &jump,
            view_yaw_deg: 180.0,
            ads_t: 0.0,
            weapon_mass_kg: 0.0,
        },
        &cfg,
        &world,
    );
    assert!(state.vaulting, "expected a vault at the 0.50 block");
    let leaned = step_lean(
        &state,
        &MoveInput {
            input: &lean,
            view_yaw_deg: 180.0,
            ads_t: 0.0,
            weapon_mass_kg: 0.0,
        },
        &cfg,
        &world,
    );
    assert_eq!(leaned.lean, 0.0, "lean while vaulting must be 0");
}
