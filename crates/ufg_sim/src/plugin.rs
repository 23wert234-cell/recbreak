//! SPEC.md 1.7 — the simulation schedule. `SimPlugin { role }` adds the
//! `SimSet` systems in the chained `FixedUpdate` order. `SimRole::Server`
//! adds all sets, `SimRole::Client` only the predicted sets for the own
//! player. The offline match (1.14) runs the client role inside the client
//! App.
//!
//! The sets Input, Gate, Move, Aim, Weapon and Projectiles exist from
//! M2. The sets Damage, Mode, Ai and History extend the chain further.
#![forbid(unsafe_code)]

use bevy::ecs::message::Message;
use bevy::prelude::*;

/// The input of one tick, as a Bevy message (SPEC.md 1.7). A wrapper
/// because `PlayerInput` lives in `ufg_core`, which has no Bevy.
#[derive(Message)]
pub struct PlayerInputMessage(pub PlayerInput);
use ufg_core::data::{AllData, Player};
use ufg_core::input::{Buttons, PlayerInput};
use ufg_core::rng;
use ufg_map::mapbin::MapBin;

use crate::aim::{
    AimState, SwayInput, WallRetraction, barrel_dir_deg, shoulder_point, step_aim, step_look,
    sway_deg, wall_retraction,
};
use crate::dmg::{Health, apply_damage, is_dead, regen, shot_damage, zone_factor};
use crate::doors::{Body, DoorSim, side_of, step_door, use_door};
use crate::grenade::{
    FRAG, Grenade, GrenadeBody, GrenadeBurst, SmokeCloud, flash_effects, frag_damage, step_grenade,
    step_smoke, throw_grenade,
};
use crate::history::{BodyHistorySample, HitboxCache, HitboxHistory, sample_from_boxes};
use crate::inventory::{GRENADE_NONE, GRENADE_SMOKE, Inventory};
use crate::melee::{MeleeBody, melee_attack};
use crate::movement::{
    MotorState, MoveInput, World, camera_position, capsule_height, step_lean, step_move,
};
use crate::projectile::{BodyHitboxes, Hit, Projectile, spawn_projectile, step_projectile};
use crate::shot::{
    RecoilState, apply_shot, cone_offsets, kick_multiplier, muzzle_position, shot_direction,
    shot_origin, step_recoil, weapon_pivot, zero_angles,
};
use crate::stress::Stress;
use crate::weapon::{Action, Held, WeaponInput, WeaponState, new_state, step_weapon};

/// The simulation role (SPEC.md 1.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimRole {
    Server,
    Client,
}

/// Named `FixedUpdate` chain for the simulation (SPEC.md 1.7).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimSet;

/// Adds the `SimSet` systems for one role (SPEC.md 1.7).
pub struct SimPlugin {
    pub role: SimRole,
}

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PlayerInputMessage>();
        app.init_resource::<ActiveInput>()
            .init_resource::<HitboxCache>();
        // 1.7: all three roles run the sets that exist; the client runs
        // only the predicted ones, which today are all of them. The
        // remaining sets join the chain with the M2 tasks.
        app.add_systems(
            FixedUpdate,
            (
                input_set,
                gate_set,
                move_set,
                aim_set,
                weapon_set,
                history_set,
                projectile_set,
            )
                .chain()
                .in_set(SimSet),
        );
        if self.role == SimRole::Client {
            app.add_systems(
                FixedUpdate,
                offline_respawn_set.after(projectile_set).in_set(SimSet),
            );
        }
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
    /// 4.2 aiming factor.
    pub ads_t: f32,
    /// A weapon is in the hands: the mouse moves the barrel first (4.6).
    pub armed: bool,
    /// Gate: zero movement and fire while dead (1.7).
    pub dead: bool,
    /// 13.7 `noclip` (PLR-02): the own Body flies without collision.
    pub noclip: bool,
    /// The data of the match: weapons, hitboxes, surfaces (1.14).
    pub data: AllData,
    /// 5.2: the carried guns and grenades.
    pub inv: Inventory,
    /// 5.3: the weapon state machine.
    pub weapon: WeaponState,
    /// The buttons of the previous tick, for the press edges (5.3).
    pub weapon_prev: Buttons,
    /// 5.5: projectiles in flight.
    pub projectiles: Vec<Projectile>,
    /// 5.8: grenades in flight.
    pub grenades: Vec<Grenade>,
    /// 5.8: smoke clouds in the world.
    pub clouds: Vec<SmokeCloud>,
    /// The positions of this tick's grenade bursts; the mode reads and
    /// clears them (12.5: the grenade into the pit).
    pub grenade_bursts: Vec<GrenadeBurst>,
    /// 5.4: the recoil spring.
    pub recoil: RecoilState,
    /// 5.4 Zero: the zero angle per weapon, computed at start-up.
    pub zeros: Vec<f32>,
    /// 5.5: the hits of this tick; the mode reads and clears them.
    pub hits: Vec<Hit>,
    /// 5.7: the health of both bodies; slot 0 is the player.
    pub health: [Health; 2],
    /// The tick counter (1.6).
    pub tick: u32,
    /// 1.9: the match seed. The server picks it at match start; the
    /// sandbox uses a fixed one.
    pub match_seed: u64,
    /// The projectile number of the match (1.9).
    pub projectile_counter: u32,
    /// 5.8: the tick FIRE went down with a grenade selected, so the
    /// release time is known.
    pub grenade_hold: Option<u32>,
    /// Where the sandbox starts the player: position and yaw (1.14).
    pub start: ([f32; 3], f32),
    /// The ticks of the deaths of the player and the dummy, while dead.
    pub died_at: [Option<u32>; 2],
    /// The gun that comes back into the hands after a throw (5.3).
    pub last_gun: Held,
    /// 5.8 flash: strength and the end tick of the effect on slot 0.
    pub flash: Option<(f32, u32)>,
    /// 4.6 weapon near walls: the wall check of the last tick, with the
    /// tilt carried between ticks (`tilt_t`).
    pub wall: WallRetraction,
    /// 5.3 Stress: the stress value of slot 0.
    pub stress: Stress,
    /// 3.5: the interpolation delay reported by this client's latest input
    /// packet, or zero for a bot/server-authored shot.
    pub shot_delay_ticks: f32,
    /// 3.5: fixed fifteen-capsule samples for every Body slot.
    pub hitbox_history: HitboxHistory,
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
        data: AllData,
        inv: Inventory,
    ) -> Self {
        let door_closed: Vec<bool> = map.doors.iter().map(|d| d.leaf).collect();
        let door_sims = vec![DoorSim::new(); map.doors.len()];
        let world = World::from_mapbin(&map, &door_closed);
        let dummy = dummy_start.map(|p| MotorState::new(p, 100.0));
        let zeros = zero_angles(&data);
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
            data,
            inv,
            weapon: new_state(Held::Primary),
            weapon_prev: Buttons(0),
            projectiles: Vec::new(),
            grenades: Vec::new(),
            clouds: Vec::new(),
            grenade_bursts: Vec::new(),
            recoil: RecoilState::default(),
            zeros,
            hits: Vec::new(),
            health: [Health::new(), Health::new()],
            tick: 0,
            // 1.9: the server picks the seed at match start; the sandbox
            // has no server, so a fixed one stands in.
            match_seed: 0x52_41_4E_47_55_46_47_30,
            projectile_counter: 0,
            grenade_hold: None,
            start: (start, start_yaw_deg),
            died_at: [None; 2],
            last_gun: Held::Primary,
            flash: None,
            wall: WallRetraction {
                can_fire: true,
                ..WallRetraction::default()
            },
            stress: Stress::new(),
            shot_delay_ticks: 0.0,
            hitbox_history: HitboxHistory::default(),
        }
    }

    /// 4.6: the barrel direction (yaw, pitch) in degrees for `aim`: view +
    /// offset + sway + recoil. The client passes its predicted aim, so the
    /// drawn weapon points where the next shot goes.
    pub fn barrel_deg(&self, aim: &AimState) -> [f32; 2] {
        let vel = self.player.vel;
        let sway = sway_deg(
            &SwayInput {
                match_seed: self.match_seed,
                slot: 0,
                tick: self.tick,
                ads_t: self.ads_t,
                stance_t: self.player.stance_t,
                speed_m_s: (vel[0] * vel[0] + vel[2] * vel[2]).sqrt(),
                stamina: self.player.stamina,
                stress: self.stress.value,
            },
            &self.cfg,
        );
        // `RecoilState` is pitch, yaw in 1/1024 degree (5.4).
        let recoil = [
            f32::from(self.recoil.x[1]) / 1024.0,
            f32::from(self.recoil.x[0]) / 1024.0,
        ];
        barrel_dir_deg(aim, sway, recoil, &self.cfg)
    }

    /// The mass of the held gun (4.7 movement speed); 0 without a gun
    /// in the hands.
    pub fn held_mass_kg(&self) -> f32 {
        match self.weapon.held {
            Held::Primary => self
                .data
                .weapons
                .get(self.inv.guns[0].weapon as usize)
                .map_or(0.0, |w| w.mass_kg) as f32,
            Held::Secondary => self
                .data
                .weapons
                .get(self.inv.guns[1].weapon as usize)
                .map_or(0.0, |w| w.mass_kg) as f32,
            _ => 0.0,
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

/// Set 3.5, History: record every living body at the tick after Weapon.
/// `projectile_set` then tests N−delay against these fixed samples. Recording
/// here also covers a zero-delay bot's current sample, including sub-tick shots
/// that were fired before this set ran.
pub fn history_set(mut sim: ResMut<MatchSim>, mut cache: ResMut<HitboxCache>) {
    let tick = sim.tick;
    let player_living = !is_dead(&sim.health[0]);
    let dummy_living = sim.dummy.as_ref().is_some_and(|_| !is_dead(&sim.health[1]));
    let motor = &sim.player;
    let aim_state = &sim.aim;
    let hitboxes = &sim.data.hitboxes;
    let player_sample = cached_sample(
        motor,
        aim_state,
        hitboxes,
        tick,
        player_living,
        0,
        &mut cache,
    );
    let dummy_sample = sim.dummy.as_ref().map(|dummy| {
        let aim = AimState {
            view_yaw_deg: sim.dummy_yaw_deg,
            ..AimState::default()
        };
        cached_sample(dummy, &aim, hitboxes, tick, dummy_living, 1, &mut cache)
    });
    sim.hitbox_history.record(0, player_sample);
    if let Some(sample) = dummy_sample {
        sim.hitbox_history.record(1, sample);
    }
}

fn cached_sample(
    motor: &MotorState,
    aim: &AimState,
    hb: &ufg_core::data::Hitboxes,
    tick: u32,
    living: bool,
    slot: usize,
    cache: &mut HitboxCache,
) -> BodyHistorySample {
    let Some(boxes) = cache.boxes_mut(slot, hb) else {
        return BodyHistorySample {
            tick,
            living: false,
            ..BodyHistorySample::default()
        };
    };
    crate::hitbox::fill_body_hitboxes(motor, aim, hb, boxes);
    sample_from_boxes(tick, living, boxes)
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
            weapon_mass_kg: sim.held_mass_kg(),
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

/// 5.3 table: the throw takes 0.45 s and the grenade leaves the hand at
/// 0.25 s (1.12: `round(0.25 · 64)` = 16 ticks).
const THROW_RELEASE_TICKS: u32 = 16;
const THROW_TICKS: u32 = 29;
/// 5.3 table: the melee hit lands 0.20 s after the start.
const MELEE_HIT_TICKS: u32 = 13;

/// Set 5, Weapon (1.7, 5.3): the weapon state machine, one shot per fired
/// round (5.4, 5.5), the ADS ramp (4.2) and the 5.8 grenade throw.
/// Damage lands in the Projectiles set.
pub fn weapon_set(active: Res<ActiveInput>, mut sim: ResMut<MatchSim>) {
    let sim = &mut *sim;
    let b = active.0.buttons;
    let prev = sim.weapon_prev;
    sim.weapon_prev = b;
    let select = match active.0.select {
        1 => Some(Held::Primary),
        2 => Some(Held::Secondary),
        3 => Some(Held::Knife),
        4 => Some(Held::GrenadeA),
        5 => Some(Held::GrenadeB),
        _ => None,
    };
    // An empty grenade slot cannot be drawn. After a throw the previous
    // weapon comes back (5.3 "Throw leaves to: Previous weapon").
    let mut select = select.filter(|h| !slot_empty(sim, *h));
    if matches!(sim.weapon.held, Held::Primary | Held::Secondary) {
        sim.last_gun = sim.weapon.held;
    }
    if select.is_none() && sim.weapon.action == Action::Ready && slot_empty(sim, sim.weapon.held) {
        select = Some(sim.last_gun);
    }
    let fire_press = b.has(Buttons::FIRE) && !prev.has(Buttons::FIRE);
    let knife_stab =
        fire_press && sim.weapon.held == Held::Knife && sim.weapon.action == Action::Ready;
    // 4.2: the weapon is in hand when a gun is held and not put away.
    let in_hand = matches!(sim.weapon.held, Held::Primary | Held::Secondary)
        && !matches!(sim.weapon.action, Action::Holster | Action::Draw);
    // 4.6 weapon near walls: the sphere cast of this tick, before the
    // weapon state machine sees the block; the tilt carries over.
    if in_hand {
        let muzzle_m = match sim.weapon.held {
            Held::Primary => sim
                .data
                .weapons
                .get(usize::from(sim.inv.guns[0].weapon))
                .map(|w| w.muzzle_m as f32),
            _ => sim
                .data
                .weapons
                .get(usize::from(sim.inv.guns[1].weapon))
                .map(|w| w.muzzle_m as f32),
        };
        match muzzle_m {
            Some(muzzle_m) => {
                let camera = camera_position(
                    sim.player.pos,
                    sim.player.stance_t,
                    sim.aim.view_yaw_deg,
                    sim.player.lean,
                    &sim.cfg,
                );
                let shoulder = shoulder_point(camera, sim.aim.view_yaw_deg);
                let barrel = sim.barrel_deg(&sim.aim);
                sim.wall = wall_retraction(
                    shoulder,
                    barrel,
                    muzzle_m,
                    &sim.world,
                    &sim.cfg,
                    sim.wall.tilt_t,
                    TICK_S,
                );
            }
            None => {
                sim.wall = WallRetraction {
                    can_fire: true,
                    ..Default::default()
                }
            }
        }
    } else {
        sim.wall = WallRetraction {
            can_fire: true,
            ..Default::default()
        };
    }
    // 5.3 Stress: the value falls by 0.12 per second, once per tick.
    sim.stress.decay(1);
    let input = WeaponInput {
        fire: b.has(Buttons::FIRE),
        fire_press,
        reload_press: b.has(Buttons::RELOAD) && !prev.has(Buttons::RELOAD),
        mag_check_press: b.has(Buttons::MAG_CHECK) && !prev.has(Buttons::MAG_CHECK),
        // 5.3: `MELEE`, or `FIRE` with the knife. A running attack ends
        // before the next one starts.
        melee_press: ((b.has(Buttons::MELEE) && !prev.has(Buttons::MELEE)) || knife_stab)
            && sim.weapon.action != Action::Melee,
        fire_mode_press: b.has(Buttons::FIRE_MODE) && !prev.has(Buttons::FIRE_MODE),
        select,
        sprint_press: b.has(Buttons::SPRINT) && !prev.has(Buttons::SPRINT),
        blocked: in_hand && !sim.wall.can_fire,
        stress: sim.stress.value,
    };
    let shots_before = sim.weapon.shots;
    let _ = step_weapon(&mut sim.weapon, &input, sim.tick, &mut sim.inv, &sim.data);
    if sim.weapon.shots > shots_before {
        fire_shot(sim);
    }
    grenade_throw(sim, b);
    melee_hit(sim);
    sim.armed = in_hand;
    let aim_time = match sim.weapon.held {
        Held::Primary => sim
            .data
            .weapons
            .get(sim.inv.guns[0].weapon as usize)
            .map_or(0.25, |w| w.aim_time as f32),
        Held::Secondary => sim
            .data
            .weapons
            .get(sim.inv.guns[1].weapon as usize)
            .map_or(0.25, |w| w.aim_time as f32),
        _ => 0.25,
    };
    let rate = TICK_S / aim_time.max(0.05);
    // 5.3 table: `ADS` stays allowed while firing, and while the pump of
    // the shotgun cycles; the bolt action leaves the sight.
    let bolt = matches!(sim.weapon.held, Held::Primary)
        && sim
            .data
            .weapons
            .get(sim.inv.guns[0].weapon as usize)
            .is_some_and(|w| w.class == "Bolt action");
    let may_aim = match sim.weapon.action {
        Action::Ready | Action::Firing => true,
        Action::Cycling => !bolt,
        _ => false,
    };
    let aiming = in_hand && b.has(Buttons::ADS) && may_aim;
    if aiming {
        sim.ads_t = (sim.ads_t + rate).min(1.0);
    } else {
        sim.ads_t = (sim.ads_t - rate).max(0.0);
    }
    // 5.4: the recoil spring returns toward the rest pose. Its angle turns
    // the barrel ([`MatchSim::barrel_deg`], 4.6), not the view: only the
    // climb share of `apply_shot` stays in the view.
    step_recoil(&mut sim.recoil, TICK_S as f64);
    sim.tick += 1;
}

/// One fired round (5.4 steps 2–4, 5.5): the cone of this weapon, the
/// zero angle, the muzzle and the recoil kick of the RECOIL stream.
fn fire_shot(sim: &mut MatchSim) {
    let slot = match sim.weapon.held {
        Held::Primary => 0usize,
        Held::Secondary => 1usize,
        _ => return,
    };
    let gun = sim.inv.guns[slot];
    let w = match sim.data.weapons.get(gun.weapon as usize) {
        Some(w) => w,
        None => return,
    };
    let counter = sim.weapon.shots - 1;
    let offsets = cone_offsets(w, sim.ads_t, sim.match_seed, slot as u32, counter);
    let camera = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    // 4.6: the shot leaves the drawn muzzle along the barrel, which is
    // view + offset + sway + recoil, plus the zero angle (5.4).
    let gun_dir = sim.barrel_deg(&sim.aim);
    let pivot = weapon_pivot(camera, sim.aim.view_yaw_deg, sim.ads_t);
    let barrel = [gun_dir[0], gun_dir[1] + sim.zeros[gun.weapon as usize]];
    // 4.6: the muzzle moves back along the barrel by the blocked length.
    let mut muzzle = muzzle_position(pivot, gun_dir, w.muzzle_m as f32);
    let retract = sim.wall.retracted_m;
    if retract > 0.0 {
        let back = forward_of(barrel[0], barrel[1]);
        for i in 0..3 {
            muzzle[i] -= back[i] * retract;
        }
    }
    let origin = shot_origin(camera, muzzle, &sim.world);
    let speed = w.muzzle_speed as f32;
    for offset in offsets {
        let dir = shot_direction(barrel, offset);
        let net_id = sim.projectile_counter;
        sim.projectile_counter = sim.projectile_counter.wrapping_add(1);
        spawn_projectile(
            &mut sim.projectiles,
            Projectile {
                pos: origin,
                vel: [dir[0] * speed, dir[1] * speed, dir[2] * speed],
                drag_k: w.drag_k,
                damage: w.damage as f32,
                penetration: w.penetration as f32,
                initial_penetration: w.penetration as f32,
                net_id,
                delay_ticks: sim.shot_delay_ticks,
                shooter: 0,
                weapon: gun.weapon,
                travelled: 0.0,
                penetrations: 0,
                alive: true,
            },
        );
    }
    // 5.4: the kick of this shot. `r` is uniform in −1..1 from the
    // RECOIL stream; the stance multiplier is 5.4 "Crouched and still".
    let speed =
        (sim.player.vel[0] * sim.player.vel[0] + sim.player.vel[2] * sim.player.vel[2]).sqrt();
    let mult = kick_multiplier(sim.player.stance_t, speed);
    let draws = rng::draw_u32(sim.match_seed, 2, 0, counter, 1);
    let unit = (draws[0] >> 8) as f32 / 16777216.0;
    let r = unit * 2.0 - 1.0;
    let mut view = [sim.aim.view_yaw_deg, sim.aim.view_pitch_deg];
    apply_shot(&mut sim.recoil, w, r, mult, &mut view);
    sim.aim.view_yaw_deg = view[0];
    sim.aim.view_pitch_deg = view[1];
}

/// The grenade slot of a held item.
fn grenade_slot(held: Held) -> Option<usize> {
    match held {
        Held::GrenadeA => Some(0),
        Held::GrenadeB => Some(1),
        _ => None,
    }
}

/// True for a grenade slot without a grenade.
fn slot_empty(sim: &MatchSim, held: Held) -> bool {
    grenade_slot(held).is_some_and(|slot| sim.inv.grenades[slot] == GRENADE_NONE)
}

/// 5.3 and 5.8: `FIRE` pressed makes the grenade ready, released starts the
/// throw; the grenade leaves the hand 0.25 s later. With `ADS` held the
/// throw is underhand.
fn grenade_throw(sim: &mut MatchSim, buttons: Buttons) {
    let Some(slot) = grenade_slot(sim.weapon.held) else {
        sim.grenade_hold = None;
        return;
    };
    let kind = sim.inv.grenades[slot];
    if kind == GRENADE_NONE {
        sim.grenade_hold = None;
        return;
    }
    if sim.weapon.action == Action::Ready {
        if buttons.has(Buttons::FIRE) {
            sim.grenade_hold.get_or_insert(sim.tick);
        } else if sim.grenade_hold.take().is_some() {
            sim.weapon.action = Action::Throw;
            sim.weapon.action_start = sim.tick;
            sim.weapon.action_ticks = THROW_TICKS as u16;
        }
        return;
    }
    sim.grenade_hold = None;
    if sim.weapon.action != Action::Throw
        || sim.tick.saturating_sub(sim.weapon.action_start) < THROW_RELEASE_TICKS
    {
        return;
    }
    let camera = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    let dir = forward_of(sim.aim.view_yaw_deg, sim.aim.view_pitch_deg).to_array();
    sim.grenades.push(throw_grenade(
        &sim.world,
        kind,
        camera,
        dir,
        buttons.has(Buttons::ADS),
    ));
    sim.inv.grenades[slot] = GRENADE_NONE;
}

/// 5.9: the melee hit lands 0.20 s after the start (5.3 table), against the
/// sandbox dummy, the only other body here.
fn melee_hit(sim: &mut MatchSim) {
    if sim.weapon.action != Action::Melee
        || sim.tick.saturating_sub(sim.weapon.action_start) != MELEE_HIT_TICKS
        || is_dead(&sim.health[1])
    {
        return;
    }
    let Some(dummy) = &sim.dummy else {
        return;
    };
    // Body space: the body at the origin with yaw 0 ([`MeleeBody`]).
    let mut at_origin = dummy.clone();
    at_origin.pos = [0.0; 3];
    let capsules =
        crate::hitbox::body_hitboxes(&at_origin, &AimState::default(), &sim.data.hitboxes);
    let camera = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    let dir = forward_of(sim.aim.view_yaw_deg, sim.aim.view_pitch_deg).to_array();
    let bodies = [MeleeBody {
        slot: 1,
        capsules: &capsules,
        yaw_deg: sim.dummy_yaw_deg,
        pos: dummy.pos,
    }];
    let knife = sim.weapon.held == Held::Knife;
    if let Some(hit) = melee_attack(&sim.world, camera, dir, &bodies, knife) {
        sim.health[1] = apply_damage(&sim.health[1], hit.damage, sim.tick);
    }
}

/// 1.14: "Damage and death work; both return after 2 s."
pub const OFFLINE_RESPAWN_TICKS: u32 = 128;

/// 1.14: health comes back (5.7), and the player and the dummy return.
pub fn offline_respawn_set(mut sim: ResMut<MatchSim>) {
    let sim = &mut *sim;
    let tick = sim.tick;
    let mut back = [false; 2];
    for (body, returns) in back.iter_mut().enumerate() {
        let health = &mut sim.health[body];
        if is_dead(health) {
            let died = *sim.died_at[body].get_or_insert(tick);
            *returns = tick.saturating_sub(died) >= OFFLINE_RESPAWN_TICKS;
            continue;
        }
        sim.died_at[body] = None;
        // `regen` counts from the start of the regeneration; the gain of
        // this tick is the step since the tick before.
        let n = tick.saturating_sub(health.last_damage_tick);
        let empty = Health { hp: 0.0, ..*health };
        let gain = regen(&empty, n, true).hp - regen(&empty, n.saturating_sub(1), true).hp;
        health.hp = (health.hp + gain).min(Health::new().hp);
    }
    for (body, returns) in back.into_iter().enumerate() {
        if returns {
            sim.health[body] = Health::new();
            sim.died_at[body] = None;
        }
    }
    if !back[0] {
        return;
    }
    let (pos, yaw) = sim.start;
    sim.player = MotorState::new(pos, 100.0);
    sim.aim = AimState {
        view_yaw_deg: yaw,
        ..AimState::default()
    };
    sim.weapon = WeaponState {
        shots: sim.weapon.shots,
        ..new_state(sim.last_gun)
    };
    sim.recoil = RecoilState::default();
    sim.ads_t = 0.0;
    sim.flash = None;
    // 5.3 Stress: the stress falls away when the player returns.
    sim.stress = Stress::new();
    sim.wall = WallRetraction {
        can_fire: true,
        ..Default::default()
    };
    sim.dead = false;
}

/// Set 6, Projectiles (1.7, 5.5): the projectiles in flight against the
/// `World` and the hitboxes, the grenade steps with their 5.8 effects
/// and the 5.8 smoke. The hits of the tick stay on `MatchSim::hits` for
/// the mode (12.5: the target plates).
pub fn projectile_set(mut sim: ResMut<MatchSim>, mut cache: ResMut<HitboxCache>) {
    let sim = &mut *sim;
    let history = &mut sim.hitbox_history;
    // The hits and bursts are those of this tick only.
    sim.hits.clear();
    // 5.8 grenades.
    let mut bursts: Vec<GrenadeBurst> = Vec::new();
    for g in sim.grenades.iter_mut() {
        if let Some(b) = step_grenade(g, &sim.world) {
            bursts.push(b);
        }
    }
    sim.grenades.retain(|g| g.alive);
    step_smoke(&mut sim.clouds);
    for b in &bursts {
        // 5.3 Stress: an explosion raises the stress of slot 0 by
        // `0.6 · sat(1 − distance / 15 m)` from the burst.
        if b.kind == FRAG {
            let dx = b.pos[0] - sim.player.pos[0];
            let dy = b.pos[1] - sim.player.pos[1];
            let dz = b.pos[2] - sim.player.pos[2];
            sim.stress.explosion((dx * dx + dy * dy + dz * dz).sqrt());
        }
        let mut bodies: Vec<GrenadeBody> = Vec::new();
        bodies.push(GrenadeBody {
            slot: 0,
            pos: sim.player.pos,
            yaw_deg: sim.aim.view_yaw_deg,
            team: 0,
            living: !is_dead(&sim.health[0]),
        });
        if let Some(d) = &sim.dummy {
            bodies.push(GrenadeBody {
                slot: 1,
                pos: d.pos,
                yaw_deg: sim.dummy_yaw_deg,
                team: 1,
                living: !is_dead(&sim.health[1]),
            });
        }
        // 5.7 friendly fire: the thrower always takes damage; on this
        // map only two bodies exist and both throw, so 1.0 stands in.
        for d in frag_damage(b, &bodies, &sim.world, &sim.data.hitboxes, 0, 1.0) {
            let before = sim.health[d.slot as usize].hp;
            sim.health[d.slot as usize] =
                apply_damage(&sim.health[d.slot as usize], d.damage, sim.tick);
            // 5.3 Stress: slot 0 taking damage raises the stress.
            if d.slot == 0 && sim.health[0].hp < before {
                sim.stress.took_damage();
            }
        }
        for f in flash_effects(b, &bodies, &sim.world) {
            if f.slot == 0 {
                sim.flash = Some((f.strength, sim.tick + f.duration_ticks));
            }
        }
        if b.kind == GRENADE_SMOKE {
            sim.clouds.push(SmokeCloud {
                pos: b.pos,
                age_ticks: 0,
            });
        }
    }
    sim.grenade_bursts = bursts;

    // 3.5: world geometry and doors stay in the present, while each player
    // body is interpolated at N−delay. Dead/absent/out-of-ring bodies have no
    // pose here; a projectile's own Body slot is never added to its targets.
    let hb = &sim.data.hitboxes;
    let mut hits: Vec<Hit> = Vec::new();
    for p in sim.projectiles.iter_mut() {
        if !p.alive {
            continue;
        }
        let target_tick = (sim.tick as f32) - p.delay_ticks.max(0.0);
        let mut present = [false; crate::history::BODY_SLOTS];
        for (slot, present_slot) in present.iter_mut().enumerate() {
            if Some(slot as u32) == Some(p.shooter) {
                continue;
            }
            let Some(pose) = history.pose_at(slot, target_tick) else {
                continue;
            };
            let Some(boxes_for_target) = cache.boxes_mut(slot, hb) else {
                continue;
            };
            pose.write_to(boxes_for_target);
            *present_slot = true;
        }

        // All targets for this projectile are complete before its immutable
        // capsule slices are borrowed. The named cache supplies zone names and
        // numeric geometry without any per-projectile heap allocation.
        let empty: &[ufg_core::data::Capsule] = &[];
        let bodies: [BodyHitboxes<'_>; crate::history::BODY_SLOTS] =
            std::array::from_fn(|slot| BodyHitboxes {
                slot: slot as u32,
                capsules: if present[slot] {
                    cache.capsules(slot).unwrap_or(empty)
                } else {
                    empty
                },
            });
        let p_hits = step_projectile(
            p,
            TICK_S,
            Some(&sim.world),
            &bodies,
            sim.match_seed,
            &sim.data.surfaces,
        );
        // 5.5 Damage: at most once per projectile, at the highest zone
        // factor along its path.
        let mut best: Option<(u32, f64)> = None;
        for h in &p_hits {
            if let Hit::Hitbox { slot, capsule, .. } = h {
                let factor = zone_factor(hb, capsule);
                match best {
                    Some((s, f)) if s == *slot && f >= factor => {}
                    _ => best = Some((*slot, factor)),
                }
            }
        }
        if let Some((slot, factor)) = best
            && let Some(w) = sim.data.weapons.get(p.weapon as usize)
        {
            let speed = (p.vel[0] * p.vel[0] + p.vel[1] * p.vel[1] + p.vel[2] * p.vel[2]).sqrt();
            let dmg = shot_damage(w, factor, speed as f64, p.penetrations > 0);
            sim.health[slot as usize] =
                apply_damage(&sim.health[slot as usize], dmg as f32, sim.tick);
        }
        hits.extend(p_hits);
    }
    sim.projectiles.retain(|p| p.alive);
    sim.hits.extend(hits);
    sim.dead = is_dead(&sim.health[0]);
}
