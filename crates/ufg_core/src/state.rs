//! SPEC.md 3.3 — the quantised netcode state types. These types live
//! in `ufg_core::state`; `ufg_sim` works on them directly and
//! `ufg_net` only registers them.
#![forbid(unsafe_code)]

use arrayvec::ArrayString;
use bevy::ecs::component::Component;
use bevy::math::Quat;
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

/// A full-turn angle must advance through the shorter arc, not across the
/// whole numeric range when its signed representative changes.
fn lerp_wrapping_u16(start: u16, end: u16, t: f32) -> u16 {
    let delta = end as i32 - start as i32;
    let delta = if delta > 32768 {
        delta - 65536
    } else if delta < -32768 {
        delta + 65536
    } else {
        delta
    };
    let raw = (start as i32 + (delta as f32 * t).round() as i32) % 65536;
    let normalized = if raw < 0 { raw + 65536 } else { raw };
    normalized as u16
}

fn lerp_wrapping_i16(start: i16, end: i16, t: f32) -> i16 {
    lerp_wrapping_u16(start as u16, end as u16, t) as i16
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
            view_yaw: lerp_wrapping_u16(start.view_yaw, end.view_yaw, t),
            view_pitch: lerp_wrapping_i16(start.view_pitch, end.view_pitch, t),
            off_yaw: lerp_wrapping_i16(start.off_yaw, end.off_yaw, t),
            off_pitch: lerp_wrapping_i16(start.off_pitch, end.off_pitch, t),
        })
    }
}

/// Pack the three smallest components of a unit quaternion in chapter-03's
/// `2 + 3 * 10` bit form. Bits 31..30 select the omitted component and bits
/// 0..29 hold the other components in x/y/z/w order at offsets 10 * slot.
/// Ties select the smallest component index. The encoder canonicalizes the
/// hemisphere before storing components so decoding can restore a positive
/// omitted magnitude without changing the represented rotation.
fn encode_grenade_rot(rotation: Quat) -> u32 {
    let mut components = rotation.to_array();
    let mut omitted = 0usize;
    for index in 1..4 {
        if components[index].abs() > components[omitted].abs() {
            omitted = index;
        }
    }
    if components[omitted] < 0.0 {
        for component in &mut components {
            *component = -*component;
        }
    }

    let mut packed = (omitted as u32) << 30;
    let mut bit = 0;
    for (index, component) in components.iter().enumerate() {
        if index == omitted {
            continue;
        }
        // Two's complement in ten bits is exact for values in [-1, 1). Unit
        // quaternions can only exceed the positive end by floating-point noise.
        let quantized = (*component * 1024.0).round().clamp(-512.0, 511.0) as i32;
        packed |= ((quantized & 0x3ff) as u32) << bit;
        bit += 10;
    }
    packed
}

/// Read the compressed rotation in SPEC.md section 3.3, restoring the omitted
/// largest component and renormalizing after ten-bit quantization.
fn decode_grenade_rot(rot: u32) -> Quat {
    let mut components = [0.0f32; 4];
    let omitted = ((rot >> 30) & 3) as usize;
    let mut bit = 0;
    let mut stored_sq = 0.0;
    for (index, component) in components.iter_mut().enumerate() {
        if index == omitted {
            continue;
        }
        let raw = ((rot >> bit) & 0x3ff) as i32;
        let signed = if raw & 0x200 == 0 { raw } else { raw - 1024 };
        *component = (signed as f32) / 1024.0;
        stored_sq += *component * *component;
        bit += 10;
    }
    let magnitude_sq = 1.0 - stored_sq;
    // The loop above skips the omitted component, so explicitly assign its
    // reconstructed magnitude before normalizing.
    components[omitted] = magnitude_sq.max(0.0).sqrt();
    let norm = (components[0] * components[0]
        + components[1] * components[1]
        + components[2] * components[2]
        + components[3] * components[3])
        .sqrt();
    if norm > 0.0 {
        for component in &mut components {
            *component /= norm;
        }
    }
    Quat::from_array(components)
}

fn interpolate_grenade_rot(start: Quat, end: Quat, t: f32) -> Quat {
    if start.dot(end) < 0.0 {
        let opposite = Quat::from_array([
            -end.to_array()[0],
            -end.to_array()[1],
            -end.to_array()[2],
            -end.to_array()[3],
        ]);
        start.slerp(opposite, t)
    } else {
        start.slerp(end, t)
    }
}

fn encode_grenade_pos(pos: [f32; 3]) -> [i32; 3] {
    [
        (pos[0] * 1024.0).round() as i32,
        (pos[1] * 1024.0).round() as i32,
        (pos[2] * 1024.0).round() as i32,
    ]
}

impl Ease for GrenadeState {
    fn interpolating_curve_unbounded(start: Self, end: Self) -> impl Curve<Self> {
        FunctionCurve::new(Interval::UNIT, move |t| {
            if t == 0.0 || t == 1.0 {
                return Self {
                    kind: if t == 0.0 { start.kind } else { end.kind },
                    thrower: if t == 0.0 { start.thrower } else { end.thrower },
                    pos: if t == 0.0 { start.pos } else { end.pos },
                    rot: if t == 0.0 { start.rot } else { end.rot },
                    fuse_end: if t == 0.0 {
                        start.fuse_end
                    } else {
                        end.fuse_end
                    },
                };
            }
            let rotation = interpolate_grenade_rot(
                decode_grenade_rot(start.rot),
                decode_grenade_rot(end.rot),
                t,
            );
            let pa = [
                start.pos[0] as f32 / 1024.0,
                start.pos[1] as f32 / 1024.0,
                start.pos[2] as f32 / 1024.0,
            ];
            let pb = [
                end.pos[0] as f32 / 1024.0,
                end.pos[1] as f32 / 1024.0,
                end.pos[2] as f32 / 1024.0,
            ];

            Self {
                kind: end.kind,
                thrower: end.thrower,
                pos: encode_grenade_pos([
                    pa[0] + (pb[0] - pa[0]) * t,
                    pa[1] + (pb[1] - pa[1]) * t,
                    pa[2] + (pb[2] - pa[2]) * t,
                ]),
                rot: encode_grenade_rot(rotation),
                fuse_end: end.fuse_end,
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_at<T: Ease>(start: T, end: T, t: f32) -> T {
        let curve = <T as Ease>::interpolating_curve_unbounded(start, end);
        bevy_curve::Curve::sample_unchecked(&curve, t)
    }

    #[test]
    fn aim_interpolates_the_shorter_arc_with_exact_endpoints() {
        let start = AimState {
            view_yaw: 65535,
            ..AimState::default()
        };
        let end = AimState {
            view_yaw: 1,
            ..AimState::default()
        };

        assert_eq!(sample_at(start, end, 0.0), start);
        // The forward arc from 65535 to 1 is two units, not 65534 units.
        assert_eq!(sample_at(start, end, 0.25).view_yaw, 0);
        assert_eq!(sample_at(start, end, 0.5).view_yaw, 0);
        assert_eq!(sample_at(start, end, 1.0), end);

        let signed = AimState {
            off_pitch: -1,
            ..AimState::default()
        };
        let signed_end = AimState {
            off_pitch: 1,
            ..AimState::default()
        };
        assert_eq!(sample_at(signed, signed_end, 0.25).off_pitch, 0);
        assert_eq!(sample_at(signed, signed_end, 1.0), signed_end);
    }

    #[test]
    fn motor_interpolates_position_and_velocity_without_skipping_fields() {
        let start = MotorState::default();
        let end = MotorState {
            pos: [2048, 1024, -1024],
            vel: [-256, 128, 64],
            ..start
        };

        assert_eq!(sample_at(start, end, 0.0), start);
        assert_eq!(
            sample_at(start, end, 0.5),
            MotorState {
                pos: [1024, 512, -512],
                vel: [-128, 64, 32],
                ..start
            }
        );
        assert_eq!(sample_at(start, end, 1.0), end);
    }

    #[test]
    fn grenade_preserves_discrete_fields_and_interpolates_short_rotation_arcs() {
        // Identity omits w (index 3); its three stored components are zero.
        assert_eq!(encode_grenade_rot(Quat::IDENTITY), 0xc000_0000);

        // Equal largest components select index 0. The stored values are
        // clamped to signed ten-bit maximum 511 in non-overlapping bit 0/10/20.
        let tied = Quat::from_array([0.5, 0.5, 0.5, 0.5]);
        assert_eq!(encode_grenade_rot(tied), 511u32 | (511 << 10) | (511 << 20));

        let end_rotation = Quat::from_rotation_y(-5.0 * std::f32::consts::PI / 3.0);
        let encoded_end = encode_grenade_rot(end_rotation);
        let decoded_end = decode_grenade_rot(encoded_end);
        // q and -q describe the same orientation. Canonical hemisphere
        // encoding may choose the opposite signs for an equivalent rotation.
        assert!(
            decoded_end.dot(end_rotation).abs() > 0.9999,
            "compressed endpoint must represent the same rotation, expected {end_rotation:?}, got {decoded_end:?}"
        );

        // A negative representative of +120 degrees exercises the direct
        // shorter-arc branch: interpolation first restores its positive form.
        let raw_opposite = -Quat::from_rotation_y(2.0 * std::f32::consts::FRAC_PI_3);
        let direct_midpoint = interpolate_grenade_rot(Quat::IDENTITY, raw_opposite, 0.5);
        let expected_positive = Quat::from_rotation_y(std::f32::consts::FRAC_PI_3);
        assert!(
            direct_midpoint.dot(expected_positive) > 0.9999,
            "direct midpoint {direct_midpoint:?}, expected {expected_positive:?}"
        );

        // -300 degrees is equivalent to +60 after canonical hemisphere
        // encoding. SLERP follows the shorter arc between those orientations.
        let start = GrenadeState {
            kind: 3,
            thrower: 42,
            pos: [0, 0, 0],
            rot: encode_grenade_rot(Quat::IDENTITY),
            fuse_end: 900,
        };
        let end = GrenadeState {
            kind: 9,
            thrower: 43,
            pos: [1023, 512, -1024],
            rot: encode_grenade_rot(end_rotation),
            fuse_end: 1701,
        };

        assert_eq!(sample_at(start, end, 0.0), start);
        assert_eq!(sample_at(start, end, 1.0), end);
        let midpoint = sample_at(start, end, 0.5);
        assert_eq!(midpoint.pos, [512, 256, -512]);
        let expected_rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_6);
        let actual_rotation = decode_grenade_rot(midpoint.rot);
        let rotation_dot = actual_rotation.dot(expected_rotation);
        assert!(
            rotation_dot > 0.9999,
            "rotation dot {rotation_dot}, actual {actual_rotation:?}, expected {expected_rotation:?}"
        );
    }
}
