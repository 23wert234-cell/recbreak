//! PLR-01 done-when tests (SPEC.md 16-tasks.md, PLR-01; rules 3.2, 13.4,
//! 13.5): the sum of ticks equals the raw mouse count.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg::input::{InputCollector, KEY_BINDINGS, MOUSE_BINDINGS, RawInput, UNITS_PER_COUNT};
use ufg_core::input::{Buttons, PlayerInput};

/// The raw mouse count is preserved exactly: every tick's rounding error
/// is carried into the next tick (3.2), so the sum over ticks equals the
/// rounded sum of the raw counts (13.4: 4.4 units per count at 1.0).
#[test]
fn sum_of_ticks_equals_the_raw_mouse_count() {
    let mut collector = InputCollector::new();
    let counts = [1, 1, 1];
    let mut sent = Vec::new();
    for tick in counts {
        let raw = RawInput {
            mouse_counts: [tick as f32, 0.0],
            ..RawInput::default()
        };
        sent.push(collector.collect(&raw, 1.0).look_dx);
    }
    // 4.4 units per count, rounded per tick with the remainder carried:
    // 4, 5, 4 — total 13 = round(3 × 4.4).
    assert_eq!(sent, vec![4, 5, 4], "per-tick units with remainder");
    let total: i32 = sent.iter().map(|&v| v as i32).sum();
    assert_eq!(total, (3.0 * UNITS_PER_COUNT).round() as i32, "the sum");

    // Negative counts round half away from zero (1.12): −4, −5, total −9.
    let mut collector = InputCollector::new();
    let mut total = 0;
    for _ in 0..2 {
        let raw = RawInput {
            mouse_counts: [-1.0, 0.0],
            ..RawInput::default()
        };
        total += i32::from(collector.collect(&raw, 1.0).look_dx);
    }
    assert_eq!(total, -9, "negative counts keep the remainder");

    // Mixed counts: 3, −7, 5 raw counts, total 1 → 4 units overall.
    let mut collector = InputCollector::new();
    let mut total = 0;
    for tick in [3, -7, 5] {
        let raw = RawInput {
            mouse_counts: [tick as f32, 0.0],
            ..RawInput::default()
        };
        total += i32::from(collector.collect(&raw, 1.0).look_dx);
    }
    assert_eq!(total, 4, "mixed counts keep the remainder");
}

/// Toggles resolve on the client before the struct is built (3.2):
/// crouch is a toggle (13.4), aim and sprint are holds.
#[test]
fn toggles_resolve_on_the_client() {
    let mut collector = InputCollector::new();
    let held = Buttons(Buttons::ADS | Buttons::SPRINT);
    let press = RawInput {
        held,
        crouch_pressed: true,
        ..RawInput::default()
    };
    let input = collector.collect(&press, 1.0);
    assert!(input.buttons.has(Buttons::CROUCH), "crouch toggle turns on");
    assert!(input.buttons.has(Buttons::ADS), "aim stays held");
    assert!(input.buttons.has(Buttons::SPRINT), "sprint stays held");

    let again = RawInput {
        held,
        crouch_pressed: true,
        ..RawInput::default()
    };
    let input = collector.collect(&again, 1.0);
    assert!(
        !input.buttons.has(Buttons::CROUCH),
        "crouch toggle turns off"
    );

    // Without the press edge the resolved state persists.
    let idle = RawInput {
        held,
        ..RawInput::default()
    };
    let input = collector.collect(&idle, 1.0);
    assert!(!input.buttons.has(Buttons::CROUCH), "no edge, no change");
}

/// The movement axes and select follow 3.2 and 13.5.
#[test]
fn movement_and_select_follow_the_spec() {
    let mut collector = InputCollector::new();
    let raw = RawInput {
        move_x: 127,
        move_y: -127,
        select: 5,
        ..RawInput::default()
    };
    let input: PlayerInput = collector.collect(&raw, 1.0);
    assert_eq!(input.move_x, 127);
    assert_eq!(input.move_y, -127);
    assert_eq!(input.select, 5);
}

/// Every binding row of 13.5, transcribed from the spec table, and the
/// `Buttons` bit order of 3.2.
#[test]
fn bindings_match_the_spec_table() {
    let expected_keys: &[(&str, &str)] = &[
        ("KeyW", "move forward"),
        ("KeyA", "move left"),
        ("KeyS", "move back"),
        ("KeyD", "move right"),
        ("ShiftLeft", "sprint"),
        ("AltLeft", "slow walk"),
        ("ControlLeft", "crouch"),
        ("Space", "jump"),
        ("KeyQ", "lean left"),
        ("KeyE", "lean right"),
        ("KeyR", "reload"),
        ("KeyT", "magazine check"),
        ("KeyF", "use"),
        ("KeyV", "melee"),
        ("KeyB", "fire mode"),
        ("KeyL", "flashlight"),
        ("Digit1", "primary"),
        ("Digit2", "secondary"),
        ("Digit3", "knife"),
        ("Digit4", "grenade A"),
        ("Digit5", "grenade B"),
    ];
    assert_eq!(KEY_BINDINGS, expected_keys, "13.5 keyboard and mouse table");
    assert_eq!(
        MOUSE_BINDINGS,
        &[("Left", "fire"), ("Right", "aim")],
        "13.5 mouse buttons"
    );

    // 3.2: bits in order from bit 0.
    let expected_bits: &[(&str, u16)] = &[
        ("fire", Buttons::FIRE),
        ("aim", Buttons::ADS),
        ("reload", Buttons::RELOAD),
        ("jump", Buttons::JUMP),
        ("crouch", Buttons::CROUCH),
        ("sprint", Buttons::SPRINT),
        ("slow walk", Buttons::WALK),
        ("lean left", Buttons::LEAN_L),
        ("lean right", Buttons::LEAN_R),
        ("use", Buttons::USE),
        ("melee", Buttons::MELEE),
        ("fire mode", Buttons::FIRE_MODE),
        ("magazine check", Buttons::MAG_CHECK),
        ("flashlight", Buttons::LIGHT),
    ];
    for (index, (action, bit)) in expected_bits.iter().enumerate() {
        assert_eq!(
            ufg::input::held_bit(action),
            Some(*bit),
            "bit {index} of 3.2: {action}"
        );
        assert_eq!(*bit, 1 << index, "bit {index}");
    }
}
