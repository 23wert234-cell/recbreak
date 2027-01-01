//! SPEC.md 3.3 — the quantised netcode state types. These types live
//! in `ufg_core::state`; `ufg_sim` works on them directly and
//! `ufg_net` only registers them.
#![forbid(unsafe_code)]

use arrayvec::ArrayString;
use bevy::ecs::component::Component;
use bevy_curve::easing::Ease;
use bevy_curve::{Curve, FunctionCurve, Interval};
use lightyear_replication::diffable::Diffable;
use serde::{Deserialize, Serialize};

/// Body movement (3.3): position 1/1024 m, velocity 1/256 m/s.
#[derive(Component, Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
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
#[derive(Component, Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct AimState {
    pub view_yaw: u16,
    pub view_pitch: i16,
    pub off_yaw: i16,
    pub off_pitch: i16,
}

fn lerp_i32(start: i32, end: i32, t: f32) -> i32 {
    let delta = i64::from(end) - i64::from(start);
    (start as f32 + delta as f32 * t) as i32
}

fn lerp_i16(start: i16, end: i16, t: f32) -> i16 {
    lerp_i32(i32::from(start), i32::from(end), t) as i16
}

fn lerp_u16(start: u16, end: u16, t: f32) -> u16 {
    lerp_i32(i32::from(start), i32::from(end), t) as u16
}

fn lerp_u8(start: u8, end: u8, t: f32) -> u8 {
    lerp_i32(i32::from(start), i32::from(end), t) as u8
}

fn lerp_i8(start: i8, end: i8, t: f32) -> i8 {
    lerp_i32(i32::from(start), i32::from(end), t) as i8
}

/// Quantise the simulation state into the netcode form (3.3).
impl Diffable<Self> for MotorState {
    fn base_value() -> Self {
        Self::default()
    }

    fn diff(&self, new: &Self) -> Self {
        Self {
            pos: [
                new.pos[0].wrapping_sub(self.pos[0]),
                new.pos[1].wrapping_sub(self.pos[1]),
                new.pos[2].wrapping_sub(self.pos[2]),
            ],
            vel: [
                new.vel[0].wrapping_sub(self.vel[0]),
                new.vel[1].wrapping_sub(self.vel[1]),
                new.vel[2].wrapping_sub(self.vel[2]),
            ],
            stance: new.stance.wrapping_sub(self.stance),
            stance_t: new.stance_t.wrapping_sub(self.stance_t),
            lean: new.lean.wrapping_sub(self.lean),
            flags: new.flags.wrapping_sub(self.flags),
            vault_t: new.vault_t.wrapping_sub(self.vault_t),
            vault_id: new.vault_id.wrapping_sub(self.vault_id),
        }
    }

    fn apply_diff(&mut self, delta: &Self) {
        self.pos[0] = self.pos[0].wrapping_add(delta.pos[0]);
        self.pos[1] = self.pos[1].wrapping_add(delta.pos[1]);
        self.pos[2] = self.pos[2].wrapping_add(delta.pos[2]);
        self.vel[0] = self.vel[0].wrapping_add(delta.vel[0]);
        self.vel[1] = self.vel[1].wrapping_add(delta.vel[1]);
        self.vel[2] = self.vel[2].wrapping_add(delta.vel[2]);
        self.stance = self.stance.wrapping_add(delta.stance);
        self.stance_t = self.stance_t.wrapping_add(delta.stance_t);
        self.lean = self.lean.wrapping_add(delta.lean);
        self.flags = self.flags.wrapping_add(delta.flags);
        self.vault_t = self.vault_t.wrapping_add(delta.vault_t);
        self.vault_id = self.vault_id.wrapping_add(delta.vault_id);
    }
}

impl Ease for MotorState {
    fn interpolating_curve_unbounded(start: Self, end: Self) -> impl Curve<Self> {
        FunctionCurve::new(Interval::EVERYWHERE, move |t| Self {
            pos: [
                lerp_i32(start.pos[0], end.pos[0], t),
                lerp_i32(start.pos[1], end.pos[1], t),
                lerp_i32(start.pos[2], end.pos[2], t),
            ],
            vel: [
                lerp_i16(start.vel[0], end.vel[0], t),
                lerp_i16(start.vel[1], end.vel[1], t),
                lerp_i16(start.vel[2], end.vel[2], t),
            ],
            stance: lerp_u8(start.stance, end.stance, t),
            stance_t: lerp_u8(start.stance_t, end.stance_t, t),
            lean: lerp_i8(start.lean, end.lean, t),
            flags: lerp_u8(start.flags, end.flags, t),
            vault_t: lerp_u8(start.vault_t, end.vault_t, t),
            vault_id: lerp_u16(start.vault_id, end.vault_id, t),
        })
    }
}

impl Diffable<Self> for AimState {
    fn base_value() -> Self {
        Self::default()
    }

    fn diff(&self, new: &Self) -> Self {
        Self {
            view_yaw: new.view_yaw.wrapping_sub(self.view_yaw),
            view_pitch: new.view_pitch.wrapping_sub(self.view_pitch),
            off_yaw: new.off_yaw.wrapping_sub(self.off_yaw),
            off_pitch: new.off_pitch.wrapping_sub(self.off_pitch),
        }
    }

    fn apply_diff(&mut self, delta: &Self) {
        self.view_yaw = self.view_yaw.wrapping_add(delta.view_yaw);
        self.view_pitch = self.view_pitch.wrapping_add(delta.view_pitch);
        self.off_yaw = self.off_yaw.wrapping_add(delta.off_yaw);
        self.off_pitch = self.off_pitch.wrapping_add(delta.off_pitch);
    }
}

impl Ease for AimState {
    fn interpolating_curve_unbounded(start: Self, end: Self) -> impl Curve<Self> {
        FunctionCurve::new(Interval::EVERYWHERE, move |t| Self {
            view_yaw: lerp_u16(start.view_yaw, end.view_yaw, t),
            view_pitch: lerp_i16(start.view_pitch, end.view_pitch, t),
            off_yaw: lerp_i16(start.off_yaw, end.off_yaw, t),
            off_pitch: lerp_i16(start.off_pitch, end.off_pitch, t),
        })
    }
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
