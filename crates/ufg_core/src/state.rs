//! SPEC.md 3.3 — the quantised netcode state types. These types live
//! in `ufg_core::state`; `ufg_sim` works on them directly and
//! `ufg_net` only registers them.
#![forbid(unsafe_code)]

use arrayvec::ArrayString;
use bevy::ecs::component::Component;
use serde::{Deserialize, Serialize};

/// Body movement (3.3): position 1/1024 m, velocity 1/256 m/s.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct MotorState {
    /// 1/1024 m, bottom centre of the capsule.
    pub pos: [i32; 3],
    /// 1/256 m/s.
    pub vel: [i16; 3],
    /// Wanted stance: 0 standing, 1 crouched.
    pub stance: u8,
    /// 1/255, 0 standing, 255 crouched.
    pub stance_t: u8,
    /// 1/127.
    pub lean: i8,
    /// Bit 0 grounded, 1 sprinting, 2 vaulting, 3 climbing.
    pub flags: u8,
    /// 1/255.
    pub vault_t: u8,
    /// Index in `MapBin::colliders`, 65535 = none.
    pub vault_id: u16,
}

/// Body aim (3.3): 360/65536 degrees.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct AimState {
    pub view_yaw: u16,
    pub view_pitch: i16,
    pub off_yaw: i16,
    pub off_pitch: i16,
}

/// The weapon a body carries (3.3).
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct BodyWeapon {
    /// Weapon index; 11 = grenade in hand.
    pub weapon: u8,
    /// `Action` (5.3).
    pub action: u8,
    /// Tick the action started.
    pub action_start: u32,
    /// +1 per shot, wraps.
    pub shot_seq: u8,
    /// 1/255.
    pub ads_t: u8,
    /// Bit 0 light on, 1 blocked.
    pub flags: u8,
}

/// Life state of a body (3.3), replicated on change.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Life {
    Alive,
    Downed { until: u32 },
    Dead { since: u32, killer: u8 },
}

/// Private vitals (3.3): stamina in 1/256.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Vitals {
    pub hp: u8,
    pub stamina: u16,
    /// Tick of the last damage.
    pub last_damage: u32,
    /// Tick of the last exertion.
    pub last_exertion: u32,
}

/// Private fall and sprint memory (3.3): `fall_top_y` in 1/1024 m.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct MoveMemory {
    pub fall_top_y: i32,
    pub sprint_released: bool,
    pub sprint_end: u32,
}

/// Private vault path (3.3): 1/1024 m.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct VaultPath {
    pub start: [i32; 3],
    pub top_y: i32,
    pub target: [i32; 3],
}

/// The buttons of the previous tick, for edge detection (3.2).
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PrevButtons(pub crate::input::Buttons);

/// Private stress (3.3): both values 1/255.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stress {
    pub value: u8,
    /// Tick the blindness ends.
    pub blind_until: u32,
    pub blind_strength: u8,
}

/// One roster slot (3.3), replicated on change.
#[derive(Component, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RosterEntry {
    pub used: bool,
    /// Name, 24 bytes max (3.7).
    pub name: ArrayString<24>,
    pub team: u8,
    pub is_bot: bool,
    pub kills: u16,
    pub deaths: u16,
    pub score: i32,
    pub ping_ms: u16,
}

/// One grenade in flight (3.3): `rot` smallest three, 2 + 3·10 bits.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct GrenadeState {
    pub kind: u8,
    pub thrower: u8,
    /// 1/1024 m.
    pub pos: [i32; 3],
    pub rot: u32,
    /// Tick the fuse ends.
    pub fuse_end: u32,
}

/// One zombie (3.3).
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ZombieState {
    /// Walker 0, Jogger 1, Sprinter 2, Brute 3.
    pub kind: u8,
    /// 1/1024 m.
    pub pos: [i32; 3],
    /// 360/256 degrees.
    pub yaw: u8,
    /// Row in the zombie clip table of 7.2.
    pub anim: u8,
    /// 1/32 m/s.
    pub speed: u8,
    /// Bit 0 entering, 1 charging.
    pub flags: u8,
}

/// One ward object (3.3): state 0 off, 1 usable, 2 used; user 255 = none.
#[derive(Component, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ObjectState {
    pub state: u8,
    /// 1/255.
    pub progress: u8,
    pub user: u8,
}

/// One door (3.3), replicated on change: `changed` = tick.
#[derive(Component, Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct DoorState {
    /// True once the door is open or opening.
    pub open: bool,
    /// +1 opens towards the positive axis, −1 the other way.
    pub dir: i8,
    /// Tick of the last change.
    pub changed: u32,
}
