//! NET-05 unit tests: every 3.4 and 3.10 value against the spec table,
//! plus the rollback condition, the visual correction and the history ring.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::quant;
use ufg_core::state;
use ufg_net::prediction::{
    ANGLE_ERR_DEG, CORRECTION_HALF_LIFE, INPUT_POLICY_DISABLED, INTERP_MIN_DELAY_S,
    MAX_ROLLBACK_TICKS, MAXIMUM_PREDICTED_TICKS, NetProfile, POS_ERR_M, PredictionHistory,
    SEND_INTERVAL_RATIO, SNAP_M, STATE_POLICY_CHECK, VEL_ERR_M_S, VisualCorrection, error, exceeds,
    snapshot_of,
};

/// 3.4 table, value for value.
#[test]
fn rollback_policy_matches_spec_3_4() {
    const {
        assert!(STATE_POLICY_CHECK, "State: Check");
    }
    const {
        assert!(INPUT_POLICY_DISABLED, "Input: Disabled");
    }
    assert_eq!(MAX_ROLLBACK_TICKS, 20);
    assert_eq!(POS_ERR_M, 0.02);
    assert_eq!(VEL_ERR_M_S, 0.1);
    assert_eq!(ANGLE_ERR_DEG, 0.02);
    assert_eq!(MAXIMUM_PREDICTED_TICKS, 16);
    assert_eq!(CORRECTION_HALF_LIFE, Duration::from_millis(50));
    assert_eq!(SNAP_M, 1.5);
    assert_eq!(INTERP_MIN_DELAY_S, 0.0);
    assert_eq!(SEND_INTERVAL_RATIO, 2.0);
}

/// 3.10 table, value for value.
#[test]
fn net_profiles_match_spec_3_10() {
    let expected = [
        ("lan", 1, 0, 0.0),
        ("good", 20, 3, 0.005),
        ("average", 45, 10, 0.01),
        ("bad", 100, 25, 0.04),
    ];
    assert_eq!(NetProfile::PROFILES.len(), 4);
    for (name, ms, jitter_ms, loss) in expected {
        let profile = NetProfile::by_name(name).expect("profile");
        assert_eq!(profile.one_way, Duration::from_millis(ms));
        assert_eq!(profile.jitter, Duration::from_millis(jitter_ms));
        assert!((profile.loss - loss).abs() < f32::EPSILON);
    }
}

fn snapshot(pos_m: [f32; 3], vel_ms: [f32; 3], yaw_deg: f32) -> ufg_net::prediction::Snapshot {
    ufg_net::prediction::Snapshot {
        motor: state::MotorState {
            pos: quant::quantise_pos(pos_m),
            vel: quant::quantise_vel(vel_ms),
            stance: 0,
            stance_t: 0,
            lean: 0,
            flags: 0,
            vault_t: 0,
            vault_id: 65535,
        },
        aim: state::AimState {
            view_yaw: quant::quantise_angle_deg(yaw_deg),
            view_pitch: 0,
            off_yaw: 0,
            off_pitch: 0,
        },
    }
}

/// 3.4: the rollback condition — each error above its limit rolls back.
#[test]
fn rollback_condition_matches_spec_3_4() {
    let server = snapshot([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0);
    // Within every limit: no rollback.
    assert!(!exceeds(
        &server,
        &snapshot([0.01, 0.0, 0.0], [0.05, 0.0, 0.0], 0.01)
    ));
    // Position above 0.02 m: rollback.
    assert!(exceeds(
        &server,
        &snapshot([0.03, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0)
    ));
    // Velocity above 0.1 m/s: rollback.
    assert!(exceeds(
        &server,
        &snapshot([0.0, 0.0, 0.0], [0.2, 0.0, 0.0], 0.0)
    ));
    // Angle above 0.02°: rollback.
    assert!(exceeds(
        &server,
        &snapshot([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.05)
    ));
    // Any discrete field difference: rollback.
    let mut discrete = snapshot([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0);
    discrete.motor.flags = 1;
    assert!(exceeds(&server, &discrete));
    // The error is reported in the 3.4 units.
    let (pos_err, vel_err, angle_err, _) =
        error(&server, &snapshot([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 90.0));
    assert!((pos_err - 1.0).abs() < 0.001);
    assert!((vel_err - 1.0).abs() < 0.004);
    assert!((angle_err - 90.0).abs() < 0.01);
}

/// 3.4: the visual correction decays with the 50 ms half-life and snaps
/// above 1.5 m.
#[test]
fn visual_correction_decays_and_snaps() {
    let now = std::time::Instant::now();
    let mut correction = VisualCorrection::default();
    correction.apply([1.0, 0.0, 0.0], 10.0, 0.0, now);
    // Half the half-life gone: about 71 % remains (0.5^0.5).
    let (pos, yaw, _) = correction.offset(now + CORRECTION_HALF_LIFE / 2);
    assert!((pos[0] - 0.707).abs() < 0.01, "decay: {pos:?}");
    assert!((yaw - 7.07).abs() < 0.1, "yaw decay: {yaw}");
    // One half-life gone: half remains.
    let (pos, _, _) = correction.offset(now + CORRECTION_HALF_LIFE);
    assert!((pos[0] - 0.5).abs() < 0.01, "half-life: {pos:?}");
    // Above 1.5 m: snap, no decay.
    correction.apply([2.0, 0.0, 0.0], 0.0, 0.0, now);
    let (pos, _, _) = correction.offset(now + CORRECTION_HALF_LIFE);
    assert_eq!(pos[0], 2.0, "snap above 1.5 m: {pos:?}");
}

/// The history ring holds at most `MAX_ROLLBACK_TICKS` entries (3.4).
#[test]
fn history_ring_is_bounded() {
    let mut history = PredictionHistory::new();
    for tick in 0..(MAX_ROLLBACK_TICKS * 2) {
        history.push(
            tick,
            PlayerInput::neutral(),
            snapshot([tick as f32, 0.0, 0.0], [0.0; 3], 0.0),
        );
    }
    assert_eq!(history.len(), MAX_ROLLBACK_TICKS as usize);
    // newest entry at or before the confirmed tick; target 35 was overwritten
    // by the bounded ring after 40 pushes.
    assert_eq!(history.at_or_before(35).expect("match").tick, 35);
    assert_eq!(history.at_or_before(39).expect("match").tick, 39);
    assert!(history.at_or_before(19).is_none());
    // after() yields the entries past a tick, oldest first.
    let after: Vec<u32> = history
        .after(MAX_ROLLBACK_TICKS * 2 - 5)
        .map(|e| e.tick)
        .collect();
    assert_eq!(
        after,
        vec![
            MAX_ROLLBACK_TICKS * 2 - 4,
            MAX_ROLLBACK_TICKS * 2 - 3,
            MAX_ROLLBACK_TICKS * 2 - 2,
            MAX_ROLLBACK_TICKS * 2 - 1
        ]
    );
}

/// The snapshot quantises into the 3.3 units.
#[test]
fn snapshot_uses_quantised_units() {
    let motor = ufg_sim::movement::MotorState::new([0.0, 0.0, 0.0], 100.0);
    let aim = ufg_sim::aim::AimState {
        view_yaw_deg: 90.0,
        view_pitch_deg: 0.0,
        off_yaw_deg: 0.0,
        off_pitch_deg: 0.0,
    };
    let snap = snapshot_of(&motor, &aim);
    assert_eq!(snap.motor.pos, [0, 0, 0]);
    assert_eq!(snap.aim.view_yaw, 16384); // 90° * 65536/360
    let _ = Buttons::default();
}
