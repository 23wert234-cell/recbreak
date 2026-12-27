//! CORE-05 — IDs, quantised types, `libm` math, tick type, seeded random
//! streams. Every value copied from the spec tables (SPEC.md 1.6, 3.3) is
//! compared against the code (AGENTS.md rule). The "Done when" column is
//! proven here: round-trip error below one unit, same random sequence on both
//! systems.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::{ids, math, quant, rng, tick};

const ARCH: &str = include_str!("../../../docs/spec/01-architecture.md");
const NETCODE: &str = include_str!("../../../docs/spec/03-netcode.md");

/// The cell of the first table row whose first cell contains `needle`.
fn row_cell<'a>(spec: &'a str, needle: &str, column: usize) -> &'a str {
    for line in spec.lines() {
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim())
            .collect();
        if cells.first().is_some_and(|c| c.contains(needle)) {
            return cells
                .get(column)
                .unwrap_or_else(|| panic!("row {needle:?} has no column {column}"));
        }
    }
    panic!("no spec row containing {needle:?}");
}

/// The first number found in `text`.
fn first_number(text: &str) -> f64 {
    let digits: String = text
        .chars()
        .scan(false, |in_number, c| {
            let taking = c.is_ascii_digit() || (c == '.' && !text.starts_with("1/"));
            *in_number = taking;
            Some(taking.then_some(c))
        })
        .flatten()
        .collect();
    digits
        .parse()
        .unwrap_or_else(|e| panic!("number in {text:?}: {e}"))
}

#[test]
fn time_constants_match_spec_1_6() {
    assert_eq!(
        tick::TICK_HZ as f64,
        first_number(row_cell(ARCH, "`TICK_HZ`", 1))
    );
    assert_eq!(
        tick::TICK_MS as f64,
        first_number(row_cell(ARCH, "Tick duration", 1))
    );
    assert_eq!(
        tick::MAX_CATCHUP_TICKS as f64,
        first_number(row_cell(ARCH, "Maximum catch-up", 1))
    );
    assert_eq!(
        tick::REPLICATION_HZ as f64,
        first_number(row_cell(ARCH, "Replication send rate", 1))
    );
    // "Counted in ticks (`u32`), never in floating-point seconds".
    assert!(ARCH.contains("Counted in ticks (`u32`)"));
    assert_eq!(Tick::default().as_u32(), 0);
}

use ufg_core::tick::Tick;

#[test]
fn quantised_units_match_spec_3_3() {
    // "position `[i32;3]` in 1/1024 m"
    assert!(NETCODE.contains("`[i32;3]` in 1/1024 m"));
    assert_eq!(quant::POS_UNIT_M, 1.0 / 1024.0);
    // "velocity `[i16;3]` in 1/256 m/s"
    assert!(NETCODE.contains("`[i16;3]` in 1/256 m/s"));
    assert_eq!(quant::VEL_UNIT_M_S, 1.0 / 256.0);
    // "unit 360/65536 degrees"
    assert!(NETCODE.contains("unit 360/65536 degrees"));
    assert_eq!(quant::ANGLE_UNIT_DEG, 360.0 / 65536.0);
    // "Slot (16 fixed)"
    assert!(NETCODE.contains("Slot (16 fixed)"));
    assert_eq!(ids::MAX_SLOTS, 16);
}

#[test]
fn position_round_trip_below_one_unit() {
    let mut q = -2_000_000_i32;
    while q < 2_000_000 {
        let metres = quant::dequantise_pos_m(q);
        assert!((quant::quantise_pos_m(metres) - q).abs() <= 1, "q = {q}");
        q += 977; // stride so the sweep stays fast
    }
    // arbitrary values, error strictly below one unit
    for i in 0..10_000 {
        let v = (i as f32) * 0.0013 - 6.5;
        let round = quant::dequantise_pos_m(quant::quantise_pos_m(v));
        assert!((round - v).abs() < quant::POS_UNIT_M, "v = {v}");
    }
    // the spec position type: [i32;3]
    let p = [1.5, -2.5, 0.0];
    let q = quant::quantise_pos(p);
    assert_eq!(q, [1536, -2560, 0]);
}

#[test]
fn velocity_round_trip_below_one_unit() {
    for i in 0..10_000 {
        let v = (i as f32) * 0.025 - 127.0;
        let round = quant::dequantise_vel_m_s(quant::quantise_vel_m_s(v));
        assert!((round - v).abs() < quant::VEL_UNIT_M_S, "v = {v}");
    }
    let vel = [1.0, -8.0, 0.5];
    assert_eq!(quant::quantise_vel(vel), [256, -2048, 128]);
}

#[test]
fn angle_round_trip_below_one_unit() {
    for i in 0..10_000 {
        let v = (i as f32) * 0.036 - 180.0;
        let round = quant::dequantise_signed_angle_deg(quant::quantise_signed_angle_deg(v));
        assert!((round - v).abs() < quant::ANGLE_UNIT_DEG, "v = {v}");
    }
    for i in 0..10_000 {
        let v = (i as f32) * 0.036;
        let round = quant::dequantise_angle_deg(quant::quantise_angle_deg(v));
        assert!((round - v).abs() < quant::ANGLE_UNIT_DEG, "v = {v}");
    }
    // wrap: 360 -> 0, negative angles wrap into 0..360
    assert_eq!(quant::quantise_angle_deg(360.0), 0);
    assert_eq!(quant::quantise_angle_deg(-90.0), 49152);
}

#[test]
fn slot_ids_validate() {
    assert!(ids::SlotId::new(0).is_some());
    assert!(ids::SlotId::new(15).is_some());
    assert!(ids::SlotId::new(16).is_none());
    assert_eq!(ids::SlotId(15).next(), ids::SlotId(0));
}

#[test]
fn tick_arithmetic() {
    assert_eq!(Tick(5).next(), Tick(6));
    assert_eq!(Tick(5).until(Tick(2)), 3);
    assert_eq!(Tick(u32::MAX).next(), Tick(0));
}

#[test]
fn libm_math_matches_known_values() {
    assert_eq!(math::sin(0.0), 0.0);
    assert_eq!(math::cos(0.0), 1.0);
    assert_eq!(math::exp(0.0), 1.0);
    let pi = std::f32::consts::PI;
    assert!((math::sin(pi / 2.0) - 1.0).abs() < 1e-6);
    assert!((math::atan2(1.0, 0.0) - pi / 2.0).abs() < 1e-6);
    assert!((math::tan(pi / 4.0) - 1.0).abs() < 1e-6);
}

#[test]
fn random_seed_follows_spec_1_9() {
    // seed = blake3(match_seed, purpose_id, entity_net_id, counter) truncated to 64 bits
    let mut hasher = blake3::Hasher::new();
    hasher.update(&0x0102_0304_0506_0708_u64.to_le_bytes());
    hasher.update(&11_u32.to_le_bytes());
    hasher.update(&22_u32.to_le_bytes());
    hasher.update(&33_u32.to_le_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&digest.as_bytes()[..8]);
    assert_eq!(
        rng::stream_seed(0x0102_0304_0506_0708, 11, 22, 33),
        u64::from_le_bytes(bytes)
    );
}

#[test]
fn random_sequence_matches_the_stored_values() {
    // Hard-coded from rand_pcg 0.10.3 on Linux; PCG is pure integer arithmetic,
    // so the same sequence must appear on Windows (CI runs this test there).
    let want = [3502563499_u32, 3604138984, 3865797411, 969723043];
    assert_eq!(rng::draw_u32(0xdead_beef_cafe_1234, 1, 2, 3, 4), want);
}
