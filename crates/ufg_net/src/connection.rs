//! SPEC.md 3.7 — the connection sequence: the join request and its checks,
//! the welcome and the rejects, the timeouts of every step, the name rules
//! and the slot assignment. The server side is [`ServerPlugin`], the client
//! side is [`ClientPlugin`].
#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use arrayvec::ArrayString;
use bevy::app::{Plugin, Update};
use bevy::ecs::observer::On;
use bevy::prelude::*;
use lightyear::prelude::client::Connected;
use lightyear::prelude::input::InputBuffer;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::{MessageReceiver, MessageSender, RemoteId};

use crate::channels::Control;
use crate::messages::{JoinRequest, MapReady, Rejected, Welcome};
use ufg_core::input::PlayerInput;
use ufg_core::state::RosterEntry;
use ufg_modes::ModeId;

/// The lightyear input buffer of the native [`PlayerInput`] (3.2).
type PlayerInputBuffer = InputBuffer<ActionState<PlayerInput>, PlayerInput>;

// SPEC.md 3.7: every step of the connection sequence has a deadline.
/// Step 2: the netcode handshake must complete within 5 s (3.7).
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Step 4: the server waits 5 s after connect for the join exchange
/// (3.7), then disconnects.
pub const JOIN_TIMEOUT: Duration = Duration::from_secs(5);
/// Step 5: the client loads the map within 60 s and sends `MapReady`
/// (3.7), then the server disconnects.
pub const MAP_READY_TIMEOUT: Duration = Duration::from_secs(60);
/// Connection loss: a client that receives nothing for 3 s shows
/// "Connection problem" (3.7).
pub const CLIENT_PROBLEM: Duration = Duration::from_secs(3);
/// Connection loss: after 10 s without anything the client returns to the
/// menu (3.7).
pub const CLIENT_MENU: Duration = Duration::from_secs(10);
/// Connection loss: the server drops a client after 10 s of silence and
/// gives the slot to a bot in the same tick (3.7).
pub const SERVER_SILENCE: Duration = Duration::from_secs(10);
/// Names are 1–24 bytes UTF-8 (3.7).
pub const NAME_MAX: usize = 24;
/// 16 slots per server in PvP (3.3, 00-product).
pub const SLOTS: usize = 16;

/// The blake3 hash of the cooked `map.bin` bytes (3.7 step 4: the data hash).
pub fn map_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// The blake3 hash of a password (3.6, 3.7).
pub fn password_hash(password: &str) -> [u8; 32] {
    *blake3::hash(password.as_bytes()).as_bytes()
}

/// SPEC.md 3.7: a name is trimmed, 1–24 bytes UTF-8 and free of control
/// characters; anything else is [`Rejected::BadName`].
pub fn check_name(raw: &str) -> Result<String, Rejected> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > NAME_MAX || trimmed.chars().any(|c| c.is_control()) {
        return Err(Rejected::BadName);
    }
    Ok(trimmed.to_owned())
}

/// SPEC.md 3.7: a duplicate name gets " (2)", " (3)", … until it is free;
/// the result fits [`NAME_MAX`] bytes.
pub fn unique_name(name: &str, roster: &[RosterEntry]) -> String {
    let taken = |candidate: &str| {
        roster
            .iter()
            .any(|e| e.used && e.name.as_str() == candidate)
    };
    if !taken(name) {
        return name.to_owned();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{name} ({suffix})");
        if !taken(&candidate) {
            return fit_name(&candidate);
        }
        suffix += 1;
    }
}

/// Cuts a name to [`NAME_MAX`] bytes at a character boundary.
fn fit_name(name: &str) -> String {
    if name.len() <= NAME_MAX {
        return name.to_owned();
    }
    let mut end = NAME_MAX;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_owned()
}

/// SPEC.md 3.7 step 4: the lowest free slot; when none is free the
/// lowest-scoring bot is replaced; when every slot is a human the join is
/// [`Rejected::Full`].
pub fn assign_slot(roster: &mut [RosterEntry]) -> Option<usize> {
    if let Some(slot) = roster.iter().position(|e| !e.used) {
        return Some(slot);
    }
    roster
        .iter()
        .enumerate()
        .filter(|(_, e)| e.is_bot)
        .min_by_key(|(_, e)| e.score)
        .map(|(slot, _)| slot)
}

/// SPEC.md 3.7: when the server drops a client, the slot goes to a bot in
/// the same tick; the bot inherits team, score and position — the entry
/// keeps them and only turns into a bot.
pub fn hand_off(roster: &mut [RosterEntry], slot: usize) {
    if let Some(entry) = roster.get_mut(slot) {
        entry.is_bot = true;
    }
}

/// An empty roster entry (3.3).
fn empty_entry() -> RosterEntry {
    RosterEntry {
        used: false,
        name: ArrayString::new(),
        team: 255,
        is_bot: false,
        kills: 0,
        deaths: 0,
        score: 0,
        ping_ms: 0,
    }
}

/// The 16 roster slots (3.3, 3.7), seeded from [`JoinSettings::seed`].
#[derive(Resource, Debug, Default)]
pub struct Roster(pub Vec<RosterEntry>);

impl Roster {
    /// Builds the roster from the seed, padded to [`SLOTS`] free entries.
    pub fn from_seed(seed: &[RosterEntry]) -> Self {
        let mut entries = seed.to_vec();
        entries.resize(SLOTS, empty_entry());
        Self(entries)
    }
}

/// SPEC.md 3.7 step 4: the server settings of the join exchange. The data
/// hash is computed from the cooked `map.bin` when `None`.
#[derive(Resource, Debug, Clone, Default)]
pub struct JoinSettings {
    /// The server password; `None` = no password.
    pub password: Option<String>,
    /// Banned names (3.7; 14.2 bans by address, the server does not see
    /// the address, so the list holds names).
    pub bans: Vec<String>,
    /// The expected data hash; `None` computes it from `map.bin`.
    pub data_hash: Option<[u8; 32]>,
    /// The roster the match starts with (bots, 3.3).
    pub seed: Vec<RosterEntry>,
}

/// The effective data hash of the running server (3.7 step 4).
#[derive(Resource, Debug, Clone, Copy)]
pub struct DataHash(pub [u8; 32]);

/// What the welcome announces (3.6, 3.7).
#[derive(Resource, Debug, Clone)]
pub struct HostInfo {
    /// The map id.
    pub map: String,
    /// The mode id.
    pub mode: ModeId,
    /// The server name.
    pub server_name: String,
    /// The tick rate in Hz (1.6).
    pub tick_rate: u8,
}

/// Counts the clients the server dropped (3.7 timeouts and silence).
#[derive(Resource, Debug, Clone)]
pub struct DropCounter(pub Arc<AtomicUsize>);

impl Default for DropCounter {
    fn default() -> Self {
        Self(Arc::new(AtomicUsize::new(0)))
    }
}

/// The client settings of the join request (3.6, 3.7).
#[derive(Resource, Debug, Clone)]
pub struct ClientJoin {
    /// The name the client asks for.
    pub name: String,
    /// The password, `None` = none.
    pub password: Option<String>,
    /// The data hash the client sends (3.7 step 3).
    pub data_hash: [u8; 32],
    /// The preferred team (3.6): A 0, B 1, spectator 255 (1.12).
    pub team: u8,
}

impl Default for ClientJoin {
    fn default() -> Self {
        Self {
            name: "Player".to_owned(),
            password: None,
            data_hash: [0; 32],
            team: 0,
        }
    }
}

/// The join state of the client (3.7): where the sequence stands.
#[derive(Resource, Debug, PartialEq, Default, Clone)]
pub enum JoinState {
    /// No request sent yet.
    #[default]
    Idle,
    /// The request was sent; waiting for the reply.
    Sent,
    /// [`Welcome`] received; the client loads the map.
    Accepted,
    /// [`Rejected`] received.
    Rejected(Rejected),
    /// The handshake did not complete within [`HANDSHAKE_TIMEOUT`].
    HandshakeTimeout,
    /// Nothing received for [`CLIENT_MENU`]; the client returns to the menu.
    Lost,
}

/// The error text of a failed join (3.7, 1.8: the menu shows it).
#[derive(Resource, Debug, Default, Clone)]
pub struct JoinError(pub Option<String>);

/// SPEC.md 3.7: set once the client receives nothing for
/// [`CLIENT_PROBLEM`]; the menu shows "Connection problem".
#[derive(Resource, Debug, Default)]
pub struct ConnectionProblem(pub bool);

/// The slot the server assigned (3.7 step 4).
#[derive(Resource, Debug, Default)]
pub struct MySlot(pub Option<u8>);

/// When the last thing arrived (game time, seconds).
#[derive(Component, Debug)]
pub struct LastActivity {
    pub at: f64,
    /// The last remote input tick seen (server side, 3.2).
    pub seen_tick: Option<u32>,
}

/// The server entity waits for the join exchange (3.7 step 4).
#[derive(Component)]
pub struct WaitingJoin {
    pub at: f64,
}

/// The server accepted the client (3.7 step 4–5).
#[derive(Component)]
pub struct Joined {
    pub at: f64,
    /// The assigned slot (3.7 step 4).
    pub slot: u8,
}

/// The client sent [`MapReady`] (3.7 step 5).
#[derive(Component)]
pub struct Ready;

/// Marks the client that sent its join request.
#[derive(Component)]
pub struct JoinSent;

/// Marks the client that sent [`MapReady`].
#[derive(Component)]
pub struct MapReadySent;

/// The connection started (3.7 step 1–2).
#[derive(Component)]
pub struct LinkStart {
    pub at: f64,
}

/// The entity is despawned next frame, after the reply flushed (3.7).
#[derive(Component)]
pub struct PendingDrop {
    pub at: f64,
}

/// The server side of 3.7: the join checks, the slot assignment, the
/// timeouts and the silence drop.
/// The server plugin (3.7).
pub struct ServerPlugin;

impl Plugin for ServerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DropCounter>();
        app.add_observer(on_client_connected);
        app.add_systems(Update, track_activity);
        app.add_systems(Update, sys_join_check);
        app.add_systems(Update, sys_join_reply);
        app.add_systems(Update, sys_join_timeout);
        app.add_systems(Update, sys_map_ready);
        app.add_systems(Update, sys_map_ready_timeout);
        app.add_systems(Update, sys_silence);
        app.add_systems(Update, sys_pending_drop);
    }
}

/// 3.7: a new client entity starts waiting for the join request.
fn on_client_connected(trigger: On<Add<RemoteId>>, time: Res<Time>, mut commands: Commands) {
    let now = time.elapsed_secs_f64();
    commands.entity(trigger.entity).insert((
        WaitingJoin { at: now },
        LastActivity {
            at: now,
            seen_tick: None,
        },
    ));
}

/// The client sends input every tick (3.2); a change of `last_remote_tick`
/// is activity (3.7: the server drops clients after [`SERVER_SILENCE`]).
fn track_activity(
    time: Res<Time>,
    mut clients: Query<(Entity, &PlayerInputBuffer, &mut LastActivity)>,
) {
    let now = time.elapsed_secs_f64();
    for (_, buffer, mut activity) in clients.iter_mut() {
        let tick = buffer.last_remote_tick.map(|t| t.0);
        if tick != activity.seen_tick {
            activity.seen_tick = tick;
            activity.at = now;
        }
    }
}

/// 3.7 step 4: check ban, password, data hash and name in that order, assign
/// the slot, reply [`Welcome`] or [`Rejected`] and disconnect.
/// The verdict of [`sys_join`] on one client, sent to it the next frame.
#[derive(Component)]
enum JoinVerdict {
    Accepted { slot: u8 },
    Rejected(Rejected),
}

/// 3.7 step 4: check every join request (ban, password, data hash, name),
/// assign the lowest free slot, reply with [`Welcome`] or [`Rejected`].
fn sys_join_check(
    time: Res<Time>,
    mut joins: Query<(Entity, &mut MessageReceiver<JoinRequest>, &mut LastActivity)>,
    mut roster: ResMut<Roster>,
    settings: Res<JoinSettings>,
    hash: Res<DataHash>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut receiver, mut activity) in joins.iter_mut() {
        for request in receiver.receive() {
            activity.at = now;
            match validate(&request, &settings, hash.0) {
                Ok(name) => {
                    let Some(slot) = assign_slot(&mut roster.0) else {
                        commands
                            .entity(entity)
                            .insert(JoinVerdict::Rejected(Rejected::Full));
                        commands.entity(entity).insert(PendingDrop { at: now });
                        continue;
                    };
                    let name = unique_name(&name, &roster.0);
                    roster.0[slot] = RosterEntry {
                        used: true,
                        name: roster_name(&name),
                        team: request.team,
                        is_bot: false,
                        kills: 0,
                        deaths: 0,
                        score: 0,
                        ping_ms: 0,
                    };
                    commands.entity(entity).remove::<WaitingJoin>();
                    commands
                        .entity(entity)
                        .insert(JoinVerdict::Accepted { slot: slot as u8 });
                }
                Err(rejection) => {
                    commands
                        .entity(entity)
                        .insert(JoinVerdict::Rejected(rejection));
                    commands.entity(entity).insert(PendingDrop { at: now });
                }
            }
        }
    }
}

/// 3.7 step 4: send the [`Welcome`] or [`Rejected`] of the previous frame.
fn sys_join_reply(
    time: Res<Time>,
    mut accepts: Query<(Entity, &JoinVerdict, &mut MessageSender<Welcome>)>,
    mut rejects: Query<(Entity, &JoinVerdict, &mut MessageSender<Rejected>)>,
    host: Res<HostInfo>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, verdict, mut welcome) in accepts.iter_mut() {
        let JoinVerdict::Accepted { slot } = *verdict else {
            continue;
        };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().min(u64::MAX as u128) as u64)
            .unwrap_or(0);
        welcome.send::<Control>(Welcome {
            slot,
            match_seed: seed,
            map: host.map.clone(),
            mode: host.mode,
            tick_rate: host.tick_rate,
            server_name: host.server_name.clone(),
        });
        commands.entity(entity).insert(Joined { at: now, slot });
        commands.entity(entity).remove::<JoinVerdict>();
    }
    for (entity, verdict, mut rejected) in rejects.iter_mut() {
        let JoinVerdict::Rejected(rejection) = *verdict else {
            continue;
        };
        rejected.send::<Control>(rejection);
        commands.entity(entity).remove::<JoinVerdict>();
    }
}

/// The checks of 3.7 step 4, in order: ban, password, data hash, name.
fn validate(
    request: &JoinRequest,
    settings: &JoinSettings,
    hash: [u8; 32],
) -> Result<String, Rejected> {
    let trimmed = request.name.trim();
    if settings.bans.iter().any(|banned| banned == trimmed) {
        return Err(Rejected::Banned);
    }
    let expected = settings.password.as_deref().map(password_hash);
    match (expected, request.password_hash) {
        (None, None) => {}
        (Some(want), Some(got)) if want == got => {}
        _ => return Err(Rejected::WrongPassword),
    }
    if request.data_hash != hash {
        return Err(Rejected::DataMismatch);
    }
    check_name(&request.name)
}

/// The roster name of a join (3.7): fits [`NAME_MAX`] bytes.
fn roster_name(name: &str) -> ArrayString<24> {
    match ArrayString::try_from(name) {
        Ok(array) => array,
        Err(_) => ArrayString::new(),
    }
}

/// 3.7 step 4: 5 s after connect, then disconnect.
fn sys_join_timeout(
    time: Res<Time>,
    waiting: Query<(Entity, &WaitingJoin), Without<PendingDrop>>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, waiting_join) in waiting.iter() {
        if now - waiting_join.at > JOIN_TIMEOUT.as_secs_f64() {
            commands.entity(entity).insert(PendingDrop { at: now });
        }
    }
}

/// 3.7 step 5: the client sends [`MapReady`] once it loaded the map.
fn sys_map_ready(
    mut ready: Query<(Entity, &mut MessageReceiver<MapReady>, &mut LastActivity), Without<Ready>>,
    time: Res<Time>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut receiver, mut activity) in ready.iter_mut() {
        if receiver.receive().next().is_none() {
            continue;
        }
        activity.at = now;
        commands.entity(entity).insert(Ready);
    }
}

/// 3.7 step 5: 60 s after the welcome, then disconnect.
fn sys_map_ready_timeout(
    time: Res<Time>,
    clients: Query<(Entity, &Joined, Option<&Ready>, Option<&PendingDrop>)>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, joined, ready, pending) in clients.iter() {
        if ready.is_some() || pending.is_some() {
            continue;
        }
        if now - joined.at > MAP_READY_TIMEOUT.as_secs_f64() {
            commands.entity(entity).insert(PendingDrop { at: now });
        }
    }
}

/// 3.7: the server drops a client after [`SERVER_SILENCE`] and gives the
/// slot to a bot in the same tick.
fn sys_silence(
    time: Res<Time>,
    mut clients: Query<(Entity, &LastActivity, Option<&Joined>), Without<PendingDrop>>,
    mut roster: ResMut<Roster>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, activity, joined) in clients.iter_mut() {
        if now - activity.at > SERVER_SILENCE.as_secs_f64() {
            if let Some(joined) = joined {
                hand_off(&mut roster.0, usize::from(joined.slot));
            }
            commands.entity(entity).insert(PendingDrop { at: now });
        }
    }
}

/// Despawns the dropped clients one frame later, so the buffered
/// [`Rejected`] of this frame flushes first (3.7).
fn sys_pending_drop(
    time: Res<Time>,
    drops: Query<(Entity, &PendingDrop)>,
    mut commands: Commands,
    counter: ResMut<DropCounter>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, pending) in drops.iter() {
        if now - pending.at >= 0.05 {
            commands.entity(entity).despawn();
            counter.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The client side of 3.7: send the join request, follow the reply, send
/// [`MapReady`] and track the silence timers.
pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<JoinState>()
            .init_resource::<JoinError>()
            .init_resource::<ConnectionProblem>()
            .init_resource::<MySlot>()
            .init_resource::<ClientJoin>();
        app.add_observer(on_client_spawned);
        app.add_observer(on_client_link_up);
        app.add_systems(
            Update,
            (
                sys_send_join,
                sys_handshake_timeout,
                sys_recv_welcome,
                sys_recv_rejected,
                sys_send_map_ready.run_if(join_accepted),
                sys_client_silence,
            ),
        );
    }
}

/// 3.7 step 1: the connection request starts the clock.
fn on_client_spawned(
    trigger: On<Add<lightyear::prelude::client::Client>>,
    time: Res<Time>,
    mut commands: Commands,
) {
    commands.entity(trigger.entity).insert(LinkStart {
        at: time.elapsed_secs_f64(),
    });
}

/// 3.7: the handshake is up; the silence clock starts.
fn on_client_link_up(trigger: On<Add<Connected>>, time: Res<Time>, mut commands: Commands) {
    commands.entity(trigger.entity).insert(LastActivity {
        at: time.elapsed_secs_f64(),
        seen_tick: None,
    });
}

fn join_accepted(state: Res<JoinState>) -> bool {
    *state == JoinState::Accepted
}

/// 3.7 step 3: send the [`JoinRequest`] once.
fn sys_send_join(
    time: Res<Time>,
    join: Res<ClientJoin>,
    mut clients: Query<
        (Entity, &mut MessageSender<JoinRequest>, &mut LastActivity),
        Without<JoinSent>,
    >,
    mut state: ResMut<JoinState>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut sender, mut activity) in clients.iter_mut() {
        sender.send::<Control>(JoinRequest {
            name: join.name.clone(),
            password_hash: join.password.as_deref().map(password_hash),
            data_hash: join.data_hash,
            team: join.team,
        });
        *state = JoinState::Sent;
        activity.at = now;
        commands.entity(entity).insert(JoinSent);
    }
}

/// 3.7 step 2: the handshake must complete within [`HANDSHAKE_TIMEOUT`].
fn sys_handshake_timeout(
    time: Res<Time>,
    clients: Query<(Entity, &LinkStart, Option<&Connected>)>,
    mut state: ResMut<JoinState>,
    mut error: ResMut<JoinError>,
) {
    let now = time.elapsed_secs_f64();
    for (_, link, connected) in clients.iter() {
        if connected.is_some() {
            continue;
        }
        if matches!(state.as_ref(), JoinState::Idle | JoinState::Sent)
            && now - link.at > HANDSHAKE_TIMEOUT.as_secs_f64()
        {
            *state = JoinState::HandshakeTimeout;
            error.0 = Some("connection problem: the server did not answer".to_owned());
        }
    }
}

/// 3.7 step 4: the [`Welcome`] carries the slot (3.6).
fn sys_recv_welcome(
    time: Res<Time>,
    mut welcomes: Query<(Entity, &mut MessageReceiver<Welcome>, &mut LastActivity)>,
    mut state: ResMut<JoinState>,
    mut slot: ResMut<MySlot>,
) {
    let now = time.elapsed_secs_f64();
    for (_, mut receiver, mut activity) in welcomes.iter_mut() {
        for welcome in receiver.receive() {
            activity.at = now;
            *state = JoinState::Accepted;
            slot.0 = Some(welcome.slot);
        }
    }
}

/// 3.7 step 4: the [`Rejected`] ends the join with its reason.
fn sys_recv_rejected(
    time: Res<Time>,
    mut rejects: Query<(Entity, &mut MessageReceiver<Rejected>, &mut LastActivity)>,
    mut state: ResMut<JoinState>,
    mut error: ResMut<JoinError>,
) {
    let now = time.elapsed_secs_f64();
    for (_, mut receiver, mut activity) in rejects.iter_mut() {
        for rejection in receiver.receive() {
            activity.at = now;
            error.0 = Some(reject_text(rejection).to_owned());
            *state = JoinState::Rejected(rejection);
        }
    }
}

/// The text of a reject (3.7, 1.8: the menu shows the error text).
pub fn reject_text(rejection: Rejected) -> &'static str {
    match rejection {
        Rejected::WrongPassword => "wrong password",
        Rejected::Full => "the server is full",
        Rejected::Banned => "banned",
        Rejected::DataMismatch => "different map data",
        Rejected::BadName => "bad name",
    }
}

/// 3.7 step 5: [`MapReady`] once the welcome arrived.
fn sys_send_map_ready(
    mut senders: Query<(Entity, &mut MessageSender<MapReady>), Without<MapReadySent>>,
    mut commands: Commands,
) {
    for (entity, mut sender) in senders.iter_mut() {
        sender.send::<Control>(MapReady);
        commands.entity(entity).insert(MapReadySent);
    }
}

/// 3.7: nothing received for [`CLIENT_PROBLEM`] shows "Connection problem";
/// after [`CLIENT_MENU`] the client returns to the menu.
fn sys_client_silence(
    time: Res<Time>,
    clients: Query<(Entity, &LastActivity, &Connected)>,
    mut problem: ResMut<ConnectionProblem>,
    mut state: ResMut<JoinState>,
    mut error: ResMut<JoinError>,
) {
    let now = time.elapsed_secs_f64();
    for (_, activity, _) in clients.iter() {
        let silent = now - activity.at;
        if !matches!(state.as_ref(), JoinState::Sent | JoinState::Accepted) {
            continue;
        }
        if silent > CLIENT_PROBLEM.as_secs_f64() && !problem.0 {
            problem.0 = true;
        }
        if silent > CLIENT_MENU.as_secs_f64() {
            *state = JoinState::Lost;
            error.0 = Some("connection problem: nothing received".to_owned());
        }
    }
}
