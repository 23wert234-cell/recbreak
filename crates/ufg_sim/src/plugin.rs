//! SPEC.md 1.7 — the simulation schedule. `SimPlugin { role }` adds the
//! `SimSet` systems in the chained `FixedUpdate` order. `SimRole::Server`
//! adds all sets, `SimRole::Client` only the predicted sets for the own
//! player, `SimRole::Sandbox` adds all sets inside the client App (1.14).
//!
//! The sets that exist from CORE-09 are Input, Gate, Move and Aim. The
//! sets Weapon, Projectiles, Damage, Mode, Ai and History arrive with the
//! M2 tasks and extend the chain then.
#![forbid(unsafe_code)]

use bevy::ecs::message::Message;
use bevy::prelude::*;

/// The input of one tick, as a Bevy message (SPEC.md 1.7). A wrapper
/// because `PlayerInput` lives in `ufg_core`, which has no Bevy.
#[derive(Message)]
pub struct PlayerInputMessage(pub PlayerInput);
use ufg_core::data::Player;
use ufg_core::input::{Buttons, PlayerInput};
use ufg_map::mapbin::MapBin;

use crate::aim::{AimState, step_aim, step_look};
use crate::doors::{Body, DoorSim, side_of, step_door, use_door};
use crate::movement::{
    MotorState, MoveInput, World, camera_position, capsule_height, step_lean, step_move,
};

/// The simulation role (SPEC.md 1.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimRole {
    Server,
    Client,
    Sandbox,
}

/// Adds the `SimSet` systems for one role (SPEC.md 1.7).
pub struct SimPlugin {
    pub role: SimRole,
}

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PlayerInputMessage>();
        app.init_resource::<ActiveInput>();
        // 1.7: all three roles run the sets that exist; the client runs
        // only the predicted ones, which today are all of them. The
        // remaining sets join the chain with the M2 tasks.
        app.add_systems(
            FixedUpdate,
            (input_set, gate_set, move_set, aim_set).chain(),
        );
    }
}

/// The input of the tick after the Gate set (1.7). The Input set fills it
/// from `ActionState<PlayerInput>`; bots write theirs in M2.
#[derive(Resource, Default)]
pub struct ActiveInput(pub PlayerInput);

/// The simulation state of one match (SPEC.md 1.7, 1.14): the world, the
/// doors, the bodies and the aim. One instance per App.
#[derive(Resource)]
pub struct MatchSim {
    pub map: MapBin,
    pub world: World,
    pub cfg: Player,
    /// Parallel to `map.doors`: a leaf door is a collider while closed.
    pub door_closed: Vec<bool>,
    pub door_sims: Vec<DoorSim>,
    /// Slot 0 is the player (1.14).
    pub player: MotorState,
    /// Slot 1 is the standing dummy without input, Team B (1.14). `None`
    /// on the server, where slot 1 is a bot from M2.
    pub dummy: Option<MotorState>,
    /// The player aim (4.6). The dummy has no aim.
    pub aim: AimState,
    /// The aim yaw of the dummy: the spawn yaw of its spawn point.
    pub dummy_yaw_deg: f32,
    /// 4.2 aiming factor; no weapon yet, so always 0.
    pub ads_t: f32,
    /// A weapon is in the hands: the mouse moves the barrel first (4.6).
    /// Always false until WPN-01.
    pub armed: bool,
    /// Gate: zero movement and fire while dead (1.7). Damage arrives in M2.
    pub dead: bool,
    /// 13.7 `noclip` (PLR-02): the own Body flies without collision.
    pub noclip: bool,
}

impl MatchSim {
    /// A match on `map` with the player at `start` (facing
    /// `start_yaw_deg`) and the sandbox dummy at `dummy_start` (1.14).
    /// Stamina is 100 (4.9 "starting at rest with 100 stamina").
    pub fn new(
        map: MapBin,
        cfg: Player,
        start: [f32; 3],
        start_yaw_deg: f32,
        dummy_start: Option<[f32; 3]>,
    ) -> Self {
        let door_closed: Vec<bool> = map.doors.iter().map(|d| d.leaf).collect();
        let door_sims = vec![DoorSim::new(); map.doors.len()];
        let world = World::from_mapbin(&map, &door_closed);
        let dummy = dummy_start.map(|p| MotorState::new(p, 100.0));
        MatchSim {
            map,
            world,
            cfg,
            door_closed,
            door_sims,
            player: MotorState::new(start, 100.0),
            dummy,
            dummy_yaw_deg: start_yaw_deg,
            aim: AimState {
                view_yaw_deg: start_yaw_deg,
                ..AimState::default()
            },
            ads_t: 0.0,
            armed: false,
            dead: false,
            noclip: false,
        }
    }

    /// Rebuilds the world after a door changed (12.1: the leaf is a
    /// kinematic collider only while closed).
    fn rebuild_world(&mut self) {
        self.world = World::from_mapbin(&self.map, &self.door_closed);
    }

    /// The door bodies for 12.1: a closing leaf that a Body blocks stays
    /// open.
    fn bodies(&self) -> Vec<Body> {
        let mut bodies = Vec::new();
        for motor in [&self.player, self.dummy.as_ref().unwrap_or(&self.player)] {
            bodies.push(Body {
                pos: motor.pos,
                radius: self.cfg.body.capsule_radius as f32,
                height: capsule_height(&self.cfg, motor.stance_t),
            });
        }
        bodies
    }
}

/// The unit of `look_dx/dy` (3.2): 0.005 degrees.
const UNIT_DEG: f32 = 0.005;
/// The tick length in seconds (1.6: 64 Hz).
const TICK_S: f32 = 1.0 / 64.0;
/// 13.7 `noclip` (PLR-02): the own Body flies at 6 m/s.
pub const NOCLIP_SPEED_MPS: f32 = 6.0;

/// 1.12: the forward vector of yaw and pitch, `(sin yaw · cos pitch,
/// sin pitch, −cos yaw · cos pitch)`.
pub fn forward_of(yaw_deg: f32, pitch_deg: f32) -> Vec3 {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    Vec3::new(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    )
}

/// Set 1, Input: the tick input (1.7). Clients send a
/// `PlayerInputMessage`; bots write theirs in M2. Without a new message
/// the last input stays.
pub fn input_set(mut messages: MessageReader<PlayerInputMessage>, mut active: ResMut<ActiveInput>) {
    for message in messages.read() {
        active.0 = message.0;
    }
}

/// Set 2, Gate: zero movement and fire while dead (1.7).
pub fn gate_set(mut active: ResMut<ActiveInput>, sim: Res<MatchSim>) {
    if sim.dead {
        active.0.move_x = 0;
        active.0.move_y = 0;
        active
            .0
            .buttons
            .clear(Buttons::FIRE | Buttons::JUMP | Buttons::SPRINT);
    }
}

/// Set 3, Move: movement, stance, lean, vault, stamina (1.7), plus the
/// door use and the door stepping (12.1).
pub fn move_set(active: Res<ActiveInput>, mut sim: ResMut<MatchSim>) {
    let view_yaw_deg = sim.aim.view_yaw_deg;
    let cam = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );

    // 12.1: USE is a press edge; the previous state lives on the motor.
    let use_pressed =
        active.0.buttons.has(Buttons::USE) && !sim.player.prev_buttons.has(Buttons::USE);

    let doors: Vec<ufg_map::mapbin::DoorBin> = sim.map.doors.clone();
    let mut world_changed = false;
    if use_pressed {
        for index in 0..doors.len() {
            if !doors[index].leaf {
                continue;
            }
            let side = side_of(&doors[index], cam);
            if use_door(
                &mut sim.door_sims[index],
                cam,
                view_yaw_deg,
                &doors[index],
                side,
            )
            .is_some()
            {
                world_changed = true;
            }
        }
    }

    let bodies = sim.bodies();
    for index in 0..doors.len() {
        if step_door(&mut sim.door_sims[index], &doors[index], &bodies).is_some() {
            world_changed = true;
        }
        sim.door_closed[index] = doors[index].leaf && !sim.door_sims[index].state.open;
    }

    if sim.noclip {
        // 13.7 `noclip` (PLR-02): fly at 6 m/s in the view direction,
        // without collision; again: off.
        let dir = forward_of(sim.aim.view_yaw_deg, sim.aim.view_pitch_deg);
        let step = (dir * (NOCLIP_SPEED_MPS * TICK_S)).to_array();
        for (p, s) in sim.player.pos.iter_mut().zip(step) {
            *p += s;
        }
        sim.player.vel = [0.0; 3];
        sim.player.grounded = false;
        sim.player.prev_buttons = active.0.buttons;
        sim.player.quantised_pos = ufg_core::quant::quantise_pos(sim.player.pos);
        sim.player.quantised_vel = ufg_core::quant::quantise_vel(sim.player.vel);
    } else {
        let move_input = MoveInput {
            input: &active.0,
            view_yaw_deg,
            ads_t: sim.ads_t,
            weapon_mass_kg: 0.0,
        };
        let stepped = step_move(&sim.player.clone(), &move_input, &sim.cfg, &sim.world);
        sim.player = step_lean(&stepped, &move_input, &sim.cfg, &sim.world);
    }
    if let Some(dummy) = sim.dummy.take() {
        let idle = PlayerInput {
            move_x: 0,
            move_y: 0,
            ..PlayerInput::default()
        };
        let dummy_input = MoveInput {
            input: &idle,
            view_yaw_deg: sim.dummy_yaw_deg,
            ads_t: 0.0,
            weapon_mass_kg: 0.0,
        };
        let stepped = step_move(&dummy, &dummy_input, &sim.cfg, &sim.world);
        sim.dummy = Some(step_lean(&stepped, &dummy_input, &sim.cfg, &sim.world));
    }

    if world_changed {
        sim.rebuild_world();
    }
}

/// Set 4, Aim: free aim, sway, recoil spring (1.7). The mouse delta of
/// the tick runs through [`step_aim`] (4.6).
pub fn aim_set(active: Res<ActiveInput>, mut sim: ResMut<MatchSim>) {
    let delta = [
        active.0.look_dx as f32 * UNIT_DEG,
        -(active.0.look_dy as f32) * UNIT_DEG,
    ];
    let step = if sim.armed { step_aim } else { step_look };
    sim.aim = step(&sim.aim, delta, sim.ads_t, TICK_S, &sim.cfg);
}
