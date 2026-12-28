//! SPEC.md 4.9 — the rows of the 4.9 table: walking, stepping up,
//! slopes, the stair, the low beam, the door passage, "No clipping"
//! (PLR-02) and Sprint, Jump, Fall (PLR-03). The vault rows are in
//! tests/vault.rs (PLR-05); the aim rows to PLR-06; Lean to PLR-04.
//!
//! 15.7: every expected value comes from the spec tables; the tests use
//! the same functions and data as the game (load_all, ufg_map::load,
//! geometry::build, ufg_testkit::InputPlayer).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Player;
use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::rng::draw_u32;
use ufg_sim::movement::{MotorState, MoveInput, World, step_move};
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

const WALK: u32 = 1 << 6;
const CROUCH: u32 = 1 << 4;

/// The horizontal distance covered over the last `window` ticks.
fn travelled(positions: &[[f32; 3]], window: usize) -> f32 {
    let last = *positions.last().expect("positions");
    let first = positions[positions.len() - window - 1];
    let dx = last[0] - first[0];
    let dz = last[2] - first[2];
    (dx * dx + dz * dz).sqrt()
}

fn forward(_t: u32) -> (i8, i8, u32) {
    (0, 127, 0)
}

fn within(value: f32, expected: f32, tolerance: f32) -> bool {
    (value - expected).abs() <= tolerance
}

/// The 4.2 value table, compared value by value (rule: every copied
/// value gets a spec-table test).
#[test]
fn movement_values_match_spec_4_2() {
    let cfg = player_cfg();
    let m = &cfg.movement;
    let s = &cfg.stamina;
    let b = &cfg.body;
    assert!(within(m.walk as f32, 2.6, 1e-9), "walk");
    assert!(within(m.slow_walk as f32, 1.3, 1e-9), "slow_walk");
    assert!(within(m.crouch as f32, 1.2, 1e-9), "crouch");
    assert!(within(m.sprint as f32, 5.0, 1e-9), "sprint");
    assert!(within(m.strafe_factor as f32, 0.85, 1e-9), "strafe_factor");
    assert!(
        within(m.backward_factor as f32, 0.70, 1e-9),
        "backward_factor"
    );
    assert!(within(m.aiming_factor as f32, 0.60, 1e-9), "aiming_factor");
    assert!(
        within(m.weapon_mass_factor_per_kg as f32, 0.015, 1e-9),
        "weapon_mass_factor_per_kg"
    );
    assert!(
        within(m.weapon_mass_reference_kg as f32, 3.0, 1e-9),
        "weapon_mass_reference_kg"
    );
    assert!(
        within(m.ground_acceleration as f32, 18.0, 1e-9),
        "ground_acceleration"
    );
    assert!(
        within(m.ground_braking as f32, 22.0, 1e-9),
        "ground_braking"
    );
    assert!(
        within(m.air_acceleration as f32, 2.0, 1e-9),
        "air_acceleration"
    );
    assert!(within(m.gravity as f32, 9.81, 1e-9), "gravity");
    assert!(within(m.jump_speed as f32, 2.9, 1e-9), "jump_speed");
    assert!(
        within(m.terminal_fall_speed as f32, 30.0, 1e-9),
        "terminal_fall_speed"
    );
    assert!(within(m.step_height as f32, 0.35, 1e-9), "step_height");
    assert!(
        within(m.max_walkable_slope_deg as f32, 46.0, 1e-9),
        "max_walkable_slope_deg"
    );
    assert!(
        within(m.ground_snap_distance as f32, 0.20, 1e-9),
        "ground_snap_distance"
    );
    assert!(within(m.stance_time as f32, 0.30, 1e-9), "stance_time");
    assert!(
        within(m.ground_check_depth as f32, 0.05, 1e-9),
        "ground_check_depth"
    );
    assert!(
        within(m.grounded_max_vertical_speed as f32, 0.5, 1e-9),
        "grounded_max_vertical_speed"
    );
    assert!(within(m.skin_width as f32, 0.01, 1e-9), "skin_width");
    assert_eq!(m.move_iterations, 4, "move_iterations");
    assert!(within(s.max as f32, 100.0, 1e-9), "stamina.max");
    assert!(
        within(s.sprint_cost_per_s as f32, 8.0, 1e-9),
        "sprint_cost_per_s"
    );
    assert!(within(s.jump_cost as f32, 15.0, 1e-9), "jump_cost");
    assert!(within(s.vault_cost as f32, 10.0, 1e-9), "vault_cost");
    assert!(
        within(s.recovery_per_s as f32, 12.0, 1e-9),
        "recovery_per_s"
    );
    assert!(within(s.recovery_delay as f32, 1.5, 1e-9), "recovery_delay");
    assert!(
        within(s.start_sprinting_min as f32, 20.0, 1e-9),
        "start_sprinting_min"
    );
    assert!(
        within(s.stop_sprinting_at as f32, 0.0, 1e-9),
        "stop_sprinting_at"
    );
    assert!(
        within(b.capsule_radius as f32, 0.30, 1e-9),
        "capsule_radius"
    );
    assert!(within(b.height_stand as f32, 1.80, 1e-9), "height_stand");
    assert!(within(b.height_crouch as f32, 1.20, 1e-9), "height_crouch");
    assert!(
        within(m.fall_damage_threshold as f32, 3.0, 1e-9),
        "fall_damage_threshold"
    );
    assert!(
        within(m.fall_damage_per_m as f32, 25.0, 1e-9),
        "fall_damage_per_m"
    );
}

/// "Walk: Forward, 256 ticks → 2.60 m over the last 64 ticks, ±1%."
#[test]
fn walk_forward_distance() {
    let (_, positions) = run("testbox", [2.5, 0.0, 16.0], 90.0, 256, forward);
    let d = travelled(&positions, 64);
    assert!(within(d, 2.6, 0.026), "walk distance {d}");
}

/// "Slow walk: +WALK → 1.30 m over 64 ticks."
#[test]
fn slow_walk_distance() {
    let (_, positions) = run("testbox", [2.5, 0.0, 16.0], 90.0, 256, |_t| (0, 127, WALK));
    let d = travelled(&positions, 64);
    assert!(within(d, 1.3, 0.013), "slow walk distance {d}");
}

/// "Crouch: +CROUCH → 1.20 m over 64 ticks."
#[test]
fn crouch_distance() {
    let (_, positions) = run("testbox", [2.5, 0.0, 16.0], 90.0, 256, |_t| {
        (0, 127, CROUCH)
    });
    let d = travelled(&positions, 64);
    assert!(within(d, 1.2, 0.012), "crouch distance {d}");
}

/// "Strafe: yaw 0, move_x 127, 256 ticks → 2.21 m over 64 ticks, ±1%."
#[test]
fn strafe_distance() {
    let (_, positions) = run("testbox", [2.5, 0.0, 18.0], 0.0, 256, |_t| (127, 0, 0));
    let d = travelled(&positions, 64);
    assert!(within(d, 2.21, 0.0221), "strafe distance {d}");
}

/// "Backward: move_y −127 → 1.82 m over 64 ticks."
#[test]
fn backward_distance() {
    let (_, positions) = run("testbox", [23.0, 0.0, 16.0], 90.0, 256, |_t| (0, -127, 0));
    let d = travelled(&positions, 64);
    assert!(within(d, 1.82, 0.0182), "backward distance {d}");
}

/// "Diagonal: move_x −90, move_y 90, 128 ticks → speed 2.41 m/s ±1%."
#[test]
fn diagonal_speed() {
    let (_, positions) = run("testbox", [2.5, 0.0, 16.0], 90.0, 128, |_t| (-90, 90, 0));
    let d = travelled(&positions, 64);
    assert!(within(d, 2.41, 0.0241), "diagonal speed {d}");
}

/// "Steps up: 0.10, 0.20 and 0.35 m each stepped over; z ends below
/// 9.5 behind the step."
#[test]
fn steps_up() {
    for start in [[2.5, 0.0, 12.5], [5.5, 0.0, 12.5], [8.5, 0.0, 12.5]] {
        let (state, _) = run("testbox", start, 0.0, 128, forward);
        assert!(
            state.pos[2] < 9.5,
            "step at x {} ends at z {}",
            start[0],
            state.pos[2]
        );
    }
}

/// "Step too high (0.45 m): z stays above 11.75 and y = 0."
#[test]
fn step_too_high_blocks() {
    let (state, _) = run("testbox", [11.5, 0.0, 12.5], 0.0, 128, forward);
    assert!(state.pos[2] > 11.75, "z {}", state.pos[2]);
    assert!(state.pos[1].abs() < 0.05, "y {}", state.pos[1]);
}

/// "Slopes: 15/30/45° climbed; highest y ≥ 1.05 / 2.29 / 3.95."
#[test]
fn slopes_climbed() {
    for (start, min_y) in [
        ([3.0, 0.0, 35.0], 1.05),
        ([9.0, 0.0, 35.0], 2.29),
        ([15.0, 0.0, 35.0], 3.95),
    ] {
        let (_, positions) = run("testbox", start, 0.0, 224, forward);
        let highest = positions.iter().fold(f32::MIN, |m, p| m.max(p[1]));
        assert!(highest >= min_y, "ramp at x {} reaches {highest}", start[0]);
    }
}

/// "Too steep (50°): highest y < 0.30."
#[test]
fn too_steep_blocks() {
    let (_, positions) = run("testbox", [21.0, 0.0, 35.0], 0.0, 224, forward);
    let highest = positions.iter().fold(f32::MIN, |m, p| m.max(p[1]));
    assert!(highest < 0.30, "50° ramp reached {highest}");
}

/// "Stair: 16 steps up, land on the platform; y = 3.00 ±0.02."
#[test]
fn stair_to_platform() {
    let (state, _) = run("testbox", [37.0, 0.0, 29.0], 180.0, 208, forward);
    assert!(
        within(state.pos[1], 3.0, 0.02),
        "stair ends at y {}",
        state.pos[1]
    );
}

/// "Low beam, standing: Forward 192 ticks → z below 11.75 (the beam
/// face blocks the capsule)."
#[test]
fn low_beam_blocks_standing() {
    let (state, _) = run("testbox", [31.0, 0.0, 11.0], 180.0, 192, forward);
    assert!(state.pos[2] < 11.75, "z {}", state.pos[2]);
}

/// "Low beam, crouched: 160 ticks crouched, then 32 more — still
/// crouched while z is in [11.7, 15.3]."
#[test]
fn low_beam_passes_crouched() {
    let (state, positions) = run("testbox", [31.0, 0.0, 11.0], 180.0, 192, |t| {
        if t < 160 {
            (0, 127, CROUCH)
        } else {
            (0, 127, 0)
        }
    });
    assert!(state.stance_t >= 0.5, "stance_t {}", state.stance_t);
    let z = positions.last().expect("positions")[2];
    assert!((11.7..=15.3).contains(&z), "z {z}");
}

/// "Doors: open portal passage, Forward 96 ticks → z above 21."
#[test]
fn door_passage() {
    let (state, _) = run("testbox", [27.5, 0.0, 18.5], 180.0, 96, forward);
    assert!(state.pos[2] > 21.0, "z {}", state.pos[2]);
}

/// "No clipping: 10 000 random-input ticks per seed, 10 seeds, in
/// testbox and depot — the capsule never overlaps a solid by more than
/// 0.02 m, never leaves all rooms, y never below the lowest floor."
#[test]
fn no_clipping_random_inputs() {
    for map in ["testbox", "depot"] {
        let cfg = player_cfg();
        let world = world_of(map);
        let lowest = world.lowest_floor_y();
        let rooms = world.rooms().to_vec();
        for seed in 0..10u64 {
            let mut state = MotorState::new(
                [rooms[0][0][0] + 2.0, lowest + 0.01, rooms[0][0][2] + 2.0],
                100.0,
            );
            let mut yaw = 0.0f32;
            for t in 0..10_000u32 {
                let draw = draw_u32(seed, 0, 0, t, 4);
                let buttons = Buttons((draw[0] & 0x3FFF) as u16);
                let move_x = (draw[1] & 0xFF) as i8;
                let move_y = (draw[2] & 0xFF) as i8;
                yaw += ((draw[3] & 0xFF) as f32 - 128.0) * 0.5;
                let input = PlayerInput {
                    move_x,
                    move_y,
                    look_dx: 0,
                    look_dy: 0,
                    buttons,
                    select: 0,
                };
                state = step_move(
                    &state,
                    &MoveInput {
                        input: &input,
                        view_yaw_deg: yaw,
                        ads_t: 0.0,
                        weapon_mass_kg: 0.0,
                    },
                    &cfg,
                    &world,
                );
                let height = ufg_sim::movement::capsule_height(&cfg, state.stance_t);
                let overlaps = world.capsule_overlap_exceeds(
                    state.pos,
                    height,
                    cfg.body.capsule_radius as f32,
                    0.02,
                );
                assert!(
                    !overlaps,
                    "{map} seed {seed} tick {t}: capsule overlaps a solid by more than 0.02 m at {}",
                    fmt3(state.pos)
                );
                assert!(
                    state.pos[1] >= lowest - 0.02,
                    "{map} seed {seed} tick {t}: y {} below the lowest floor {lowest}",
                    state.pos[1]
                );
                let inside = rooms.iter().any(|room| {
                    state.pos[0] >= room[0][0]
                        && state.pos[0] <= room[1][0]
                        && state.pos[2] >= room[0][2]
                        && state.pos[2] <= room[1][2]
                });
                assert!(
                    inside,
                    "{map} seed {seed} tick {t}: {} outside all rooms",
                    fmt3(state.pos)
                );
            }
        }
    }
}

fn fmt3(p: [f32; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", p[0], p[1], p[2])
}

const SPRINT: u32 = 1 << 5;
const JUMP: u32 = 1 << 3;

/// "Sprint: same start, Forward + SPRINT, 224 → 5.00 m ±1 % in the last
/// 64 ticks, stamina between 72 and 74."
#[test]
fn sprint_distance_and_stamina() {
    let (state, positions) = run("testbox", [2.5, 0.0, 16.0], 90.0, 224, |t| {
        if t < 224 { (0, 127, SPRINT) } else { (0, 0, 0) }
    });
    let last = travelled(&positions, 64);
    assert!(within(last, 5.0, 0.05), "last 64 ticks covered {last} m");
    assert!(
        (72.0..=74.0).contains(&state.stamina),
        "stamina {}",
        state.stamina
    );
}

/// "Jump: (10, 0, 18), 0°, JUMP for 1 tick, 64 → highest point 0.45 m
/// ±0.02, back on the ground, stamina 85 before recovery."
#[test]
fn jump_apex_and_stamina() {
    let (state, positions) = run("testbox", [10.0, 0.0, 18.0], 0.0, 64, |t| {
        if t == 0 { (0, 0, JUMP) } else { (0, 0, 0) }
    });
    let highest = positions.iter().fold(f32::MIN, |m, p| m.max(p[1]));
    assert!(within(highest, 0.45, 0.02), "highest point {highest}");
    assert!(state.pos[1].abs() < 0.05, "y {}", state.pos[1]);
    assert!(
        (state.stamina - 85.0).abs() < 0.01,
        "stamina {}",
        state.stamina
    );
}

/// "Fall: (10, 3.0, 18), (10, 3.5, 18), (10, 4.0, 18), none, 128 →
/// damage 0, 13, 25."
#[test]
fn fall_damage() {
    for (start_y, damage) in [(3.0f32, 0.0f32), (3.5, 13.0), (4.0, 25.0)] {
        let (state, _) = run("testbox", [10.0, start_y, 18.0], 0.0, 128, forward);
        assert!(
            (state.fall_damage - damage).abs() < 1e-3,
            "fall from {start_y} m gave damage {}",
            state.fall_damage
        );
    }
}
