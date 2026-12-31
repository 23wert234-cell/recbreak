//! SPEC.md 5.3 — the weapon state machine for all ten firearms. Task WPN-02.
//!
//! State changes happen on tick boundaries. The fire timer keeps its
//! remainder (`fire_remainder`, 1/65536 of a tick) so the average rate is
//! exact: the interval is `3840 / rpm` ticks. Reload times come from the
//! 5.1 table times the stress factor (5.3 Stress).
//!
//! 1.10: `step_weapon` is a pure function of
//! `(state, input, tick, inventory, data)`.
#![forbid(unsafe_code)]

use bevy::ecs::component::Component;
use ufg_core::data::{AllData, Weapon};

use crate::inventory::{Inventory, SimError, reload};

/// The action of a weapon (5.3, u8 in this order).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Action {
    Ready,
    Firing,
    Cycling,
    Reloading,
    MagCheck,
    Holster,
    Draw,
    Throw,
    Melee,
    Blocked,
}

/// The held item (5.3, u8 in this order).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Held {
    Primary,
    Secondary,
    Knife,
    GrenadeA,
    GrenadeB,
}

/// The weapon state (5.3 code block, copied value for value).
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct WeaponState {
    pub held: Held,
    pub action: Action,
    pub action_start: u32,
    pub action_ticks: u16,
    pub next: Option<Held>,
    pub reload_stage: u8,
    pub reload_factor: u8,
    pub fire_remainder: u16,
    pub fire_buffer_until: u32,
    pub shots: u32,
}

/// A state in `Ready`, nothing started.
pub fn new_state(held: Held) -> WeaponState {
    WeaponState {
        held,
        action: Action::Ready,
        action_start: 0,
        action_ticks: 0,
        next: None,
        reload_stage: 0,
        reload_factor: 0,
        fire_remainder: 0,
        fire_buffer_until: 0,
        shots: 0,
    }
}

/// One tick of weapon input. `select` is the new held item.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct WeaponInput {
    pub fire: bool,
    pub fire_press: bool,
    pub reload_press: bool,
    pub mag_check_press: bool,
    pub melee_press: bool,
    pub fire_mode_press: bool,
    pub select: Option<Held>,
    pub sprint_press: bool,
    pub blocked: bool,
    /// `Stress.value` 0..1 (5.3 Stress).
    pub stress: f32,
}

/// Seconds to ticks (1.12): `round(seconds * 64)`, at least 1.
fn secs_to_ticks(seconds: f64) -> u32 {
    (seconds * 64.0).round().max(1.0) as u32
}

/// The fire interval in ticks (5.3): `3840 / rpm`, split into whole ticks
/// and a fraction carried in `fire_remainder`.
fn interval(w: &Weapon) -> (u16, u16) {
    let ticks = 3840.0 / w.rate_rpm;
    let whole = (ticks.floor() as u16).max(1);
    let frac = ((ticks - ticks.floor()) * 65536.0).round() as u16;
    (whole, frac)
}

/// The reload variant factor from the stress value (5.3 Stress):
/// < 0.35 calm 1.00, 0.35 to 0.70 hurried 0.90, > 0.70 panicked 1.20.
fn stress_factor(stress: f32) -> (u8, f32) {
    if stress < 0.35 {
        (0, 1.00)
    } else if stress <= 0.70 {
        (1, 0.90)
    } else {
        (2, 1.20)
    }
}

fn held_index(held: Held) -> Option<u8> {
    match held {
        Held::Knife => Some(crate::inventory::KNIFE),
        _ => None,
    }
}

/// The time factor of a reload variant code (5.3 Stress).
fn factor_of_code(code: u8) -> f32 {
    match code {
        0 => 1.00,
        1 => 0.90,
        _ => 1.20,
    }
}

fn weapon_index(held: Held, inv: &Inventory) -> Option<u8> {
    match held {
        Held::Primary => Some(inv.guns[0].weapon),
        Held::Secondary => Some(inv.guns[1].weapon),
        Held::Knife => held_index(held),
        Held::GrenadeA | Held::GrenadeB => None,
    }
}

fn gun_of(held: Held, inv: &Inventory) -> Option<crate::inventory::Gun> {
    match held {
        Held::Primary => Some(inv.guns[0]),
        Held::Secondary => Some(inv.guns[1]),
        _ => None,
    }
}

fn set_gun(held: Held, inv: &mut Inventory, gun: crate::inventory::Gun) {
    match held {
        Held::Primary => inv.guns[0] = gun,
        Held::Secondary => inv.guns[1] = gun,
        _ => {}
    }
}

/// The draw and holster times in ticks for a held item (5.3 table).
fn draw_holster_ticks(held: Held, inv: &Inventory, data: &AllData) -> (u32, u32) {
    match held {
        Held::Knife | Held::GrenadeA | Held::GrenadeB => (secs_to_ticks(0.35), secs_to_ticks(0.25)),
        _ => match weapon_index(held, inv).and_then(|i| data.weapons.get(i as usize)) {
            Some(w) => (secs_to_ticks(w.draw_s), secs_to_ticks(w.holster_s)),
            None => (0, 0),
        },
    }
}

fn start(state: &mut WeaponState, action: Action, tick: u32, duration_ticks: u32) {
    state.action = action;
    state.action_start = tick;
    state.action_ticks = u16::try_from(duration_ticks).unwrap_or(u16::MAX);
}

/// One reload: the 5.1 table time of the variant (kept or empty) times
/// the stress factor (5.3 Stress).
fn reload_seconds(w: &Weapon, kept: bool, factor: f32, shells: u8) -> f64 {
    let seconds = if w.reload_method == "Shell by shell" {
        // 5.1: "0.50 start + 0.55 per shell + 0.40 end", empty adds "+0.50
        // pump".
        let mut total = 0.50 + 0.40 + f64::from(shells) * 0.55;
        if !kept {
            total += 0.50;
        }
        total
    } else {
        match (kept, w.reload_kept, w.reload_empty) {
            (true, Some(k), _) => k,
            (false, _, Some(e)) => e,
            _ => 0.0,
        }
    };
    seconds * f64::from(factor)
}

/// One tick of the weapon state machine (5.3). `inv` is updated in place.
pub fn step_weapon(
    state: &mut WeaponState,
    input: &WeaponInput,
    tick: u32,
    inv: &mut Inventory,
    data: &AllData,
) -> Result<(), SimError> {
    let w = weapon_index(state.held, inv).and_then(|i| data.weapons.get(i as usize));
    let gun = gun_of(state.held, inv);
    let elapsed = tick.saturating_sub(state.action_start);

    // ---- 5.3: when several inputs arrive in the same tick, the first of
    // select, MELEE, RELOAD, FIRE, MAG_CHECK, FIRE_MODE wins.

    // select: Holster with the old weapon's time, then Draw (5.3).
    if let Some(target) = input.select
        && target != state.held
        && !matches!(state.action, Action::Melee | Action::Throw)
    {
        state.next = Some(target);
        let (_, holster) = draw_holster_ticks(state.held, inv, data);
        start(state, Action::Holster, tick, holster);
        return Ok(());
    }

    // Cancelling a reload: switching weapon (above), a new press of
    // SPRINT, or melee (5.3).
    let cancel_reload = input.melee_press || input.sprint_press;

    // MELEE. It also cancels a reload: between "out" and "in" the next
    // reload starts at "in" (5.3).
    if input.melee_press {
        if state.action == Action::Reloading && state.reload_stage == 1 {
            state.reload_stage = 2;
        }
        start(state, Action::Melee, tick, secs_to_ticks(0.60));
        state.fire_buffer_until = 0;
        state.fire_remainder = 0;
        return Ok(());
    }

    // RELOAD: spare magazine exists, magazine not full (5.3).
    if input.reload_press
        && !cancel_reload
        && let (Some(w), Some(g)) = (w, gun)
    {
        {
            let capacity = u8::try_from(w.magazine).unwrap_or(0);
            if g.magazine < capacity && g.spare.iter().any(|&r| r > 0) {
                let (code, coeff) = stress_factor(input.stress);
                state.reload_factor = code;
                let kept = g.chambered || g.magazine > 0;
                let shells = capacity.saturating_sub(g.magazine);
                start(
                    state,
                    Action::Reloading,
                    tick,
                    secs_to_ticks(reload_seconds(w, kept, coeff, shells)),
                );
                return Ok(());
            }
        }
    }

    // MAG_CHECK (5.3): 1.2 s, cancelled by FIRE.
    if input.mag_check_press && state.action == Action::Ready {
        start(state, Action::MagCheck, tick, secs_to_ticks(1.2));
        return Ok(());
    }

    // ---- timed actions advance; FIRE acts in Ready (and in Blocked).
    match state.action {
        Action::Firing => {
            if elapsed >= u32::from(state.action_ticks) {
                state.action = Action::Ready;
            }
        }
        Action::Cycling => {
            if elapsed >= u32::from(state.action_ticks) {
                state.action = Action::Ready;
                // The cycle chambers the next round.
                if let Some(g) = gun {
                    let mut g2 = g;
                    if !g2.chambered && g2.magazine > 0 {
                        g2.chambered = true;
                        g2.magazine -= 1;
                    }
                    set_gun(state.held, inv, g2);
                }
            }
        }
        Action::Reloading => {
            if let Some(w) = w {
                let factor = factor_of_code(state.reload_factor);
                let out_at = w
                    .reload_mag_out
                    .map(|s| secs_to_ticks(s * f64::from(factor)))
                    .unwrap_or(0);
                let in_at = w
                    .reload_mag_in
                    .map(|s| secs_to_ticks(s * f64::from(factor)))
                    .unwrap_or(0);
                if state.reload_stage == 0 && elapsed >= out_at {
                    // "Magazine out": the weapon has no magazine now.
                    if let Some(g) = gun {
                        let mut g2 = g;
                        g2.magazine = 0;
                        set_gun(state.held, inv, g2);
                    }
                    state.reload_stage = 1;
                }
                if state.reload_stage == 1 && elapsed >= in_at {
                    // "Magazine in": take the fullest spare (5.2). The
                    // removed magazine returned at "out" when it held at
                    // least one round.
                    if let Some(g) = gun {
                        let index = match state.held {
                            Held::Primary => inv.guns[0].weapon,
                            _ => inv.guns[1].weapon,
                        };
                        let r = reload(index, data, &g)?;
                        let mut r2 = r;
                        if r2.magazine > 0 {
                            r2.chambered = true;
                        }
                        set_gun(state.held, inv, r2);
                    }
                    state.reload_stage = 2;
                }
            }
            if elapsed >= u32::from(state.action_ticks) {
                state.action = Action::Ready;
                state.reload_stage = 0;
            }
        }
        Action::MagCheck => {
            if elapsed >= secs_to_ticks(1.2) {
                state.action = Action::Ready;
            }
        }
        Action::Holster => {
            if elapsed >= u32::from(state.action_ticks) {
                let target = state.next.unwrap_or(state.held);
                let (draw, _) = draw_holster_ticks(target, inv, data);
                state.held = target;
                start(state, Action::Draw, tick, draw);
            }
        }
        Action::Draw => {
            if elapsed >= u32::from(state.action_ticks) {
                state.action = Action::Ready;
                state.next = None;
            }
        }
        Action::Melee => {
            if elapsed >= u32::from(state.action_ticks) {
                state.action = Action::Ready;
            }
        }
        Action::Throw => {
            if elapsed >= secs_to_ticks(0.45) {
                state.action = Action::Ready;
            }
        }
        Action::Ready | Action::Blocked => {}
    }

    // Blocked (5.3): while the weapon is near a wall. Reload stays
    // allowed and the state leaves to Ready when free again.
    if input.blocked {
        if matches!(
            state.action,
            Action::Ready | Action::Firing | Action::MagCheck
        ) {
            start(state, Action::Blocked, tick, 0);
            state.fire_remainder = 0;
            return Ok(());
        }
        return Ok(());
    }
    if state.action == Action::Blocked {
        state.action = Action::Ready;
    }

    // Reload cancel (5.3): before "magazine out" nothing changes; between
    // out and in the weapon has no magazine and the next reload starts at
    // "in".
    if cancel_reload && state.action == Action::Reloading {
        state.action = Action::Ready;
        if state.reload_stage == 1 {
            state.reload_stage = 2;
        }
        return Ok(());
    }

    // ---- FIRE. A press during the last 6 ticks of Firing or Cycling is
    // remembered and fires on the first tick of Ready (5.3).
    // FIRE cancels MagCheck (5.3).
    if input.fire_press && state.action == Action::MagCheck {
        state.action = Action::Ready;
    }
    let in_ready = state.action == Action::Ready;
    let buffered = buffered_now(state, tick);
    let fires = in_ready
        && match (w, gun) {
            (Some(w), Some(g)) => {
                let cycling = matches!(w.class.as_str(), "Pump shotgun" | "Bolt action");
                let needs_press = !g.auto || cycling;
                (input.fire && !needs_press) || input.fire_press || buffered
            }
            _ => false,
        };
    if in_ready && !input.fire && !input.fire_press && !input.fire_mode_press && !buffered {
        state.fire_remainder = 0;
        state.fire_buffer_until = 0;
        return Ok(());
    }
    if fires && let (Some(g), Some(w)) = (gun, w) {
        {
            let mut g2 = g;
            if !g2.chambered {
                if g2.magazine > 0 {
                    g2.chambered = true;
                    g2.magazine -= 1;
                } else {
                    // Dry click: nothing else (5.3).
                    state.fire_buffer_until = 0;
                    return Ok(());
                }
            }
            // One shot: consume the chambered round (5.4 step 1).
            g2.chambered = false;
            state.shots += 1;
            let (whole, frac) = interval(w);
            // The fire timer keeps its remainder: the fraction of the
            // interval adds to the carried one (5.3).
            let acc = u32::from(state.fire_remainder) + u32::from(frac);
            state.fire_remainder = (acc % 65536) as u16;
            let duration = u32::from(whole) + acc / 65536;
            set_gun(state.held, inv, g2);
            if matches!(w.class.as_str(), "Pump shotgun" | "Bolt action") {
                start(state, Action::Cycling, tick, duration);
            } else {
                start(state, Action::Firing, tick, duration);
                // Automatic weapons chamber the next round (5.4 step 1).
                if g2.auto {
                    let mut g3 = gun_of(state.held, inv).unwrap_or(g2);
                    if !g3.chambered && g3.magazine > 0 {
                        g3.chambered = true;
                        g3.magazine -= 1;
                    }
                    set_gun(state.held, inv, g3);
                }
            }
            state.fire_buffer_until = 0;
            return Ok(());
        }
    }
    // Remember a press in the last 6 ticks of Firing or Cycling (5.3).
    if input.fire_press && matches!(state.action, Action::Firing | Action::Cycling) {
        let remaining = u32::from(state.action_ticks).saturating_sub(elapsed);
        if remaining <= 6 {
            state.fire_buffer_until = state.action_start + u32::from(state.action_ticks);
        }
    }

    // FIRE_MODE toggles auto and semi for weapons that have both (5.3).
    if input.fire_mode_press
        && let (Some(g), Some(w)) = (gun, w)
        && w.modes.len() > 1
    {
        let mut g2 = g;
        g2.auto = !g2.auto;
        set_gun(state.held, inv, g2);
    }
    Ok(())
}

fn buffered_now(state: &WeaponState, tick: u32) -> bool {
    state.fire_buffer_until > 0 && tick >= state.fire_buffer_until && state.action == Action::Ready
}
