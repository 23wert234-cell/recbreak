//! SPEC.md 1.5–1.7: the server App. `build_app(ServerConfig)` builds the
//! headless server: the fixed timestep at `TICK_HZ` (1.6), the simulation
//! sets in `SimRole::Server` (1.7), the loop with a 4 ms wait (1.5), the
//! catch-up cap of 8 ticks per frame (1.6) and the shutdown flag (1.5).
#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use bevy::app::{
    App, AppExit, FixedMain, RunFixedMainLoop, RunFixedMainLoopSystems, ScheduleRunnerPlugin,
};
use bevy::ecs::lifecycle::Add;
use bevy::ecs::message::MessageWriter;
use bevy::ecs::observer::On;
use bevy::ecs::schedule::{IntoScheduleConfigs, ScheduleCleanupPolicy};
use bevy::prelude::{
    Commands, Entity, FixedPreUpdate, Local, MinimalPlugins, PluginGroup, Query, Res, ResMut,
    Resource, Time, Update, Without, World,
};
use bevy::state::app::StatesPlugin;
use bevy::time::{Fixed, Virtual};
use lightyear::link::prelude::Endpoint;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::LocalAddr;
use lightyear::prelude::ReplicationSender;
use lightyear::prelude::endpoint::UdpEndpoint;
use lightyear::prelude::input::InputBuffer;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::input::server::InputSystems;
use lightyear::prelude::server::{NetcodeConfig, Server, ServerPlugins, Start};
use lightyear::prelude::{Connected, LocalTimeline, NetworkingMetadata, RemoteId};
use lightyear_core::tick::TickDuration;
use ufg_core::input::PlayerInput;
use ufg_core::tick::TICK_HZ;
use ufg_map::mapbin;
use ufg_modes::ModeId;
use ufg_net::connection::{DataHash, HostInfo, JoinSettings, Roster, ServerPlugin};
use ufg_sim::plugin::{MatchSim, PlayerInputMessage, SimPlugin, SimRole, SimSet};

/// lightyear input buffer for the native `PlayerInput` state (spec 3.2).
type PlayerInputBuffer = InputBuffer<ActionState<PlayerInput>, PlayerInput>;

/// SPEC.md 1.5: where the server binds and which map it runs. Offline play
/// binds `127.0.0.1:0`, hosting binds `0.0.0.0:27500`.
#[derive(Resource, Debug, Clone)]
pub struct ServerConfig {
    /// The UDP address the server binds (1.5).
    pub bind: SocketAddr,
    /// The map id of the match (1.13).
    pub map: String,
    /// The mode id of the match (1.10.4 table); the [`Welcome`] announces
    /// it (3.7).
    pub mode: ModeId,
    /// The cooked directory the server reads (1.15). `None` uses the
    /// default lookup: `UFG_COOKED`, next to the executable, `./cooked`.
    pub dir: Option<PathBuf>,
    /// The connection settings of the join exchange (3.7).
    pub join: JoinSettings,
    /// The 3.10 network profile: the link conditioner of the server's
    /// incoming links. `None` conditions nothing.
    pub net: Option<ufg_net::prediction::NetProfile>,
}

/// A cooked file is missing or unreadable, or the match cannot start.
#[derive(thiserror::Error, Debug)]
#[error("{0}")]
pub struct ServerError(pub String);

/// SPEC.md 1.5: the shared state with the embedded-server thread. The flag
/// is set from outside; the server App exits on the next frame.
#[derive(Resource, Clone)]
pub struct Shutdown(pub Arc<AtomicBool>);

/// SPEC.md 1.6: at most 8 ticks run per frame; the remaining accumulated
/// time is dropped and logged.
const MAX_CATCH_UP: u32 = 8;

/// Build the server App (1.5–1.7). Fails when the cooked files are missing
/// or the map has no spawn.
pub fn build_app(config: ServerConfig) -> Result<App, ServerError> {
    let dir = match config.dir.clone() {
        Some(dir) => Some(dir),
        None => ufg_core::dirs::cooked_dir(),
    }
    .ok_or_else(|| {
        ServerError("no cooked directory found; run `cargo run -p ufg-cook -- map`".into())
    })?;
    let (map, map_bytes) = load_map(&config.map, &dir)?;
    let data = ufg_core::data::load_all().map_err(|e| ServerError(format!("data: {e}")))?;
    let cfg = data.player.clone();
    let inv = ufg_sim::inventory::inventory_at_spawn(&ufg_sim::inventory::default_loadout(), &data)
        .map_err(|e| ServerError(format!("inventory: {e}")))?;
    let (start_pos, start_yaw) = match map.spawns.first() {
        Some(point) => (point.pos, point.yaw_deg),
        None => {
            return Err(ServerError(format!("map {}: no spawn points", config.map)));
        }
    };
    // 1.5: the server has no dummy; slot 1 is a bot (M2).
    let sim = MatchSim::new(map, cfg, start_pos, start_yaw, None, data, inv);

    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))));
    app.insert_resource(config.clone());
    app.insert_resource(sim);
    // 3.7: the join exchange — the roster, the settings and the data hash
    // of the cooked `map.bin` (computed when the settings leave it open).
    app.insert_resource(config.join.clone());
    app.insert_resource(Roster::from_seed(&config.join.seed));
    let data_hash = config
        .join
        .data_hash
        .unwrap_or_else(|| ufg_net::connection::map_hash(&map_bytes));
    app.insert_resource(DataHash(data_hash));
    // 1.6: the fixed timestep is 15.625 ms in both Apps.
    app.insert_resource(Time::<Fixed>::from_hz(TICK_HZ as f64));
    app.add_plugins(SimPlugin {
        role: SimRole::Server,
    });
    // NET-01: the protocol registration (messages, channels, components).
    // lightyear's input systems read TickDuration; the client/server plugins
    // normally insert it, so the standalone server inserts it here.
    app.insert_resource(TickDuration(Duration::from_secs_f64(1.0 / TICK_HZ as f64)));
    app.insert_resource(LocalTimeline::default());
    app.insert_resource(NetworkingMetadata::default());
    ufg_net::protocol::register_protocol(&mut app);
    // 1.6: the catch-up cap replaces the uncapped Bevy loop.
    let _ = app.remove_systems_in_set(
        RunFixedMainLoop,
        RunFixedMainLoopSystems::FixedMainLoop,
        ScheduleCleanupPolicy::RemoveSystemsOnly,
    );
    app.add_systems(
        RunFixedMainLoop,
        capped_fixed_main.in_set(RunFixedMainLoopSystems::FixedMainLoop),
    );
    // 1.5: the shutdown flag.
    app.insert_resource(Shutdown(Arc::new(AtomicBool::new(false))));
    app.add_systems(bevy::app::Update, check_shutdown);
    Ok(app)
}

/// Read the cooked `map.bin` of one map (1.15). Returns the decoded map and
/// its bytes, so the server can hash them (3.7 step 4).
fn load_map(map_id: &str, dir: &Path) -> Result<(mapbin::MapBin, Vec<u8>), ServerError> {
    let hint = format!("cargo run -p ufg-cook -- map --id {map_id}");
    let path = dir.join("maps").join(map_id).join("map.bin");
    let bytes = std::fs::read(&path)
        .map_err(|e| ServerError(format!("{}: {e}; run `{hint}`", path.display())))?;
    let map =
        mapbin::decode(&bytes).map_err(|e| ServerError(format!("{}: {e}", path.display())))?;
    Ok((map, bytes))
}

/// 1.6: the fixed loop runs at most [`MAX_CATCH_UP`] ticks per frame; the
/// remaining accumulated time is dropped and logged.
fn capped_fixed_main(world: &mut World) {
    let delta = world.resource::<Time<Virtual>>().delta();
    world
        .resource_mut::<Time<Fixed>>()
        .accumulate_overstep(delta);
    let timestep = world.resource::<Time<Fixed>>().timestep();
    let mut ran = 0u32;
    let _ = world.try_schedule_scope(FixedMain, |world, schedule| {
        while ran < MAX_CATCH_UP && world.resource::<Time<Fixed>>().overstep() >= timestep {
            world
                .resource_mut::<Time<Fixed>>()
                .discard_overstep(timestep);
            schedule.run(world);
            ran += 1;
        }
    });
    let leftover = world.resource::<Time<Fixed>>().overstep();
    if leftover >= timestep {
        let dropped = leftover.as_secs_f64() / timestep.as_secs_f64();
        world
            .resource_mut::<Time<Fixed>>()
            .discard_overstep(leftover);
        tracing::warn!(
            "{dropped:.1} ticks of catch-up dropped; at most {MAX_CATCH_UP} per frame (1.6)"
        );
    }
}

/// 1.5: the App exits on the next frame once the flag is set.
fn check_shutdown(flag: Res<Shutdown>, mut exits: MessageWriter<AppExit>) {
    if flag.0.load(Ordering::Relaxed) {
        exits.write(AppExit::Success);
    }
}

/// 1.5: the embedded server runs on its own thread. `spawn` starts it and
/// returns the shared [`Shutdown`] flag; `port_tx` receives the bound port
/// once ([`Ok`]) or the first startup error ([`Err`]).
pub fn spawn(config: ServerConfig, port_tx: SyncSender<Result<u16, ServerError>>) -> Shutdown {
    spawn_inner(config, port_tx, None)
}

/// [`spawn`] with a shared drop counter (3.7 timeouts and silence): every
/// client the server drops increments the counter.
pub fn spawn_counted(
    config: ServerConfig,
    port_tx: SyncSender<Result<u16, ServerError>>,
    counter: Arc<AtomicUsize>,
) -> Shutdown {
    spawn_inner(config, port_tx, Some(counter))
}

fn spawn_inner(
    config: ServerConfig,
    port_tx: SyncSender<Result<u16, ServerError>>,
    drops: Option<Arc<AtomicUsize>>,
) -> Shutdown {
    let shutdown = Shutdown(Arc::new(AtomicBool::new(false)));
    let thread_shutdown = shutdown.clone();
    let thread_tx = port_tx.clone();
    let thread_drops = drops.clone();
    let spawned = std::thread::Builder::new()
        .name("ufg-server".to_owned())
        .spawn(move || run(config, thread_tx, thread_shutdown, thread_drops));
    if let Err(e) = spawned {
        let _ = port_tx.send(Err(ServerError(format!("server thread: {e}"))));
    }
    shutdown
}

/// Build the server App, add the network plugins, spawn and start the
/// server entity, then run. The bound port is reported once through
/// `port_tx`.
fn run(
    config: ServerConfig,
    port_tx: SyncSender<Result<u16, ServerError>>,
    shutdown: Shutdown,
    drops: Option<Arc<AtomicUsize>>,
) {
    let bind = config.bind;
    let net = config.net;
    let host = HostInfo {
        map: config.map.clone(),
        mode: config.mode,
        server_name: "ufg".to_owned(),
        tick_rate: u8::try_from(TICK_HZ).unwrap_or(64),
    };
    let mut app = match build_app(config) {
        Ok(app) => app,
        Err(e) => {
            let _ = port_tx.send(Err(e));
            return;
        }
    };
    app.insert_resource(shutdown);
    app.insert_resource(PortTx(port_tx));
    // The network plugins init `ClientState`/`ServerState`; the minimal
    // server App needs the states plugin for that.
    app.add_plugins(StatesPlugin);
    // 1.5: the network stack — endpoints, connections, netcode, input.
    app.add_plugins(ServerPlugins {
        tick_duration: Duration::from_secs_f64(1.0 / TICK_HZ as f64),
    });
    ufg_net::protocol::configure_interpolation(&mut app);
    // 3.7: the join exchange — the host announces map, mode and tick rate.
    if let Some(counter) = drops {
        app.insert_resource(ufg_net::connection::DropCounter(counter));
    }
    app.insert_resource(host);
    app.add_plugins(ServerPlugin);
    // 3.3/3.4: the server replicates the quantised state of every body.
    app.add_plugins(ufg_net::prediction::ServerStatePlugin);
    let entity = app
        .world_mut()
        .spawn((
            Server,
            NetcodeServer::new(netcode_config()),
            LocalAddr(bind),
            UdpEndpoint::default(),
            // 3.10: the profile conditions every incoming client link.
            Endpoint::new(net.map(|p| p.conditioner())),
            // ReplicationSender enables the replication backend to send
            // server -> client replication on the replicon channels.
            ReplicationSender,
        ))
        .id();
    // `Start` → `Starting`/`Started` and the endpoint binds on `LinkStart`;
    // the OS assigns the port when `config.bind` is port 0 (3.1).
    app.world_mut()
        .entity_mut(entity)
        .trigger(|e| Start { entity: e });
    app.add_systems(Update, report_port);
    // 3.2: the network input reaches the server simulation.
    app.add_systems(
        FixedPreUpdate,
        bridge_input
            .after(InputSystems::UpdateActionState)
            .before(SimSet),
    );
    // 3.2: every new client entity gets an input buffer at connect; the
    // recent past is filled with neutral input until the first real packet
    // arrives, so the first packet does not report a mismatch. The
    // `ActionState` the simulation reads is armed once the first packet sets
    // `last_remote_tick`.
    app.add_observer(init_input_buffer);
    app.add_observer(admit_client_link);
    app.add_systems(
        FixedPreUpdate,
        (
            refill_input.after(InputSystems::UpdateActionState),
            arm_action_state.after(InputSystems::UpdateActionState),
        ),
    );
    app.run();
}

/// The netcode server settings (3.1): the protocol ID and the key both
/// sides know, so the offline client builds the connect token itself.
fn netcode_config() -> NetcodeConfig {
    NetcodeConfig {
        protocol_id: ufg_net::protocol::netcode_protocol_id(),
        private_key: ufg_net::protocol::NETCODE_KEY,
        ..Default::default()
    }
}

/// The one-shot channel that reports the bound port (1.5).
#[derive(Resource)]
struct PortTx(SyncSender<Result<u16, ServerError>>);

/// Report the bound port once: the OS assigns it when the bind is port 0
/// and `UdpEndpointPlugin` writes it back into `LocalAddr`.
fn report_port(tx: ResMut<PortTx>, addrs: Query<&LocalAddr>, mut sent: Local<bool>) {
    if *sent {
        return;
    }
    for addr in addrs.iter() {
        if addr.0.port() != 0 {
            let _ = tx.0.send(Ok(addr.0.port()));
            *sent = true;
            return;
        }
    }
}

/// 3.2: lightyear's input systems put the received input into
/// `ActionState<PlayerInput>` on the client entity; the simulation reads
/// `PlayerInputMessage`.
fn bridge_input(
    states: Query<&ActionState<PlayerInput>>,
    mut writers: MessageWriter<PlayerInputMessage>,
) {
    for state in states.iter() {
        writers.write(PlayerInputMessage(state.0));
    }
}

/// 3.3: the client link entity carries the [`ReplicationSender`] that admits
/// it into replicon's send loop (lightyear strips `ClientVisibility` from
/// links without one, so without this the client receives no replication).
/// The netcode server inserts `Connected`/`ClientOf`/`RemoteId` in one bundle,
/// so by the time `RemoteId` is added the entity is a connected client link.
fn admit_client_link(_trigger: On<Add<(Connected, ReplicationSender)>>, mut commands: Commands) {
    commands.entity(_trigger.entity).insert(ReplicationSender);
}

/// 3.2: the input buffer lightyear compares the first input packet against.
/// Created at connect so [`refill_input`] can maintain it. No `ActionState`
/// yet: with none, `InputSystems::UpdateActionState` skips the entity, so the
/// buffer keeps its past instead of popping it every tick.
fn init_input_buffer(trigger: On<Add<RemoteId>>, mut commands: Commands) {
    // `InputBuffer` requires `ActionState`, so inserting it also adds the
    // state; remove it again so `InputSystems::UpdateActionState` skips the
    // entity (and pops the buffer) until the first packet arms it.
    commands.entity(trigger.entity).insert((
        PlayerInputBuffer::default(),
        ActionState::<PlayerInput>::default(),
    ));
    commands
        .entity(trigger.entity)
        .remove::<ActionState<PlayerInput>>();
}

/// 3.2: lightyear logs an error when the first input packet of a connection
/// covers ticks the server has already simulated: the client only starts
/// sending after the connection, and the packet repeats the previous
/// `packet_redundancy` ticks. Fill the recent past with neutral input until
/// the first real packet sets `last_remote_tick`, so the packet compares
/// equal (the player has not moved yet) and no mismatch is reported.
const REFILL_PAST_TICKS: u32 = 63;

fn refill_input(
    mut buffers: Query<(
        Entity,
        &mut PlayerInputBuffer,
        Option<&ActionState<PlayerInput>>,
    )>,
    timeline: Res<LocalTimeline>,
) {
    let now = timeline.tick();
    for (_, mut buffer, _) in &mut buffers {
        if buffer.last_remote_tick.is_some() {
            continue;
        }
        for delta in (0..=REFILL_PAST_TICKS).rev() {
            let tick = now - delta;
            if buffer.get(tick).is_none() {
                buffer.set(tick, ActionState(PlayerInput::default()));
            }
        }
    }
}

/// 3.2: once the first real packet arrived, the buffer holds the client's
/// input; give the entity the `ActionState` the simulation reads and clip the
/// buffer to the confirmed tick, so the next packet finds its anchor (the
/// entry at `last_remote_tick`) instead of a popped frontier. From the next
/// tick `InputSystems::UpdateActionState` applies the buffer to it.
fn arm_action_state(
    mut commands: Commands,
    mut targets: Query<(Entity, &mut PlayerInputBuffer), Without<ActionState<PlayerInput>>>,
) {
    for (entity, mut buffer) in targets.iter_mut() {
        if let Some(last) = buffer.last_remote_tick {
            buffer.clip_after(last);
            commands
                .entity(entity)
                .insert(ActionState::<PlayerInput>::default());
        }
    }
}
