//! CORE-07 — the testkit tools (SPEC.md 15.1). One example test uses each
//! tool: headless App builder, input player, state hash, counting allocator.
//! Values copied from the spec are compared with the code (AGENTS.md rule).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::FixedUpdate;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::ResMut;
use bevy::prelude::{Fixed, Time};

use ufg_core::tick::{TICK_HZ, TICK_MS};
use ufg_testkit::{alloc_count, headless, input, state_hash};

const ARCH: &str = include_str!("../../../docs/spec/01-architecture.md");
const QUALITY: &str = include_str!("../../../docs/spec/15-quality.md");

#[test]
fn tools_match_spec_15_1_and_1_10() {
    assert!(
        QUALITY.contains(
            "The counting allocator lives in `ufg_testkit`, the only crate that may use `unsafe`"
        ),
        "allocation row"
    );
    assert!(
        ARCH.contains("No heap allocation per tick in `SimSet` systems after warm-up"),
        "1.10 allocation rule"
    );
    assert!(
        ARCH.contains("`#![forbid(unsafe_code)]` in every crate except `ufg_testkit`"),
        "unsafe rule"
    );
    // Time constants from the 1.6 table.
    assert!(ARCH.contains("| `TICK_HZ` | 64 |"));
    assert!(ARCH.contains("| Tick duration | 15.625 ms"));
    assert_eq!(TICK_HZ, 64);
    assert!((TICK_MS - 15.625).abs() < f32::EPSILON);
}

#[derive(Resource, Default)]
struct TickCounter(u32);

fn count_tick(mut counter: ResMut<TickCounter>) {
    counter.0 += 1;
}

#[test]
fn headless_app_runs_ticks_at_tick_hz() {
    let mut app = headless::build_headless_app();
    app.insert_resource(TickCounter::default());
    app.add_systems(FixedUpdate, count_tick);

    headless::run_fixed_updates(&mut app, 5);
    assert_eq!(
        app.world().get_resource::<TickCounter>().map(|c| c.0),
        Some(5),
        "five fixed updates ran"
    );

    let fixed = app.world().resource::<Time<Fixed>>();
    let timestep_ms = fixed.timestep().as_secs_f64() * 1000.0;
    assert!(
        (timestep_ms - f64::from(TICK_MS)).abs() < 1e-6,
        "timestep is {timestep_ms} ms, expected {TICK_MS}"
    );
}

#[test]
fn input_player_replays_recorded_inputs() {
    let log = input::InputLog {
        inputs: vec![
            input::RecordedInput {
                tick: 1,
                buttons: 3,
                mouse_x: 5,
                mouse_y: -5,
                move_x: 0,
                move_y: 0,
            },
            input::RecordedInput {
                tick: 3,
                buttons: 0,
                mouse_x: 0,
                mouse_y: 0,
                move_x: 0,
                move_y: 0,
            },
        ],
    };
    let mut player = input::InputPlayer::new(log.clone());
    assert_eq!(player.input_for(0), input::RecordedInput::zero(0));
    assert_eq!(
        player.input_for(1),
        input::RecordedInput {
            tick: 1,
            buttons: 3,
            mouse_x: 5,
            mouse_y: -5,
            move_x: 0,
            move_y: 0
        }
    );
    assert_eq!(player.input_for(2), input::RecordedInput::zero(2));
    assert_eq!(player.input_for(3), log.inputs[1]);
    assert_eq!(player.input_for(4), input::RecordedInput::zero(4));

    // RON round trip.
    let text = log.to_ron().expect("to_ron");
    let parsed = input::InputLog::from_ron(&text).expect("from_ron");
    assert_eq!(parsed, log);
}

/// Deterministic replay: 5 000 ticks (the 15.1 determinism row) of a fixed
/// input pattern; the bytes fed to the state hash depend only on the pattern.
fn replayed_state_bytes(ticks: u32) -> Vec<u8> {
    let mut entries = Vec::new();
    let mut tick = 0_u32;
    while tick < ticks {
        if tick.is_multiple_of(100) {
            entries.push(input::RecordedInput {
                tick,
                buttons: tick,
                mouse_x: (tick % 7) as i16,
                mouse_y: -((tick % 5) as i16),
                move_x: 0,
                move_y: 0,
            });
        }
        tick += 1;
    }
    let mut player = input::InputPlayer::new(input::InputLog { inputs: entries });
    let mut out = Vec::new();
    for tick in 0..ticks {
        let frame = player.input_for(tick);
        out.extend_from_slice(&frame.tick.to_le_bytes());
        out.extend_from_slice(&frame.buttons.to_le_bytes());
        out.extend_from_slice(&frame.mouse_x.to_le_bytes());
        out.extend_from_slice(&frame.mouse_y.to_le_bytes());
    }
    out
}

#[test]
fn state_hash_is_identical_on_both_systems() {
    let bytes = replayed_state_bytes(5000);
    let hash = state_hash::state_hash(&bytes);
    assert_eq!(
        hash.as_u64(),
        EXPECTED_HASH,
        "hard-coded on Windows CI and filled in from it"
    );

    // Same replay twice: identical. Different pattern: different.
    let again = state_hash::state_hash(&replayed_state_bytes(5000));
    assert_eq!(again, hash);
    let other = state_hash::state_hash(&replayed_state_bytes(4999));
    assert_ne!(other, hash);
}

#[test]
fn counting_allocator_counts_and_resets() {
    let buffered = [0_u8; 64].to_vec();
    assert_eq!(buffered.len(), 64);
    assert!(
        alloc_count::counts().allocations >= 1,
        "the allocation was counted"
    );
    alloc_count::reset();
    assert_eq!(alloc_count::counts().allocations, 0);
}

#[derive(Resource, Default)]
struct WorkBuffers {
    buffer: Vec<u8>,
}

#[derive(Resource, Default)]
struct AllocStats {
    max_per_tick: usize,
}

/// SimSet-style system: works in reusable buffers and measures the counting
/// allocator around its own body (SPEC.md 1.10: "No heap allocation per tick
/// in `SimSet` systems after warm-up").
fn sim_tick(mut stats: ResMut<AllocStats>, mut buffers: ResMut<WorkBuffers>) {
    let before = alloc_count::counts().allocations;
    buffers.buffer.clear();
    buffers.buffer.extend_from_slice(&[0_u8; 16]);
    let used = alloc_count::counts().allocations - before;
    stats.max_per_tick = stats.max_per_tick.max(used);
}

#[test]
fn sim_set_systems_do_not_allocate_per_tick() {
    let mut app = headless::build_headless_app();
    app.insert_resource(AllocStats::default());
    app.insert_resource(WorkBuffers {
        buffer: Vec::with_capacity(64),
    });
    app.add_systems(FixedUpdate, sim_tick);

    headless::run_fixed_updates(&mut app, 1); // warm-up
    alloc_count::reset();
    headless::run_fixed_updates(&mut app, 1000);
    let stats = app.world().resource::<AllocStats>();
    assert_eq!(
        stats.max_per_tick, 0,
        "SimSet systems allocated {} times in one tick",
        stats.max_per_tick
    );
}

const EXPECTED_HASH: u64 = 5373192850281268432;
