//! NET-05 — prediction, quantised state, rollback and correction
//! (SPEC.md 3.4).
//!
//! The simulation is a resource ([`ufg_sim::plugin::MatchSim`]), not ECS
//! entities, so prediction works on the quantised netcode state directly:
//!
//! * the server writes the quantised [`ufg_core::state::MotorState`] and
//!   [`ufg_core::state::AimState`] of every connected body every tick and
//!   replicon replicates them (3.3);
//! * the client records its predicted quantised state and the input of
//!   every tick in a ring buffer of [`MAX_ROLLBACK_TICKS`] entries;
//! * when a confirmed server tick arrives, the client selects the prediction
//!   at that tick; if the error is above the 3.4 rollback condition, it restores
//!   the quantised state, replays the recorded inputs up to the present and records
//!   a visual correction (3.4: decay half-life 50 ms, snap above 1.5 m).
#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use ufg_core::input::PlayerInput;
use ufg_core::quant;
use ufg_core::state;
use ufg_sim::aim::AimState;
use ufg_sim::plugin::{ActiveInput, MatchSim, SimSet};

use lightyear::link::prelude::LinkConditionerConfig;
use lightyear::link::{Link, RecvLinkConditioner};
use lightyear::prelude::CorrectionPolicy;
use lightyear::prelude::client::Client;
use lightyear::prelude::input::client::InputSystems;
use lightyear::prelude::{
    ConfirmedHistory, LocalTimeline, NetworkTarget, Predicted, PredictionManager,
    PredictionSystems, PredictionTarget, RemoteId, ReplicationCheckpointMap, Rollback,
    RollbackMode, Tick, is_in_rollback,
};

/// 3.4: the rollback policy. State: `Check`; input: `Disabled` — inputs
/// are not rewound, only replayed forward after a rollback.
pub const STATE_POLICY_CHECK: bool = true;
pub const INPUT_POLICY_DISABLED: bool = true;
/// 3.4: at most this many ticks roll back.
pub const MAX_ROLLBACK_TICKS: u32 = 20;
/// 3.4 rollback condition: position error above this, in metres.
pub const POS_ERR_M: f32 = 0.02;
/// 3.4 rollback condition: velocity error above this, in m/s.
pub const VEL_ERR_M_S: f32 = 0.1;
/// 3.4 rollback condition: angle error above this, in degrees.
pub const ANGLE_ERR_DEG: f32 = 0.02;
/// 3.4: at most this many ticks are predicted ahead.
pub const MAXIMUM_PREDICTED_TICKS: u32 = 16;
/// 3.4: the visual correction decays with this half-life.
pub const CORRECTION_HALF_LIFE: Duration = Duration::from_millis(50);
/// 3.4: a position error above this snaps, it does not decay.
pub const SNAP_M: f32 = 1.5;
/// 3.4: interpolation minimum delay, in seconds.
pub const INTERP_MIN_DELAY_S: f32 = 0.0;
/// 3.4: interpolation send interval ratio (62.5 ms at 32 Hz).
pub const SEND_INTERVAL_RATIO: f32 = 2.0;

/// One tick of predicted simulation: the input and the quantised state
/// it produced.
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub tick: u32,
    pub input: PlayerInput,
    pub snapshot: Snapshot,
}

/// The quantised netcode state of one body (3.3) — the form both the
/// server snapshot and the client prediction are compared in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Snapshot {
    pub motor: state::MotorState,
    pub aim: state::AimState,
}

pub fn snapshot_of(motor: &ufg_sim::movement::MotorState, aim: &AimState) -> Snapshot {
    let flags =
        (motor.grounded as u8) | ((motor.sprinting as u8) << 1) | ((motor.vaulting as u8) << 2);
    Snapshot {
        motor: state::MotorState {
            pos: quant::quantise_pos(motor.pos),
            vel: quant::quantise_vel(motor.vel),
            stance: u8::from(motor.stance_t > 0.5),
            stance_t: (motor.stance_t * 255.0).round().clamp(0.0, 255.0) as u8,
            lean: (motor.lean * 127.0).round().clamp(-127.0, 127.0) as i8,
            flags,
            vault_t: (motor.vault_t * 255.0).round().clamp(0.0, 255.0) as u8,
            vault_id: 65535,
        },
        aim: state::AimState {
            view_yaw: quant::quantise_angle_deg(aim.view_yaw_deg),
            view_pitch: quant::quantise_signed_angle_deg(aim.view_pitch_deg),
            off_yaw: quant::quantise_signed_angle_deg(aim.off_yaw_deg),
            off_pitch: quant::quantise_signed_angle_deg(aim.off_pitch_deg),
        },
    }
}

/// Dequantise a quantised position array to metres.
fn pos_m(arr: [i32; 3]) -> [f32; 3] {
    [
        quant::dequantise_pos_m(arr[0]),
        quant::dequantise_pos_m(arr[1]),
        quant::dequantise_pos_m(arr[2]),
    ]
}

/// Dequantise a quantised velocity array to m/s.
fn vel_m(arr: [i16; 3]) -> [f32; 3] {
    [
        quant::dequantise_vel_m_s(arr[0]),
        quant::dequantise_vel_m_s(arr[1]),
        quant::dequantise_vel_m_s(arr[2]),
    ]
}

/// The angle difference in degrees, wrapped to `[-180, 180)`.
fn angle_diff_deg(a: f32, b: f32) -> f32 {
    let mut d = (a - b).rem_euclid(360.0);
    if d >= 180.0 {
        d -= 360.0;
    }
    d
}

/// The error of `predicted` against `server`, in the 3.4 units: position
/// metres, velocity m/s, angle degrees, and whether any discrete field
/// differs.
pub fn error(server: &Snapshot, predicted: &Snapshot) -> (f32, f32, f32, bool) {
    let sp = pos_m(server.motor.pos);
    let pp = pos_m(predicted.motor.pos);
    let pos_err = (sp[0] - pp[0])
        .abs()
        .max((sp[1] - pp[1]).abs())
        .max((sp[2] - pp[2]).abs());
    let sv = vel_m(server.motor.vel);
    let pv = vel_m(predicted.motor.vel);
    let vel_err = (sv[0] - pv[0])
        .abs()
        .max((sv[1] - pv[1]).abs())
        .max((sv[2] - pv[2]).abs());
    let angle_err = angle_diff_deg(
        quant::dequantise_angle_deg(server.aim.view_yaw),
        quant::dequantise_angle_deg(predicted.aim.view_yaw),
    )
    .abs()
    .max(
        angle_diff_deg(
            quant::dequantise_signed_angle_deg(server.aim.view_pitch),
            quant::dequantise_signed_angle_deg(predicted.aim.view_pitch),
        )
        .abs(),
    );
    let discrete = server.motor.stance != predicted.motor.stance
        || server.motor.stance_t != predicted.motor.stance_t
        || server.motor.lean != predicted.motor.lean
        || server.motor.flags != predicted.motor.flags
        || server.motor.vault_t != predicted.motor.vault_t
        || server.motor.vault_id != predicted.motor.vault_id
        || server.aim.off_yaw != predicted.aim.off_yaw
        || server.aim.off_pitch != predicted.aim.off_pitch;
    (pos_err, vel_err, angle_err, discrete)
}

/// 3.4: the rollback condition — any error above its limit, or any
/// discrete field difference.
pub fn exceeds(server: &Snapshot, predicted: &Snapshot) -> bool {
    let (pos_err, vel_err, angle_err, discrete) = error(server, predicted);
    pos_err > POS_ERR_M || vel_err > VEL_ERR_M_S || angle_err > ANGLE_ERR_DEG || discrete
}

/// The ring buffer of predicted ticks (3.4: `MAX_ROLLBACK_TICKS`).
pub struct PredictionHistory {
    entries: VecDeque<HistoryEntry>,
    cap: usize,
}

impl Default for PredictionHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl PredictionHistory {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::new(),
            cap: MAX_ROLLBACK_TICKS as usize,
        }
    }

    pub fn push(&mut self, tick: u32, input: PlayerInput, snapshot: Snapshot) {
        if self.entries.len() == self.cap {
            self.entries.pop_front();
        }
        self.entries.push_back(HistoryEntry {
            tick,
            input,
            snapshot,
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The newest entry at or before `tick`, if the history reaches it.
    pub fn at_or_before(&self, tick: u32) -> Option<&HistoryEntry> {
        self.entries
            .iter()
            .rev()
            .find(move |entry| entry.tick <= tick)
    }

    /// The entries after `tick`, oldest first — the inputs to replay.
    pub fn after(&self, tick: u32) -> impl Iterator<Item = &HistoryEntry> {
        self.entries
            .iter()
            .skip_while(move |entry| entry.tick <= tick)
    }
}

/// The visual correction (3.4): position and angle offsets decay with a
/// 50 ms half-life; an error above 1.5 m snaps instead.
#[derive(Debug)]
pub struct VisualCorrection {
    pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    at: Instant,
    snapped: bool,
}

impl Default for VisualCorrection {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            at: Instant::now(),
            snapped: true,
        }
    }
}

impl VisualCorrection {
    /// Record a new error; it replaces the old one.
    pub fn apply(&mut self, pos: [f32; 3], yaw_deg: f32, pitch_deg: f32, now: Instant) {
        self.pos = pos;
        self.yaw_deg = yaw_deg;
        self.pitch_deg = pitch_deg;
        self.at = now;
        self.snapped = pos.iter().map(|p| p.abs()).fold(0.0, f32::max) > SNAP_M;
    }

    /// The offset to apply at `now`: the recorded error, decayed by the
    /// half-life; a snapped error stays whole.
    pub fn offset(&self, now: Instant) -> ([f32; 3], f32, f32) {
        if self.snapped {
            return (self.pos, self.yaw_deg, self.pitch_deg);
        }
        let elapsed = now.saturating_duration_since(self.at).as_secs_f32();
        let k = 0.5f32.powf(elapsed / CORRECTION_HALF_LIFE.as_secs_f32());
        (
            [self.pos[0] * k, self.pos[1] * k, self.pos[2] * k],
            self.yaw_deg * k,
            self.pitch_deg * k,
        )
    }
}

/// The rollback counter (15.1: rollbacks per minute per profile).
#[derive(Debug)]
pub struct RollbackStats {
    count: u32,
    since: Instant,
}

impl Default for RollbackStats {
    fn default() -> Self {
        Self::new()
    }
}

impl RollbackStats {
    pub fn new() -> Self {
        Self {
            count: 0,
            since: Instant::now(),
        }
    }

    pub fn record(&mut self) {
        self.count += 1;
    }

    /// Start a fresh measurement window without discarding prediction history.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    /// Rollbacks per minute of wall time since the first one.
    pub fn per_minute(&self) -> f64 {
        let minutes = self
            .since
            .elapsed()
            .max(Duration::from_millis(1))
            .as_secs_f64()
            / 60.0;
        self.count as f64 / minutes
    }
}

/// The client prediction state (3.4).
#[derive(Resource, Default)]
pub struct PredictionState {
    pub history: PredictionHistory,
    pub correction: VisualCorrection,
    pub stats: RollbackStats,
    /// Newest server checkpoint already reconciled for this prediction.
    pub last_checkpoint: u32,
}

/// 3.10: the network test profiles, built into both Apps through
/// lightyear's link conditioner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetProfile {
    pub name: &'static str,
    /// One-way delay.
    pub one_way: Duration,
    /// Jitter.
    pub jitter: Duration,
    /// Loss probability.
    pub loss: f32,
}

impl NetProfile {
    /// 3.10 table.
    pub const PROFILES: [NetProfile; 4] = [
        NetProfile {
            name: "lan",
            one_way: Duration::from_millis(1),
            jitter: Duration::ZERO,
            loss: 0.0,
        },
        NetProfile {
            name: "good",
            one_way: Duration::from_millis(20),
            jitter: Duration::from_millis(3),
            loss: 0.005,
        },
        NetProfile {
            name: "average",
            one_way: Duration::from_millis(45),
            jitter: Duration::from_millis(10),
            loss: 0.01,
        },
        NetProfile {
            name: "bad",
            one_way: Duration::from_millis(100),
            jitter: Duration::from_millis(25),
            loss: 0.04,
        },
    ];

    pub fn by_name(name: &str) -> Option<NetProfile> {
        NetProfile::PROFILES
            .iter()
            .copied()
            .find(|p| p.name == name)
    }

    /// The lightyear link conditioner for this profile (3.10).
    pub fn conditioner(self) -> RecvLinkConditioner {
        let config = LinkConditionerConfig::default()
            .with_incoming_latency(self.one_way)
            .with_incoming_jitter(self.jitter);
        let config = if self.loss > 0.0 {
            // Burst loss: isolated losses are covered by the input packet
            // redundancy, bursts are what make the server repeat.
            config.with_simple_gilbert_loss(self.loss, 2.0)
        } else {
            config.with_fixed_loss(0.0)
        };
        RecvLinkConditioner::new(config)
    }
}

/// 3.10: the profile resource, set with `--net-sim <profile>`.
#[derive(Resource)]
pub struct NetSim(pub NetProfile);

/// The client side of 3.10: the link conditioner on the client link.
pub struct NetSimPlugin;

impl Plugin for NetSimPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, condition_client_link);
    }
}

/// Put the profile conditioner on the client link until it is set.
fn condition_client_link(
    profile: Res<NetSim>,
    mut links: Query<(Entity, &mut Link), With<Client>>,
    mut commands: Commands,
) {
    for (entity, mut link) in &mut links {
        if link.recv.conditioner.is_some() {
            continue;
        }
        link.recv.conditioner = Some(profile.0.conditioner());
        commands.entity(entity).insert(Conditioned);
    }
}

/// Marker: the client link is conditioned.
#[derive(Component)]
struct Conditioned;

/// 3.4: Lightyear records the predicted state and reconciles confirmed
/// server ticks; the resource bridge below keeps `MatchSim` on the same
/// tick as the native predicted components.
pub struct ClientPredictionPlugin;

impl Plugin for ClientPredictionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PredictionState>()
            .add_systems(
                FixedPreUpdate,
                apply_prediction
                    .after(InputSystems::BufferClientInputs)
                    .before(SimSet)
                    .run_if(is_in_rollback),
            )
            .add_systems(FixedPostUpdate, record_prediction)
            .add_systems(
                FixedPostUpdate,
                sync_prediction.before(PredictionSystems::UpdateHistory),
            )
            .add_observer(rollback_started)
            .add_systems(Update, configure_prediction);
    }
}

/// 3.4: native Lightyear state checks, at most 20 ticks, with the
/// 50 ms visual half-life. Input rollback is disabled: the input snapshot
/// restored by `get_action_state` drives the replayed tick.
fn configure_prediction(mut manager: Option<ResMut<PredictionManager>>) {
    let Some(manager) = manager.as_mut() else {
        return;
    };
    manager.rollback_policy.state = RollbackMode::Check;
    manager.rollback_policy.input = RollbackMode::Disabled;
    manager.rollback_policy.max_rollback_ticks = MAX_ROLLBACK_TICKS as u16;
    manager.correction_policy = CorrectionPolicy::new(0.5, CORRECTION_HALF_LIFE);
}

/// During a native rollback, restore the predicted quantised state that
/// Lightyear has rewound to before running the real `SimPlugin` chain.
fn apply_prediction(
    mut sim: ResMut<MatchSim>,
    timeline: Res<LocalTimeline>,
    predicted: Query<(&state::MotorState, &state::AimState), With<Predicted>>,
) {
    let Some((motor, aim)) = predicted.iter().next() else {
        return;
    };
    sim.tick = timeline.tick().0;
    restore_sim_state(&mut sim, motor, aim);
}

/// Write the post-simulation state back to the predicted components before
/// Lightyear records its predicted history for this tick.
fn sync_prediction(
    mut predicted: Query<(&mut state::MotorState, &mut state::AimState), With<Predicted>>,
    sim: Res<MatchSim>,
) {
    let snapshot = snapshot_of(&sim.player, &sim.aim);
    for (mut motor, mut aim) in &mut predicted {
        *motor = snapshot.motor;
        *aim = snapshot.aim;
    }
}

/// Record the rollback and the error that caused it. `Add<Rollback>` runs
/// before Lightyear rewrites the predicted components, so the current
/// predicted state and the exact confirmed history at the checkpoint are
/// both available.
fn rollback_started(
    _event: On<Add<Rollback>>,
    mut state: ResMut<PredictionState>,
    checkpoints: Res<ReplicationCheckpointMap>,
    predicted: Query<(Entity, &state::MotorState, &state::AimState), With<Predicted>>,
    confirmed_motor: Query<&ConfirmedHistory<state::MotorState>>,
    confirmed_aim: Query<&ConfirmedHistory<state::AimState>>,
) {
    let Some((entity, motor, aim)) = predicted.iter().next() else {
        state.stats.record();
        return;
    };
    let Some(checkpoint) = checkpoints.last_confirmed_checkpoint() else {
        state.stats.record();
        return;
    };
    state.last_checkpoint = checkpoint.tick.0;
    let Some(server_motor) = confirmed_motor
        .get(entity)
        .ok()
        .and_then(|history| history.get_present(Tick(checkpoint.tick.0)))
    else {
        state.stats.record();
        return;
    };
    let Some(server_aim) = confirmed_aim
        .get(entity)
        .ok()
        .and_then(|history| history.get_present(Tick(checkpoint.tick.0)))
    else {
        state.stats.record();
        return;
    };
    let server = Snapshot {
        motor: *server_motor,
        aim: *server_aim,
    };
    let predicted_snapshot = Snapshot {
        motor: *motor,
        aim: *aim,
    };
    state.stats.record();
    let (sp, pp) = (pos_m(server.motor.pos), pos_m(predicted_snapshot.motor.pos));
    let offset = [pp[0] - sp[0], pp[1] - sp[1], pp[2] - sp[2]];
    let yaw = angle_diff_deg(
        quant::dequantise_angle_deg(predicted_snapshot.aim.view_yaw),
        quant::dequantise_angle_deg(server.aim.view_yaw),
    );
    let pitch = angle_diff_deg(
        quant::dequantise_signed_angle_deg(predicted_snapshot.aim.view_pitch),
        quant::dequantise_signed_angle_deg(server.aim.view_pitch),
    );
    state.correction.apply(offset, yaw, pitch, Instant::now());
}

/// Record the predicted tick: the input and the quantised state.
fn record_prediction(
    active: Res<ActiveInput>,
    timeline: Res<LocalTimeline>,
    mut state: ResMut<PredictionState>,
    sim: Res<MatchSim>,
) {
    let tick = timeline.tick().0;
    let snapshot = snapshot_of(&sim.player, &sim.aim);
    state.history.push(tick, active.0, snapshot);
}

/// Restore the quantised fields of `MatchSim` from a predicted component.
fn restore_sim_state(sim: &mut MatchSim, motor: &state::MotorState, aim: &state::AimState) {
    sim.player.pos = pos_m(motor.pos);
    sim.player.vel = vel_m(motor.vel);
    sim.player.quantised_pos = motor.pos;
    sim.player.quantised_vel = motor.vel;
    sim.player.stance_t = f32::from(motor.stance_t) / 255.0;
    sim.player.lean = f32::from(motor.lean) / 127.0;
    sim.player.grounded = motor.flags & 1 != 0;
    sim.player.sprinting = motor.flags & 2 != 0;
    sim.player.vaulting = motor.flags & 4 != 0;
    sim.player.vault_t = f32::from(motor.vault_t) / 255.0;
    sim.player.vault_path = None;
    sim.aim.view_yaw_deg = quant::dequantise_angle_deg(aim.view_yaw);
    sim.aim.view_pitch_deg = quant::dequantise_signed_angle_deg(aim.view_pitch);
    sim.aim.off_yaw_deg = quant::dequantise_signed_angle_deg(aim.off_yaw);
    sim.aim.off_pitch_deg = quant::dequantise_signed_angle_deg(aim.off_pitch);
}

/// 3.3/3.4: the server replicates the quantised state of every connected
/// body every tick.
pub struct ServerStatePlugin;

impl Plugin for ServerStatePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_body)
            .add_systems(FixedPostUpdate, sync_bodies);
    }
}

/// One replicated body per connected client (3.3).
fn spawn_body(
    _trigger: On<Add<RemoteId>>,
    remote: Query<&RemoteId>,
    sim: Res<MatchSim>,
    mut commands: Commands,
) {
    let Some(remote) = remote.iter().next() else {
        return;
    };
    let snapshot = snapshot_of(&sim.player, &sim.aim);
    commands.spawn((
        lightyear::prelude::Replicate::default(),
        PredictionTarget::to_clients(NetworkTarget::Single(remote.0)),
        snapshot.motor,
        snapshot.aim,
    ));
}

/// Write the quantised simulation state into the replicated components.
fn sync_bodies(
    mut bodies: Query<(&mut state::MotorState, &mut state::AimState)>,
    sim: Res<MatchSim>,
) {
    let snapshot = snapshot_of(&sim.player, &sim.aim);
    for (mut motor, mut aim) in &mut bodies {
        *motor = snapshot.motor;
        *aim = snapshot.aim;
    }
}
