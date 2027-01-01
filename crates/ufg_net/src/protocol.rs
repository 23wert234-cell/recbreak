//! SPEC.md 3.1, 3.2, 3.3, 3.6 — protocol registration: the input
//! plugin, the messages with their direction and channel, the
//! replicated components and the protocol ID.
#![forbid(unsafe_code)]

use bevy::app::App;
use bevy_replicon::shared::protocol::ProtocolHasher;
use bevy_replicon::shared::replication::registry::ReplicationRegistry;
use bevy_replicon::shared::replication::rules::ReplicationRules;
use lightyear::prelude::input::InputConfig;
use lightyear::prelude::input::native::InputPlugin;
use lightyear::prelude::*;

use crate::channels::{Control, Events, Fx};
use crate::messages::{
    Admin, AdminReply, DamageTaken, Explosion, HitFx, JoinRequest, Killed, MapReady, Rejected,
    RequestTeam, SelectLoadout, ShotFx, Vote, Welcome,
};
use ufg_core::input::PlayerInput;
use ufg_core::state::{
    AimState, BodyWeapon, DoorState, GrenadeState, Life, MotorState, MoveMemory, ObjectState,
    PrevButtons, RosterEntry, Stress, VaultPath, Vitals, ZombieState,
};
use ufg_modes::ModeEvent;
use ufg_sim::inventory::Inventory;
use ufg_sim::shot::RecoilState;
use ufg_sim::weapon::WeaponState;

/// Increases with every change in a chapter-03 type (3.1).
pub const PROTOCOL_REV: u32 = 1;

/// The protocol ID: the first 8 bytes of
/// `blake3("ufg" ‖ crate version ‖ PROTOCOL_REV)`, with `PROTOCOL_REV`
/// in little-endian (3.1). Two sides run the same code and version, so
/// this only protects against a mixed server and client.
pub fn protocol_id() -> [u8; 8] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"ufg");
    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
    hasher.update(&PROTOCOL_REV.to_le_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&hasher.finalize().as_bytes()[..8]);
    out
}

/// The netcode private key (3.1): the offline client and the embedded
/// server both hold it, so the client builds the connect token itself
/// (1.5). A hosted server ships its own key with the connection token.
pub const NETCODE_KEY: [u8; 32] = [
    0x75, 0x66, 0x67, 0x21, 0x4b, 0x39, 0x5f, 0x13, 0x6e, 0x2a, 0x44, 0x08, 0x7c, 0x31, 0x66, 0x22,
    0x55, 0x19, 0x48, 0x37, 0x6a, 0x2e, 0x51, 0x40, 0x73, 0x35, 0x62, 0x29, 0x58, 0x46, 0x77, 0x33,
];

/// The netcode protocol ID (3.1): [`protocol_id`] as the `u64` the
/// netcode handshake compares between client and server.
pub fn netcode_protocol_id() -> u64 {
    u64::from_le_bytes(protocol_id())
}

/// Registers the whole protocol on `app` (3.1, 3.2, 3.3, 3.6). Call
/// it after the client or server plugin and before any entity is
/// spawned.
pub fn register_protocol(app: &mut App) {
    // `replicate()` needs the protocol hasher and the replication
    // registry; the client and server plugins add them, but make sure
    // they exist either way.
    if !app.world().contains_resource::<ProtocolHasher>() {
        app.init_resource::<ProtocolHasher>();
    }
    if !app.world().contains_resource::<ReplicationRegistry>() {
        app.init_resource::<ReplicationRegistry>();
    }
    if !app.world().contains_resource::<ReplicationRules>() {
        app.init_resource::<ReplicationRules>();
    }

    // 3.2: the input plugin. Eight ticks of redundancy, lag
    // compensation on.
    app.add_plugins(InputPlugin::<PlayerInput> {
        config: InputConfig {
            lag_compensation: true,
            packet_redundancy: 8,
            ..Default::default()
        },
    });

    // 3.6: every message with its direction.
    app.register_message::<JoinRequest>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Welcome>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<Rejected>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<MapReady>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<SelectLoadout>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<RequestTeam>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Vote>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<Admin>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<AdminReply>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<ShotFx>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<HitFx>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<DamageTaken>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<Killed>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<Explosion>()
        .add_direction(NetworkDirection::ServerToClient);
    app.register_message::<ModeEvent>()
        .add_direction(NetworkDirection::ServerToClient);

    // 3.6: the channels with their mode and priority. The direction
    // installs the send and receive sides on every transport entity
    // (lightyear's `add_channel` alone only fills the registry).
    app.add_channel::<Control>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        priority: 10.0,
        ..Default::default()
    })
    .add_direction(NetworkDirection::Bidirectional);
    app.add_channel::<Events>(ChannelSettings {
        mode: ChannelMode::UnorderedReliable(ReliableSettings::default()),
        priority: 5.0,
        ..Default::default()
    })
    .add_direction(NetworkDirection::ServerToClient);
    app.add_channel::<Fx>(ChannelSettings {
        mode: ChannelMode::UnorderedUnreliable,
        priority: 1.0,
        ..Default::default()
    })
    .add_direction(NetworkDirection::ServerToClient);

    // 3.3: the quantised components replicate; prediction reconciles them
    // (3.4, NET-05). MatchState and BombState (chapter 10) do not exist yet.
    app.component::<MotorState>()
        .replicate()
        .predict()
        .add_correction();
    app.component::<AimState>()
        .replicate()
        .predict()
        .add_correction();
    app.component::<BodyWeapon>().replicate();
    app.component::<Life>().replicate();
    app.component::<Vitals>().replicate();
    app.component::<WeaponState>().replicate();
    app.component::<Inventory>().replicate();
    app.component::<RecoilState>().replicate();
    app.component::<PrevButtons>().replicate();
    app.component::<MoveMemory>().replicate();
    app.component::<VaultPath>().replicate();
    app.component::<Stress>().replicate();
    app.component::<RosterEntry>().replicate();
    app.component::<GrenadeState>().replicate();
    app.component::<DoorState>().replicate();
    app.component::<ZombieState>().replicate();
    app.component::<ObjectState>().replicate();
}
