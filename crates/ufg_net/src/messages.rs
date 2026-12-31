//! SPEC.md 3.6 — the messages, with their direction and channel from
//! the table. Every message is `Send + Sync + 'static`, which is all
//! lightyear's `Message` trait requires.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use ufg_modes::ModeId;
use ufg_sim::inventory::Loadout;

/// C→S on Control: name, password hash (blake3, optional), data hash,
/// preferred team (3.6, 3.7).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct JoinRequest {
    pub name: String,
    pub password_hash: Option<[u8; 32]>,
    pub data_hash: [u8; 32],
    pub team: u8,
}

/// S→C on Control: slot, match seed, map ID, mode ID, tick rate,
/// server name (3.6, 3.7).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Welcome {
    pub slot: u8,
    pub match_seed: u64,
    pub map: String,
    pub mode: ModeId,
    pub tick_rate: u8,
    pub server_name: String,
}

/// S→C on Control: the join was refused (3.6, 3.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Rejected {
    WrongPassword,
    Full,
    Banned,
    DataMismatch,
    BadName,
}

/// C→S on Control: the client finished loading the map (3.7 step 5).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MapReady;

/// C→S on Control: the chosen loadout (5.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SelectLoadout(pub Loadout);

/// C→S on Control: the preferred team (3.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RequestTeam(pub u8);

/// C→S on Control: the map choice index (3.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Vote(pub u8);

/// C→S on Control: the admin command text (3.6).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Admin(pub String);

/// S→C on Control: the reply to an admin command (3.6).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct AdminReply(pub String);

/// S→C on Fx, not to the shooter: tracers and impacts (3.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShotFx {
    pub slot: u8,
    pub shot_seq: u8,
    /// Octahedral direction, 2 × 16 bits, x in the low half (3.6).
    pub dir: u32,
    /// Delay-free tick.
    pub tick: u32,
}

/// S→C on Fx: an impact (3.6). `victim` 255 = zombie.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HitFx {
    pub victim: u8,
    pub zombie: u32,
    pub hitbox: u8,
    /// Octahedral direction, 2 × 16 bits, x in the low half (3.6).
    pub dir: u32,
}

/// S→C on Events to the victim: damage taken (3.6). Kind: bullet 0,
/// explosion 1, melee 2, fall 3, zombie 4.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DamageTaken {
    pub amount: u8,
    /// Octahedral direction, 2 × 16 bits, x in the low half (3.6).
    pub dir: u32,
    pub kind: u8,
}

/// S→C on Events: a kill (3.6). Force in N·s (7.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Killed {
    pub killer: u8,
    pub victim: u8,
    pub weapon: u8,
    pub headshot: bool,
    /// Octahedral direction, 2 × 16 bits, x in the low half (3.6).
    pub dir: u32,
    pub force: u16,
}

/// S→C on Events: an explosion (3.6). Kind: frag 0, flash 1, smoke 2,
/// bomb 3.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Explosion {
    pub kind: u8,
    /// 1/1024 m.
    pub pos: [i32; 3],
}

// S→C on Events: the enum of chapters 10 and 11 (3.6, 10.1) is
// `ufg_modes::ModeEvent` itself; it is registered in protocol.rs.
