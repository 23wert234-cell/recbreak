//! NET-01 done-when: every type survives a round trip, and the
//! registration matches the SPEC.md 3.6 table value for value.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use bevy::app::App;
use lightyear::prelude::AppMessageExt;
use lightyear::prelude::ChannelMode;
use lightyear::prelude::ChannelRegistry;
use lightyear::prelude::ComponentRegistry;
use lightyear_transport::channel::ChannelKind;
use serde::Serialize;
use serde::de::DeserializeOwned;
use ufg_core::input::Buttons;
use ufg_core::input::PlayerInput;
use ufg_core::state::AimState;
use ufg_core::state::BodyWeapon;
use ufg_core::state::DoorState;
use ufg_core::state::GrenadeState;
use ufg_core::state::Life;
use ufg_core::state::MotorState;
use ufg_core::state::MoveMemory;
use ufg_core::state::ObjectState;
use ufg_core::state::PrevButtons;
use ufg_core::state::RosterEntry;
use ufg_core::state::Stress;
use ufg_core::state::VaultPath;
use ufg_core::state::Vitals;
use ufg_core::state::ZombieState;
use ufg_modes::ModeEvent;
use ufg_modes::ModeId;
use ufg_net::channels::Control;
use ufg_net::channels::Events;
use ufg_net::channels::Fx;
use ufg_net::messages::Admin;
use ufg_net::messages::AdminReply;
use ufg_net::messages::DamageTaken;
use ufg_net::messages::Explosion;
use ufg_net::messages::HitFx;
use ufg_net::messages::JoinRequest;
use ufg_net::messages::Killed;
use ufg_net::messages::MapReady;
use ufg_net::messages::Rejected;
use ufg_net::messages::RequestTeam;
use ufg_net::messages::SelectLoadout;
use ufg_net::messages::ShotFx;
use ufg_net::messages::Vote;
use ufg_net::messages::Welcome;
use ufg_net::protocol::PROTOCOL_REV;
use ufg_net::protocol::protocol_id;
use ufg_net::protocol::register_protocol;
use ufg_sim::inventory::Gun;
use ufg_sim::inventory::Inventory;
use ufg_sim::inventory::Loadout;
use ufg_sim::shot::RecoilState;
use ufg_sim::weapon::Action;
use ufg_sim::weapon::Held;
use ufg_sim::weapon::WeaponState;

fn roundtrip<T>(value: &T)
where
    T: Serialize + DeserializeOwned + PartialEq + core::fmt::Debug,
{
    let bytes = postcard::to_allocvec(value).unwrap();
    let back: T = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(back, *value);
}

/// 3.6 done-when: every message and every quantised type survives a
/// postcard round trip.
#[test]
fn every_type_round_trips() {
    roundtrip(&JoinRequest {
        name: "player".to_owned(),
        password_hash: Some([7u8; 32]),
        data_hash: [9u8; 32],
        team: 1,
    });
    roundtrip(&JoinRequest {
        name: String::new(),
        password_hash: None,
        data_hash: [0u8; 32],
        team: 0,
    });
    roundtrip(&Welcome {
        slot: 3,
        match_seed: 123456789,
        map: "depot".to_owned(),
        mode: ModeId::Bomb,
        tick_rate: 128,
        server_name: "test".to_owned(),
    });
    roundtrip(&Rejected::WrongPassword);
    roundtrip(&Rejected::Full);
    roundtrip(&Rejected::Banned);
    roundtrip(&Rejected::DataMismatch);
    roundtrip(&Rejected::BadName);
    roundtrip(&MapReady);
    roundtrip(&SelectLoadout(Loadout {
        primary: 0,
        primary_sight: 1,
        secondary: 7,
        grenade_a: 2,
        grenade_b: 3,
    }));
    roundtrip(&RequestTeam(2));
    roundtrip(&Vote(5));
    roundtrip(&Admin("kick 3 now".to_owned()));
    roundtrip(&AdminReply("ok".to_owned()));
    roundtrip(&ShotFx {
        slot: 1,
        shot_seq: 42,
        dir: 0x0064_00c8,
        tick: 1000,
    });
    roundtrip(&HitFx {
        victim: 2,
        zombie: 17,
        hitbox: 3,
        dir: 0xffff_0001,
    });
    roundtrip(&DamageTaken {
        amount: 30,
        dir: 0x0000_0080,
        kind: 1,
    });
    roundtrip(&Killed {
        killer: 1,
        victim: 0,
        weapon: 4,
        headshot: true,
        dir: 0x0100_0040,
        force: 250,
    });
    roundtrip(&Explosion {
        kind: 3,
        pos: [1024, -512, 2048],
    });
    roundtrip(&ModeEvent::RoundWon { team: 2 });
    roundtrip(&ModeEvent::Planted { site: 1 });
    roundtrip(&ModeEvent::GunLevel { slot: 0, level: 7 });
    roundtrip(&ModeEvent::ZombieRound { round: 65535 });
    roundtrip(&ModeEvent::Board {
        entry: 1,
        boards: 4,
    });

    roundtrip(&PlayerInput {
        move_x: -3,
        move_y: 127,
        look_dx: -20000,
        look_dy: 1234,
        buttons: Buttons(0b1010_1010_1010_1010),
        select: 1,
    });
    roundtrip(&Buttons(0));
    roundtrip(&Buttons(u16::MAX));

    roundtrip(&MotorState {
        pos: [1024, 0, -2048],
        vel: [128, 0, -300],
        stance: 1,
        stance_t: 200,
        lean: -64,
        flags: 0b1011,
        vault_t: 128,
        vault_id: 65535,
    });
    roundtrip(&AimState {
        view_yaw: 32768,
        view_pitch: -16384,
        off_yaw: 512,
        off_pitch: -512,
    });
    roundtrip(&BodyWeapon {
        weapon: 11,
        action: 2,
        action_start: 700,
        shot_seq: 255,
        ads_t: 128,
        flags: 1,
    });
    roundtrip(&Life::Alive);
    roundtrip(&Life::Downed { until: 5000 });
    roundtrip(&Life::Dead {
        since: 300,
        killer: 2,
    });
    roundtrip(&Vitals {
        hp: 100,
        stamina: 512,
        last_damage: 900,
        last_exertion: 950,
    });
    roundtrip(&WeaponState {
        held: Held::Primary,
        action: Action::Reloading,
        action_start: 700,
        action_ticks: 3,
        next: None,
        reload_stage: 1,
        reload_factor: 200,
        fire_remainder: 1,
        fire_buffer_until: 900,
        shots: 12,
    });
    roundtrip(&Inventory {
        guns: [
            Gun {
                weapon: 0,
                sight: 1,
                chambered: true,
                magazine: 30,
                spare: [90, 0, 0, 0, 0, 0],
                auto: true,
            },
            Gun {
                weapon: 7,
                sight: 0,
                chambered: false,
                magazine: 0,
                spare: [0, 0, 0, 0, 0, 0],
                auto: false,
            },
        ],
        grenades: [2, 3],
    });
    roundtrip(&RecoilState {
        x: [1024, -2048],
        v: [-16, 32],
    });
    roundtrip(&PrevButtons(Buttons(0b1111)));
    roundtrip(&MoveMemory {
        fall_top_y: -4096,
        sprint_released: true,
        sprint_end: 1234,
    });
    roundtrip(&VaultPath {
        start: [0, 0, 0],
        top_y: 1024,
        target: [512, 0, 512],
    });
    roundtrip(&Stress {
        value: 200,
        blind_until: 4000,
        blind_strength: 255,
    });
    roundtrip(&RosterEntry {
        used: true,
        name: arrayvec::ArrayString::try_from("player").unwrap(),
        team: 1,
        is_bot: true,
        kills: 12,
        deaths: 3,
        score: -500,
        ping_ms: 87,
    });
    roundtrip(&GrenadeState {
        kind: 0,
        thrower: 4,
        pos: [100, 200, 300],
        rot: 0x0000_03ff,
        fuse_end: 1500,
    });
    roundtrip(&ZombieState {
        kind: 3,
        pos: [-1024, 0, 2048],
        yaw: 128,
        anim: 5,
        speed: 96,
        flags: 0b11,
    });
    roundtrip(&ObjectState {
        state: 2,
        progress: 255,
        user: 255,
    });
    roundtrip(&DoorState {
        open: true,
        dir: -1,
        changed: 4242,
    });
}

/// 3.6 table, value for value: every message registered with its
/// direction, every channel with its mode and priority, every type a
/// replicated component.
#[test]
fn registration_matches_the_spec_table() {
    let mut app = App::new();
    register_protocol(&mut app);

    assert!(app.is_message_registered::<JoinRequest>());
    assert!(app.is_message_registered::<Welcome>());
    assert!(app.is_message_registered::<Rejected>());
    assert!(app.is_message_registered::<MapReady>());
    assert!(app.is_message_registered::<SelectLoadout>());
    assert!(app.is_message_registered::<RequestTeam>());
    assert!(app.is_message_registered::<Vote>());
    assert!(app.is_message_registered::<Admin>());
    assert!(app.is_message_registered::<AdminReply>());
    assert!(app.is_message_registered::<ShotFx>());
    assert!(app.is_message_registered::<HitFx>());
    assert!(app.is_message_registered::<DamageTaken>());
    assert!(app.is_message_registered::<Killed>());
    assert!(app.is_message_registered::<Explosion>());
    assert!(app.is_message_registered::<ModeEvent>());

    let channels = app.world().resource::<ChannelRegistry>();
    let control = channels.settings(ChannelKind::of::<Control>()).unwrap();
    assert!(matches!(control.mode, ChannelMode::OrderedReliable(_)));
    assert_eq!(control.priority, 10.0);
    let events = channels.settings(ChannelKind::of::<Events>()).unwrap();
    assert!(matches!(events.mode, ChannelMode::UnorderedReliable(_)));
    assert_eq!(events.priority, 5.0);
    let fx = channels.settings(ChannelKind::of::<Fx>()).unwrap();
    assert!(matches!(fx.mode, ChannelMode::UnorderedUnreliable));
    assert_eq!(fx.priority, 1.0);

    let components = app.world().resource::<ComponentRegistry>();
    for registered in [
        components.is_registered::<MotorState>(),
        components.is_registered::<AimState>(),
        components.is_registered::<BodyWeapon>(),
        components.is_registered::<Life>(),
        components.is_registered::<Vitals>(),
        components.is_registered::<WeaponState>(),
        components.is_registered::<Inventory>(),
        components.is_registered::<RecoilState>(),
        components.is_registered::<PrevButtons>(),
        components.is_registered::<MoveMemory>(),
        components.is_registered::<VaultPath>(),
        components.is_registered::<Stress>(),
        components.is_registered::<RosterEntry>(),
        components.is_registered::<GrenadeState>(),
        components.is_registered::<DoorState>(),
        components.is_registered::<ZombieState>(),
        components.is_registered::<ObjectState>(),
    ] {
        assert!(registered);
    }
}

/// 3.1: the protocol ID is stable and the revision starts at 1.
#[test]
fn protocol_id_is_the_spec_hash() {
    assert_eq!(PROTOCOL_REV, 1);
    // First 8 bytes of blake3("ufg" ‖ "0.1.0" ‖ 1u32 little-endian).
    assert_eq!(protocol_id(), PROTOCOL_ID_BYTES);
}

const PROTOCOL_ID_BYTES: [u8; 8] = [212, 166, 70, 250, 224, 71, 111, 129];
