//! Camera placement (SPEC.md 4.7) and body camera motion (SPEC.md 4.8).
//!
//! The view camera is computed every rendered frame after interpolation:
//! the interpolated [`MotorState`] plus the latest predicted [`AimState`],
//! with mouse input not yet consumed by a tick applied through
//! [`ufg_sim::aim::step_aim`] so the movement shows in the same frame.
//! Position is the body position plus camera height, forward offset, lean
//! offset and the motion offset of 4.8. Rotation is view yaw and pitch,
//! roll from lean and the motion rotation of 4.8, with a critically damped
//! turn-lag spring.
//!
//! Every motion layer is multiplied by the `camera_motion` setting
//! (0..1, default 1) and by `lerp(1, ads_motion_multiplier, ads_t)`.
#![forbid(unsafe_code)]

use crate::viewmodel::Sight;
use bevy::prelude::*;
use ufg_core::data::{Camera, Player};
use ufg_sim::aim::AimState;
use ufg_sim::movement::MotorState;

/// Mouse counts to degrees (SPEC.md 13.4): `0.022 × sensitivity`.
pub const DEG_PER_COUNT: f32 = 0.022;
/// The default mouse sensitivity (SPEC.md 13.4).
pub const DEFAULT_SENSITIVITY: f32 = 5.0;

/// The settings of 13.4 that the view uses. UI-03 saves them; until then
/// the console commands `fov` and `sensitivity` change them.
#[derive(Resource)]
pub struct CameraSettings {
    /// SPEC.md 4.8: 0..1, default 1.
    pub camera_motion: f32,
    /// Horizontal field of view on screen in degrees (6.3).
    pub fov_deg: f32,
    /// Mouse sensitivity (13.4).
    pub sensitivity: f32,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            camera_motion: 1.0,
            fov_deg: crate::lens::DEFAULT_FOV_DEG,
            sensitivity: DEFAULT_SENSITIVITY,
        }
    }
}

/// 13.4 "Sensitivity while aiming, scope": the defaults.
pub const AIMING_SENSITIVITY: f32 = 0.8;
pub const SCOPE_SENSITIVITY: f32 = 0.5;

/// The mouse sensitivity for the view as it is now (13.4): the setting,
/// times the aiming or scope factor as far as the weapon is raised.
pub fn look_sensitivity(settings: &CameraSettings, player: &ViewPlayer) -> f32 {
    let factor = match player.sight {
        Some(Sight::Scope4 | Sight::Scope6) => SCOPE_SENSITIVITY,
        _ => AIMING_SENSITIVITY,
    };
    settings.sensitivity * lerp_f(1.0, factor, clamp01(player.ads_t))
}

/// The parsed `data/player.ron` and `data/camera.ron` the placement uses
/// (SPEC.md 4.7). Empty until [`super::load_view_data`] fills it.
#[derive(Resource, Default)]
pub struct ViewData {
    pub player: Option<Player>,
    pub camera: Option<Camera>,
    pub ready: bool,
}

/// The local view state the camera reads (SPEC.md 4.7 step 1). The
/// simulation itself is wired in by CORE-09; until then the default is
/// an idle body at the origin.
#[derive(Resource)]
pub struct ViewPlayer {
    pub motor: MotorState,
    pub aim: AimState,
    pub ads_t: f32,
    /// A weapon is in the hands: the mouse moves the barrel first (4.6).
    pub armed: bool,
    /// The sight of the held gun, for the zoom (6.3).
    pub sight: Option<Sight>,
    pub dead: bool,
    pub dead_pos: Vec3,
    pub dead_vel: f32,
}

impl Default for ViewPlayer {
    fn default() -> Self {
        Self {
            motor: MotorState::new([0.0, 0.0, 0.0], 100.0),
            aim: AimState::default(),
            ads_t: 0.0,
            armed: false,
            sight: None,
            dead: false,
            dead_pos: Vec3::ZERO,
            dead_vel: 0.0,
        }
    }
}

/// Persistent state of the motion layers (SPEC.md 4.8) and the step
/// smoothing of 4.7. One instance per rendered client.
#[derive(Resource, Default)]
pub struct CameraMotion {
    pub step_phase: f32,
    pub step_offset: f32,
    pub grounded_streak: u32,
    pub prev_height: f32,
    pub breath_t: f32,
    pub lag_yaw: f32,
    pub lag_yaw_v: f32,
    pub lag_pitch: f32,
    pub lag_pitch_v: f32,
    pub wob_pitch: f32,
    pub wob_pitch_v: f32,
    pub wob_roll: f32,
    pub wob_roll_v: f32,
    pub wob_pos: f32,
    pub wob_pos_v: f32,
    pub prev_vel: [f32; 3],
}

/// The result of [`view_placement`]: where the view camera goes.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewPlacement {
    pub position: Vec3,
    pub rotation: Quat,
}

pub fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// The scale every motion layer is multiplied by (SPEC.md 4.8): the
/// `camera_motion` setting times `lerp(1, ads_motion_multiplier, ads_t)`.
pub fn motion_scale(camera_motion: f32, ads_t: f32, cam: &Camera) -> f32 {
    clamp01(camera_motion) * lerp_f(1.0, cam.ads_motion_multiplier as f32, ads_t)
}

/// The camera height for `stance_t` plus the smoothed step offset
/// (SPEC.md 4.7): a grounded change of more than 0.05 m between two
/// grounded ticks pushes `step_offset` with the opposite sign, limited
/// to ±0.35 m, decaying with `exp(−dt/0.08 s)`.
pub fn step_smoothing(motion: &mut CameraMotion, motor: &MotorState, cfg: &Player, dt: f32) -> f32 {
    let stand = cfg.body.camera_height_stand as f32;
    let crouch = cfg.body.camera_height_crouch as f32;
    let height = lerp_f(stand, crouch, motor.stance_t);

    if motor.grounded {
        motion.grounded_streak += 1;
    } else {
        motion.grounded_streak = 0;
    }
    let change = motor.pos[1] - motion.prev_height;
    if motion.grounded_streak >= 2 && change.abs() > 0.05 {
        motion.step_offset -= change;
        motion.step_offset = motion.step_offset.clamp(-0.35, 0.35);
    }
    motion.prev_height = motor.pos[1];

    motion.step_offset *= (-dt / 0.08_f32).exp();
    height + motion.step_offset
}

/// 4.8 Steps and Sprint: the phase advances by the travelled distance
/// over `cycle_distance`; the offsets are the spec values scaled by the
/// speed over the walk speed, ×1.9 while sprinting, plus the sprint
/// extra yaw. Returns `(vertical_m, sideways_m, roll_deg, pitch_deg, yaw_deg)`.
pub fn steps_layer(
    motion: &mut CameraMotion,
    motor: &MotorState,
    cfg: &Player,
    cam: &Camera,
    dt: f32,
    scale: f32,
) -> (f32, f32, f32, f32, f32) {
    let vel = [motor.vel[0], 0.0, motor.vel[2]];
    let speed = Vec3::from(vel).length().min(cam.steps.speed_limit as f32);
    motion.step_phase += speed * dt / (cam.steps.cycle_distance as f32);
    let phase = motion.step_phase * std::f32::consts::TAU;
    let sin = phase.sin();
    let sin2 = (2.0 * phase).sin();

    let sprint = motor.sprinting && motor.grounded;
    let amp = if sprint {
        cam.steps.sprint_multiplier as f32
    } else {
        1.0
    };
    let walk = cfg.movement.walk as f32;
    let speed_factor = speed / walk;

    let vertical = -(cam.steps.vertical_amplitude as f32) * sin.abs() * speed_factor * amp;
    let sideways = (cam.steps.sideways_amplitude as f32) * sin * speed_factor * amp;
    let roll = (cam.steps.roll_deg as f32) * sin * amp;
    let pitch = (cam.steps.pitch_deg as f32) * sin2 * amp;
    // Sprint: step values ×1.9, extra yaw `1.1°·sin φ` — no speed factor.
    let extra_yaw = if sprint {
        (cam.steps.sprint_extra_yaw_deg as f32) * sin
    } else {
        0.0
    };
    (
        vertical * scale,
        sideways * scale,
        roll * scale,
        pitch * scale,
        extra_yaw * scale,
    )
}

/// 4.8 Breathing: a pitch sway; tired (stamina 0) uses the tired values.
pub fn breathing_layer(
    motion: &mut CameraMotion,
    motor: &MotorState,
    cam: &Camera,
    dt: f32,
    scale: f32,
) -> f32 {
    motion.breath_t += dt;
    let tired = motor.stamina <= 0.0;
    let amp = if tired {
        cam.breathing.tired_pitch_deg as f32
    } else {
        cam.breathing.pitch_deg as f32
    };
    let freq = if tired {
        cam.breathing.tired_frequency_hz as f32
    } else {
        cam.breathing.frequency_hz as f32
    };
    let phase = motion.breath_t * freq * std::f32::consts::TAU;
    amp * phase.sin() * scale
}

/// Integrate one spring step toward `target` (`x'' = -ω²(x - target) -
/// 2ζω x'`) with substeps of at most `H_MAX` seconds. A single explicit
/// step is unstable once `ω·dt` passes 2; long frames (dt spikes) would
/// blow the velocity up until it overflows and `inf - inf` turns the
/// whole rotation into NaN. The clamp on the output bounds the position
/// but not the velocity, so the substeps keep the velocity finite too.
const H_MAX: f32 = 1.0 / 128.0;

fn spring_step(x: &mut f32, v: &mut f32, omega: f32, zeta: f32, target: f32, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    let n = ((dt / H_MAX).ceil() as usize).clamp(1, 512);
    let h = dt / (n as f32);
    for _ in 0..n {
        *v += (-omega * omega * (*x - target) - 2.0 * zeta * omega * *v) * h;
        *x += *v * h;
    }
}

/// Same step, with a constant drive term (the mount wobble springs).
fn spring_step_driven(x: &mut f32, v: &mut f32, omega: f32, zeta: f32, drive: f32, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    let n = ((dt / H_MAX).ceil() as usize).clamp(1, 512);
    let h = dt / (n as f32);
    for _ in 0..n {
        *v += (-omega * omega * *x - 2.0 * zeta * omega * *v + drive) * h;
        *x += *v * h;
    }
}

/// 4.8 Turn lag: the camera rotation follows the view rotation through
/// a critically damped spring (`ω²` restoring, `2ω` damping), the lag
/// limited to `max_lag_deg`. Returns the lagged `(yaw_deg, pitch_deg)`.
pub fn turn_lag(
    motion: &mut CameraMotion,
    target_yaw: f32,
    target_pitch: f32,
    cam: &Camera,
    dt: f32,
    scale: f32,
) -> (f32, f32) {
    let omega = cam.turn_lag.omega as f32;
    let max = cam.turn_lag.max_lag_deg as f32;
    spring_step(
        &mut motion.lag_yaw,
        &mut motion.lag_yaw_v,
        omega,
        1.0,
        target_yaw,
        dt,
    );
    spring_step(
        &mut motion.lag_pitch,
        &mut motion.lag_pitch_v,
        omega,
        1.0,
        target_pitch,
        dt,
    );
    // The lag is a motion layer: 0 % removes it completely.
    motion.lag_yaw = target_yaw + (motion.lag_yaw - target_yaw).clamp(-max, max) * scale;
    motion.lag_pitch = target_pitch + (motion.lag_pitch - target_pitch).clamp(-max, max) * scale;
    (motion.lag_yaw, motion.lag_pitch)
}

/// 4.8 Mount wobble: springs (`ω`, `ζ`) driven by the body acceleration.
/// Pitch follows the forward acceleration, roll the sideways one, the
/// position the vertical one. Rotations clamp to `max_deg`, the offset
/// to `max_mm`.
pub fn mount_wobble(
    motion: &mut CameraMotion,
    motor: &MotorState,
    cam: &Camera,
    dt: f32,
    scale: f32,
) -> (f32, f32, f32) {
    if dt <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let omega = cam.mount_wobble.omega as f32;
    let zeta = cam.mount_wobble.zeta as f32;
    let max_deg = cam.mount_wobble.max_deg as f32;
    let max_mm = (cam.mount_wobble.max_mm as f32) / 1000.0;

    let accel = [
        (motor.vel[0] - motion.prev_vel[0]) / dt,
        (motor.vel[1] - motion.prev_vel[1]) / dt,
        (motor.vel[2] - motion.prev_vel[2]) / dt,
    ];
    motion.prev_vel = motor.vel;

    // The forward direction in the horizontal plane.
    let yaw = Vec3::from([motor.vel[0], 0.0, motor.vel[2]]);
    let forward = if yaw.length_squared() > 1e-8 {
        yaw.normalize()
    } else {
        Vec3::NEG_Z
    };
    let right = Vec3::new(forward.z, 0.0, -forward.x);

    let drive = [
        accel[0] * forward.x + accel[2] * forward.z, // forward accel drives pitch
        accel[0] * right.x + accel[2] * right.z,     // sideways accel drives roll
        accel[1],                                    // vertical accel drives the offset
    ];
    let springs = [
        (&mut motion.wob_pitch, &mut motion.wob_pitch_v),
        (&mut motion.wob_roll, &mut motion.wob_roll_v),
        (&mut motion.wob_pos, &mut motion.wob_pos_v),
    ];
    for (i, (x, v)) in springs.into_iter().enumerate() {
        spring_step_driven(x, v, omega, zeta, drive[i], dt);
    }
    (
        motion.wob_pitch.clamp(-max_deg, max_deg) * scale,
        motion.wob_roll.clamp(-max_deg, max_deg) * scale,
        motion.wob_pos.clamp(-max_mm, max_mm) * scale,
    )
}

/// A shot impulse (4.8 Shot): `pitch_deg_per_s` times the weapon kick
/// over `kick_divisor_deg` into pitch, `roll_deg_per_s` into roll.
pub fn push_shot(motion: &mut CameraMotion, kick_deg: f32, cam: &Camera) {
    let k = kick_deg / (cam.shot.kick_divisor_deg as f32);
    motion.wob_pitch_v += (cam.shot.pitch_deg_per_s as f32) * k;
    motion.wob_roll_v += (cam.shot.roll_deg_per_s as f32) * k;
}

/// A landing impulse (4.8 Landing): `mm_per_m_per_s` into the position
/// and `deg_per_m_per_s` into the roll spring per m/s of impact speed.
pub fn push_landing(motion: &mut CameraMotion, impact_m_per_s: f32, cam: &Camera) {
    motion.wob_pos_v += (cam.landing.mm_per_m_per_s as f32) * impact_m_per_s / 1000.0;
    motion.wob_roll_v += (cam.landing.deg_per_m_per_s as f32) * impact_m_per_s;
}

/// An explosion impulse (4.8 Explosion): `deg_per_s` times
/// `sat(1 − distance / radius)` into pitch.
pub fn push_explosion(motion: &mut CameraMotion, distance_m: f32, cam: &Camera) {
    let sat = (1.0 - distance_m / (cam.explosion.radius as f32)).clamp(0.0, 1.0);
    motion.wob_pitch_v += (cam.explosion.deg_per_s as f32) * sat;
}

/// A hit impulse (4.8 Hit): `deg_per_s` away from the shot, split over
/// pitch and roll by the horizontal direction.
pub fn push_hit(motion: &mut CameraMotion, away_dir: Vec3, cam: &Camera) {
    let deg = cam.hit.deg_per_s as f32;
    let flat = Vec3::new(away_dir.x, 0.0, away_dir.z);
    let len = flat.length();
    if len <= 1e-8 {
        return;
    }
    let dir = flat / len;
    motion.wob_pitch_v += deg * dir.z;
    motion.wob_roll_v += deg * dir.x;
}

/// 4.8 Death: the camera detaches and falls with gravity until the
/// respawn resets it. Returns the detached position.
pub fn dead_camera(player: &mut ViewPlayer, cfg: &Player, dt: f32) -> Vec3 {
    player.dead_vel -= (cfg.movement.gravity as f32) * dt;
    player.dead_pos += Vec3::Y * player.dead_vel * dt;
    player.dead_pos
}

/// The full placement of the view camera for one rendered frame
/// (SPEC.md 4.7 + 4.8). `dt` is the frame time in seconds.
pub fn view_placement(
    player: &mut ViewPlayer,
    motion: &mut CameraMotion,
    cfg: &Player,
    cam: &Camera,
    camera_motion: f32,
    dt: f32,
) -> ViewPlacement {
    let scale = motion_scale(camera_motion, player.ads_t, cam);
    let motor = &player.motor;

    if player.dead {
        let pos = dead_camera(player, cfg, dt);
        return ViewPlacement {
            position: pos,
            rotation: Quat::IDENTITY,
        };
    }

    // 4.7 step smoothing + 4.8 motion layers.
    let height = step_smoothing(motion, motor, cfg, dt);
    let (step_v, step_s, step_roll, step_pitch, extra_yaw) =
        steps_layer(motion, motor, cfg, cam, dt, scale);
    let breath = breathing_layer(motion, motor, cam, dt, scale);
    let (wob_pitch, wob_roll, wob_pos) = mount_wobble(motion, motor, cam, dt, scale);

    // Rotation: view angles plus motion, then the turn-lag spring. The
    // lag is a motion layer: scaled by `camera_motion` and the ADS factor
    // like every other layer (4.8).
    let aim = &player.aim;
    let target_yaw = aim.view_yaw_deg + extra_yaw;
    let target_pitch = aim.view_pitch_deg + step_pitch + breath + wob_pitch;
    let (lag_yaw, lag_pitch) = turn_lag(motion, target_yaw, target_pitch, cam, dt, scale);
    let yaw = target_yaw + (lag_yaw - target_yaw) * scale;
    let pitch = target_pitch + (lag_pitch - target_pitch) * scale;
    let roll = (cfg.lean.camera_roll_deg as f32) * motor.lean + step_roll + wob_roll;

    // Position: body + height + forward offset + lean offset + motion.
    let y_rot = Quat::from_rotation_y(-yaw.to_radians());
    let forward = y_rot * Vec3::NEG_Z;
    let right = y_rot * Vec3::X;
    let position = Vec3::from(motor.pos)
        + Vec3::Y * (height + step_v + wob_pos)
        + right * step_s
        + Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero()
            * (cfg.body.camera_forward_offset as f32)
        + right * ((cfg.lean.camera_offset_sideways as f32) * motor.lean)
        + Vec3::Y * (-(cfg.lean.camera_offset_down as f32) * motor.lean.abs());

    ViewPlacement {
        position,
        rotation: y_rot
            * Quat::from_rotation_x(pitch.to_radians())
            * Quat::from_rotation_z(-roll.to_radians()),
    }
}
