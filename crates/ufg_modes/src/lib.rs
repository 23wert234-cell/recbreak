//! ufg_modes — game mode rules, including Zombies rules (SPEC.md 1.1).
//! The `range` mode (12.5) drives the target plates, the weapon racks, the
//! grenade pit and the tutorial prompts (13.3) from the tick.
#![forbid(unsafe_code)]

pub mod range;

/// The mode identity (10.1, 10.4 table, 12.5, 11).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModeId {
    Tdm,
    Ffa,
    Gun,
    Bomb,
    Range,
    Zombies,
}

/// The mode name on the command line (1.13 `--mode <id>`) and in save files.
impl std::str::FromStr for ModeId {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "tdm" => Ok(Self::Tdm),
            "ffa" => Ok(Self::Ffa),
            "gun" => Ok(Self::Gun),
            "bomb" => Ok(Self::Bomb),
            "range" => Ok(Self::Range),
            "zombies" => Ok(Self::Zombies),
            other => Err(format!("unknown mode {other:?}")),
        }
    }
}

/// A mode event (10.1 code block), sent to clients as the `ModeEvent`
/// message (3.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum ModeEvent {
    PhaseChanged,
    RoundWon { team: u8 },
    BombPickedUp { slot: u8 },
    BombDropped,
    PlantStarted { slot: u8 },
    Planted { site: u8 },
    DefuseStarted { slot: u8 },
    Defused { slot: u8 },
    Exploded,
    GunLevel { slot: u8, level: u8 },
    ZombieRound { round: u16 },
    Points { slot: u8, change: i16 },
    Purchased { slot: u8, object: u8 },
    Denied { slot: u8 },
    PowerOn,
    PlayerDown { slot: u8 },
    Revived { slot: u8 },
    Board { entry: u8, boards: u8 },
}

use bevy::prelude::*;
use ufg_core::data::AllData;
use ufg_core::data::layout::Layout;
use ufg_core::input::Buttons;
use ufg_map::surface_of;
use ufg_sim::inventory::{
    GRENADE_NONE, PRIMARY_CLASSES, SIGHT_DOT, SIGHT_IRON, SIGHT_SCOPE, gun_at_spawn,
};
use ufg_sim::movement::camera_position;
use ufg_sim::plugin::{ActiveInput, MatchSim, forward_of};
use ufg_sim::projectile::Hit;
use ufg_sim::weapon::{Action, Held};

use crate::range::{
    Phase, PitPickup, RackItem, TargetSim, Tutorial, TutorialEvent, fall_angle_deg, hit_target,
    pit_pickups, rack_items, step_pit, step_targets, within_reach,
};

/// The range state (12.5): the target plates, the pit pick-ups and the
/// tutorial (13.3). Built from the layout at map load.
#[derive(Resource)]
pub struct RangeState {
    pub targets: Vec<TargetSim>,
    pub pit: Vec<PitPickup>,
    pub tutorial: Tutorial,
    /// The button state of the previous tick, for press edges.
    pub prev_buttons: Buttons,
    /// The button state of the previous tick for the `USE` edge: this one
    /// is only written by `range_use`, which runs after `range_targets`.
    pub prev_use: Buttons,
    /// The view yaw of the previous tick, for the "look" prompt.
    pub prev_yaw_deg: f32,
}

impl RangeState {
    pub fn new(layout: &Layout) -> Self {
        Self {
            targets: range::targets_from_layout(layout),
            pit: pit_pickups(),
            tutorial: Tutorial::new(),
            prev_buttons: Buttons(0),
            prev_use: Buttons(0),
            prev_yaw_deg: 0.0,
        }
    }
}

/// Adds the range systems after the simulation chain (1.7). One plugin for
/// every role; the systems do nothing on maps without targets.
pub struct RangePlugin;

impl Plugin for RangePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (
                range_targets.after(ufg_sim::plugin::projectile_set),
                range_use.after(range_targets),
            ),
        );
    }
}

/// 12.5 targets and 13.3 tutorial: consume the hits of the tick, step the
/// plates, rebuild their colliders and refill the spare magazines (the
/// spares never run out on this map).
pub fn range_targets(
    active: Res<ActiveInput>,
    mut sim: ResMut<MatchSim>,
    mut state: ResMut<RangeState>,
) {
    let sim = &mut *sim;
    let metal = surface_of("metal");

    // 12.5: a projectile hit knocks the plate down; the hit keeps its
    // normal surface rules (projectile_set already applied them).
    let mut hit14 = false;
    for hit in sim.hits.drain(..) {
        if let Hit::World { id: Some(id), .. } = hit
            && hit_target(&mut state.targets, &id)
            && id.starts_with("s14")
        {
            hit14 = true;
        }
    }

    step_targets(&mut state.targets);

    // Rebuild the target colliders: a plate has a collider only while up.
    for t in &state.targets {
        sim.world.remove_box(&t.id);
    }
    for t in state.targets.iter().filter(|t| t.phase == Phase::Up) {
        let (hx, hz) = (range::TARGET_SIZE_M[0] / 2.0, range::TARGET_SIZE_M[2] / 2.0);
        sim.world.add_box(
            [(t.x as f32) - hx, 0.0, (t.z as f32) - hz],
            [
                (t.x as f32) + hx,
                range::TARGET_SIZE_M[1],
                (t.z as f32) + hz,
            ],
            metal,
            Some(t.id.clone()),
        );
    }

    // 12.5: spare magazines never run out on this map.
    for slot in 0..2 {
        let gun = &mut sim.inv.guns[slot];
        if let Some(w) = sim.data.weapons.get(gun.weapon as usize) {
            let spares = u8::try_from(w.spare_mags).unwrap_or(0);
            for entry in gun.spare.iter_mut() {
                *entry = spares;
            }
        }
    }

    // 13.3 tutorial events.
    let b = active.0.buttons;
    let mut events: Vec<TutorialEvent> = Vec::new();
    if (sim.aim.view_yaw_deg - state.prev_yaw_deg).abs() > 1.0 {
        events.push(TutorialEvent::Look);
    }
    state.prev_yaw_deg = sim.aim.view_yaw_deg;
    if (active.0.move_x != 0 || active.0.move_y != 0) && sim.player.grounded {
        events.push(TutorialEvent::Walk);
    }
    if sim.player.sprinting {
        events.push(TutorialEvent::Sprint);
    }
    if sim.player.stance_t < 0.5 {
        events.push(TutorialEvent::Crouch);
    }
    if sim.player.lean < -0.5 {
        events.push(TutorialEvent::LeanLeft);
    } else if sim.player.lean > 0.5 {
        events.push(TutorialEvent::LeanRight);
    }
    if sim.player.vaulting {
        events.push(TutorialEvent::Vault);
    }
    if sim.weapon.held == Held::Primary {
        let rifle = sim
            .data
            .weapons
            .get(sim.inv.guns[0].weapon as usize)
            .is_some_and(|w| w.class == "Rifle");
        if rifle {
            events.push(TutorialEvent::Rifle);
        }
    }
    if sim.ads_t > 0.5 {
        events.push(TutorialEvent::Aim);
    }
    if hit14 {
        events.push(TutorialEvent::Hit14);
    }
    match sim.weapon.action {
        Action::Reloading => events.push(TutorialEvent::Reload),
        Action::MagCheck => events.push(TutorialEvent::MagCheck),
        _ => {}
    }
    if b.has(Buttons::FIRE_MODE) && !state.prev_buttons.has(Buttons::FIRE_MODE) {
        events.push(TutorialEvent::FireMode);
    }
    let in_pit = sim
        .grenade_bursts
        .iter()
        .any(|b| b.pos[0] <= 5.2 && b.pos[2] >= 8.0 && b.pos[2] <= 12.2);
    if in_pit {
        events.push(TutorialEvent::GrenadePit);
    }
    if b.has(Buttons::MELEE) && !state.prev_buttons.has(Buttons::MELEE) {
        let cam = camera_position(
            sim.player.pos,
            sim.player.stance_t,
            sim.aim.view_yaw_deg,
            sim.player.lean,
            &sim.cfg,
        );
        let near = state
            .targets
            .iter()
            .filter(|t| t.phase == Phase::Up)
            .any(|t| {
                let dx = (t.x as f32) - cam[0];
                let dz = (t.z as f32) - cam[2];
                dx * dx + dz * dz <= 2.25
            });
        if near {
            events.push(TutorialEvent::Stab);
        }
    }
    state.prev_buttons = b;
    state.tutorial.feed(&events);
}

/// 12.5: `USE` on a rack item replaces the weapon of its class; `USE` on a
/// pit pick-up fills a grenade slot. Nearest item first.
pub fn range_use(
    active: Res<ActiveInput>,
    mut sim: ResMut<MatchSim>,
    mut state: ResMut<RangeState>,
) {
    let sim = &mut *sim;
    let b = active.0.buttons;
    let press = b.has(Buttons::USE) && !state.prev_use.has(Buttons::USE);
    state.prev_use = b;
    if !press {
        return;
    }
    let cam = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    let fwd = forward_of(sim.aim.view_yaw_deg, sim.aim.view_pitch_deg);
    let view: [f32; 3] = fwd.into();

    // Weapon racks: nearest item first (12.5).
    let mut items = rack_items();
    items.sort_by(|a, b_item| {
        let da = dist2(cam, a.pos);
        let db = dist2(cam, b_item.pos);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(item) = items.iter().find(|i| within_reach(cam, view, i.pos)) {
        take_rack_item(sim, item);
    }

    // Grenade pit (12.5).
    let mut pickups = std::mem::take(&mut state.pit);
    let mut best: Option<(f32, usize)> = None;
    for (i, p) in pickups.iter().enumerate().filter(|(_, p)| p.available) {
        if within_reach(cam, view, p.pos) {
            let d = dist2(cam, p.pos);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
    }
    if let Some((_, i)) = best {
        let tick = sim.tick;
        let p = &mut pickups[i];
        p.available = false;
        p.return_tick = tick + range::PIT_RETURN_TICKS;
        let free = sim
            .inv
            .grenades
            .iter()
            .position(|g| *g == GRENADE_NONE)
            .unwrap_or(0);
        sim.inv.grenades[free] = p.kind;
    }
    state.pit = pickups;
    step_pit(&mut state.pit, sim.tick);
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// The sight a rack weapon comes with: the dot where it fits, else the
/// scope, else the iron sight (5.1 "Sight choices").
fn best_sight(weapon: usize, data: &AllData) -> u8 {
    let has = |name: &str| {
        data.weapons
            .get(weapon)
            .is_some_and(|w| w.sights.iter().any(|s| s.starts_with(name)))
    };
    if has("dot") {
        SIGHT_DOT
    } else if has("scope") {
        SIGHT_SCOPE
    } else {
        SIGHT_IRON
    }
}

/// 12.5: the rack item replaces the primary or secondary weapon by class,
/// with a full magazine; the spares refill every tick.
fn take_rack_item(sim: &mut MatchSim, item: &RackItem) {
    let Ok(gun) = gun_at_spawn(
        item.weapon_index as u8,
        best_sight(item.weapon_index, &sim.data),
        &sim.data,
    ) else {
        return;
    };
    let class = sim
        .data
        .weapons
        .get(item.weapon_index)
        .map_or(String::new(), |w| w.class.clone());
    let slot = if PRIMARY_CLASSES.contains(&class.as_str()) {
        0
    } else {
        1
    };
    sim.inv.guns[slot] = gun;
    sim.weapon.held = if slot == 0 {
        Held::Primary
    } else {
        Held::Secondary
    };
}

/// The tilt of a target plate in degrees (12.5 render helper).
pub fn target_angle_deg(t: &TargetSim) -> f32 {
    fall_angle_deg(t)
}
