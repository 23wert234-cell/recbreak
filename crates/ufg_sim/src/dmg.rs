//! SPEC.md 5.5 (Damage) and 5.7 (Health) — damage, death, regeneration
//! and friendly fire. Task DMG-02.
//!
//! `damage = base · zone · max(0.35, (speed / muzzle speed)^1.5) ·
//! (0.7 if it passed through a surface or body)`, rounded up to the
//! next integer. One projectile damages a player at most once, at the
//! hitbox with the highest factor along its path through the body.
//!
//! Health: 100 maximum; regeneration starts 6 s after the last damage,
//! 10 per second, to 100. With `n` = ticks since the start, health
//! increases by 1 in every tick in which `floor(n · 10 / 64)` increases.
//! No regeneration in Bomb. Friendly fire: Bomb 100 %, Team Deathmatch
//! 0 %, Zombies 0 %; own grenades always damage the thrower.
//!
//! 1.10: the functions are pure in their arguments.
#![forbid(unsafe_code)]

use ufg_core::data::{Hitboxes, Mode, Weapon};

/// The maximum health (5.7).
pub const MAX_HP: f32 = 100.0;
/// The regeneration delay after the last damage: 6 s in ticks (5.7,
/// 1.12: `round(6 · 64)`).
pub const REGEN_DELAY_TICKS: u32 = 384;
/// The regeneration rate: 10 per second, in ticks of 64 (5.7).
pub const REGEN_PER_SECOND: f64 = 10.0;
/// The tick length (1.6).
pub const TICKS_PER_SECOND: f64 = 64.0;
/// The speed factor floor (5.5 Damage).
pub const SPEED_FACTOR_FLOOR: f64 = 0.35;
/// The factor of a shot that passed through a surface or body (5.5).
pub const PENETRATION_FACTOR: f64 = 0.7;

/// The health of one body (5.7). `hp` is at most [`MAX_HP`]; the body
/// is dead at 0 (the ragdoll and the dropped weapon are the client's
/// business, 5.7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Health {
    pub hp: f32,
    /// The tick of the last damage (1.6).
    pub last_damage_tick: u32,
}

impl Default for Health {
    /// At full health (5.7).
    fn default() -> Self {
        Health::new()
    }
}

impl Health {
    /// At full health (5.7).
    pub fn new() -> Self {
        Health {
            hp: MAX_HP,
            last_damage_tick: 0,
        }
    }
}

/// The zone factor of one capsule name (5.5 Damage): the factor comes
/// from `hitboxes.ron`, the capsule-to-zone mapping from the table
/// (head, neck, chest, abdomen, pelvis, arm, leg, foot).
pub fn zone_factor(hb: &Hitboxes, capsule: &str) -> f64 {
    let zone = if capsule.starts_with("upper_arm") || capsule.starts_with("forearm") {
        "arm"
    } else if capsule.starts_with("thigh") || capsule.starts_with("calf") {
        "leg"
    } else if capsule.starts_with("foot") {
        "foot"
    } else {
        capsule
    };
    hb.zones
        .iter()
        .find(|z| z.name == zone)
        .map_or(0.0, |z| z.factor)
}

/// One projectile damages a player at most once, at the hitbox with the
/// highest factor along its path through the body (5.5 Damage). Returns
/// the zone factor of the best hit.
pub fn best_zone_factor(hb: &Hitboxes, capsules: &[&str]) -> f64 {
    capsules
        .iter()
        .map(|c| zone_factor(hb, c))
        .fold(0.0, f64::max)
}

/// The damage of one hit (5.5 Damage): `base · zone ·
/// max(0.35, (speed / muzzle speed)^1.5) · (0.7 if it passed through a
/// surface or body)`, rounded up to the next integer.
pub fn shot_damage(w: &Weapon, zone: f64, speed_m_s: f64, penetrated: bool) -> u32 {
    let ratio = (speed_m_s / w.muzzle_speed).max(0.0);
    let factor = ratio.powf(1.5).max(SPEED_FACTOR_FLOOR);
    let dmg = w.damage * zone * factor * if penetrated { PENETRATION_FACTOR } else { 1.0 };
    dmg.ceil() as u32
}

/// The health after damage (5.7): `hp − dmg` at 0 at the lowest; the
/// tick of the damage starts the regeneration delay.
pub fn apply_damage(health: &Health, dmg: f32, tick: u32) -> Health {
    Health {
        hp: (health.hp - dmg).max(0.0),
        last_damage_tick: tick,
    }
}

/// True when the body is dead (5.7): at 0 health.
pub fn is_dead(health: &Health) -> bool {
    health.hp <= 0.0
}

/// The health after regeneration (5.7). Regeneration starts 6 s after
/// the last damage; with `n` = ticks since the start, health increases
/// by 1 in every tick in which `floor(n · 10 / 64)` increases, to 100.
/// `n` is the number of ticks since the last damage; no regeneration
/// before the delay. Bomb has no regeneration (the caller passes the
/// mode's `regeneration`).
pub fn regen(health: &Health, ticks_since_damage: u32, enabled: bool) -> Health {
    if !enabled || ticks_since_damage <= REGEN_DELAY_TICKS {
        return *health;
    }
    let n = f64::from(ticks_since_damage - REGEN_DELAY_TICKS);
    let gain = (n * REGEN_PER_SECOND / TICKS_PER_SECOND).floor();
    Health {
        hp: (health.hp + gain as f32).min(MAX_HP),
        last_damage_tick: health.last_damage_tick,
    }
}

/// The damage factor of a hit on one body (5.7): own grenades always
/// damage the thrower; otherwise the mode's friendly fire decides.
/// Bomb 100 %, Team Deathmatch 0 % for the same team and Zombies 0 %;
/// a mode without teams (0) damages everyone.
pub fn damage_factor(
    mode: &Mode,
    shooter_team: Option<u8>,
    target_team: Option<u8>,
    own_grenade: bool,
) -> f64 {
    if own_grenade {
        return 1.0;
    }
    if mode.teams == 0 {
        return 1.0;
    }
    let same = match (shooter_team, target_team) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    if !same {
        return 1.0;
    }
    if mode.friendly_fire == Some(true) {
        1.0
    } else {
        0.0
    }
}

/// True when the mode regenerates health (5.7: none in Bomb).
pub fn regeneration_enabled(mode: &Mode) -> bool {
    mode.regeneration
}
