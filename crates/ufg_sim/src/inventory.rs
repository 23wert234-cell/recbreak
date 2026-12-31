//! SPEC.md 5.2 — inventory, loadout and magazines. Task WPN-01.
//!
//! 5.2: "Magazines are individual. `Inventory` stores the round count of
//! every spare magazine (`[u8; 6]` per weapon). A reload takes the fullest
//! spare magazine; the removed magazine returns to the spares if it holds at
//! least one round. A weapon reloaded with a round in the chamber holds
//! magazine + 1. For `sg12` the first entry holds the number of loose
//! shells; for `r357` each entry is one speed loader."
//!
//! 1.10: pure functions only. 1.12: weapon index is the row of the first
//! table of 5.1 (`ar556` 0 to `r357` 9, knife 10); grenade `frag` 0,
//! `flash` 1, `smoke` 2; sight iron 0, dot 1, scope 2.
#![forbid(unsafe_code)]

use ufg_core::data::{AllData, Weapon};

/// Weapon indexes (1.12): rows of the first table of 5.1.
pub const WEAPON_IDS: [&str; 11] = [
    "ar556", "ak762", "smg9", "smg45", "sg12", "dmr762", "bolt762", "p9", "p45", "r357", "knife",
];

/// The knife is always carried (5.2); it has no row in `weapons.ron`.
pub const KNIFE: u8 = 10;

/// Grenade indexes (1.12). `GRENADE_NONE` marks a used slot (1.12: 255).
pub const GRENADE_FRAG: u8 = 0;
pub const GRENADE_FLASH: u8 = 1;
pub const GRENADE_SMOKE: u8 = 2;
pub const GRENADE_NONE: u8 = 255;

/// Sight indexes (5.3): iron 0, dot 1, scope 2.
pub const SIGHT_IRON: u8 = 0;
pub const SIGHT_DOT: u8 = 1;
pub const SIGHT_SCOPE: u8 = 2;

/// Secondary weapons (5.2): `p9`, `p45` or `r357`.
const SECONDARY_IDS: [&str; 3] = ["p9", "p45", "r357"];

/// Weapon classes a primary may belong to (5.2: "Any rifle, SMG, shotgun,
/// marksman or bolt weapon").
pub const PRIMARY_CLASSES: [&str; 5] = ["Rifle", "SMG", "Pump shotgun", "Marksman", "Bolt action"];

/// A chosen loadout (5.2). Change is applied at the next spawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Loadout {
    pub primary: u8,
    pub primary_sight: u8,
    pub secondary: u8,
    pub grenade_a: u8,
    pub grenade_b: u8,
}

/// The default loadout (5.2): `ar556` with dot, `p9`, frag, flash.
pub fn default_loadout() -> Loadout {
    Loadout {
        primary: 0, // ar556
        primary_sight: SIGHT_DOT,
        secondary: 7, // p9
        grenade_a: GRENADE_FRAG,
        grenade_b: GRENADE_FLASH,
    }
}

/// One weapon of the inventory (5.3 code block, copied value for value).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Gun {
    pub weapon: u8,
    pub sight: u8,
    pub chambered: bool,
    pub magazine: u8,
    pub spare: [u8; 6],
    pub auto: bool,
}

/// The whole inventory (5.3 code block).
#[derive(
    bevy::ecs::component::Component,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Inventory {
    pub guns: [Gun; 2],
    pub grenades: [u8; 2],
}

/// Why a loadout or a reload was rejected.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SimError {
    #[error("weapon index {0} is out of range")]
    BadWeapon(u8),
    #[error("sight index {0} does not fit weapon {1}")]
    BadSight(u8, u8),
    #[error("weapon index {0} ({1}) may not be the primary")]
    BadPrimary(u8, String),
    #[error("weapon index {0} ({1}) may not be the secondary")]
    BadSecondary(u8, String),
    #[error("grenade index {0} is out of range")]
    BadGrenade(u8),
    #[error("reload needs a spare magazine (5.3: Reloading needs a spare)")]
    NoSpares,
    #[error("magazine is already full (5.3: Reloading needs a magazine not full)")]
    Full,
}

fn weapon_of(data: &AllData, index: u8) -> Result<&Weapon, SimError> {
    data.weapons
        .get(index as usize)
        .ok_or(SimError::BadWeapon(index))
}

fn grenade_of(index: u8) -> Result<u8, SimError> {
    match index {
        GRENADE_FRAG | GRENADE_FLASH | GRENADE_SMOKE => Ok(index),
        _ => Err(SimError::BadGrenade(index)),
    }
}

/// The round count of a fresh spare entry for `index`.
///
/// 5.2: "For `sg12` the first entry holds the number of loose shells; for
/// `r357` each entry is one speed loader." A speed loader fills one
/// cylinder: the magazine size of 5.1. Every other spare entry holds one
/// full magazine.
fn spare_entry(index: u8, w: &Weapon, slot: usize) -> u8 {
    let capacity = u8::try_from(w.magazine).unwrap_or(0);
    match index {
        4 => {
            // sg12: one entry of loose shells, the rest unused.
            if slot == 0 {
                u8::try_from(w.spare_mags).unwrap_or(0)
            } else {
                0
            }
        }
        9 => {
            // r357: each entry is one speed loader = one cylinder.
            capacity
        }
        _ => capacity,
    }
}

/// One gun of a fresh spawn: full magazine in hand, chamber loaded, every
/// spare full (5.2 availability, 11-zombies: "full spare magazines").
pub fn gun_at_spawn(index: u8, sight: u8, data: &AllData) -> Result<Gun, SimError> {
    let w = weapon_of(data, index)?;
    let capacity = u8::try_from(w.magazine).map_err(|_| SimError::BadWeapon(index))?;
    let mut spare = [0_u8; 6];
    for (slot, entry) in spare
        .iter_mut()
        .enumerate()
        .take(usize::try_from(w.spare_mags).unwrap_or(0).min(6))
    {
        *entry = spare_entry(index, w, slot);
    }
    Ok(Gun {
        weapon: index,
        sight,
        chambered: true,
        magazine: capacity,
        spare,
        auto: w.modes.iter().any(|m| m == "auto"),
    })
}

/// Builds the inventory of the next spawn from a loadout (5.2: "Change …
/// applied at the next spawn"). The knife is always carried and needs no
/// entry; the grenade slots take `GRENADE_NONE` when unused.
pub fn inventory_at_spawn(loadout: &Loadout, data: &AllData) -> Result<Inventory, SimError> {
    let primary = weapon_of(data, loadout.primary)?;
    if !PRIMARY_CLASSES.contains(&primary.class.as_str()) {
        return Err(SimError::BadPrimary(loadout.primary, primary.class.clone()));
    }
    if !primary
        .sights
        .iter()
        .any(|s| s.starts_with(sight_name(loadout.primary_sight)))
    {
        return Err(SimError::BadSight(loadout.primary_sight, loadout.primary));
    }
    let secondary = weapon_of(data, loadout.secondary)?;
    if !SECONDARY_IDS.contains(&secondary.id.as_str()) {
        return Err(SimError::BadSecondary(
            loadout.secondary,
            secondary.id.clone(),
        ));
    }
    let a = grenade_of(loadout.grenade_a)?;
    let b = grenade_of(loadout.grenade_b)?;
    Ok(Inventory {
        guns: [
            gun_at_spawn(loadout.primary, loadout.primary_sight, data)?,
            gun_at_spawn(loadout.secondary, SIGHT_IRON, data)?,
        ],
        grenades: [a, b],
    })
}

fn sight_name(sight: u8) -> &'static str {
    match sight {
        SIGHT_IRON => "iron",
        SIGHT_DOT => "dot",
        _ => "scope",
    }
}

/// The index of the fullest spare entry, ties go to the lowest index.
fn fullest_spare(spare: &[u8; 6]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &rounds) in spare.iter().enumerate() {
        if rounds > 0 && best.is_none_or(|b| rounds > spare[b]) {
            best = Some(i);
        }
    }
    best
}

/// One reload of a magazine weapon (5.2 + 5.3 entry rules).
///
/// - Needs a spare and a magazine that is not full (5.3 `Reloading`).
/// - Takes the fullest spare magazine; the removed magazine returns to the
///   spares when it holds at least one round, into the first unused entry.
/// - `sg12` shells come from the loose shell entry (`spare[0]`) one shell
///   at a time; the removed tube shells return as loose shells.
/// - `r357` takes one speed loader and drops the remaining cylinder rounds.
/// - The chamber keeps its round: a weapon reloaded with a round in the
///   chamber holds magazine + 1.
pub fn reload(index: u8, data: &AllData, gun: &Gun) -> Result<Gun, SimError> {
    let w = weapon_of(data, index)?;
    let capacity = u8::try_from(w.magazine).map_err(|_| SimError::BadWeapon(index))?;
    if gun.magazine >= capacity {
        return Err(SimError::Full);
    }
    let mut next = *gun;
    match index {
        4 => {
            // sg12: the tube is filled shell by shell from spare[0].
            let loose = gun.spare[0];
            let removed = gun.magazine;
            let want = capacity - gun.magazine;
            let take = loose.min(want);
            if take == 0 {
                return Err(SimError::NoSpares);
            }
            next.spare[0] = loose - take + removed;
            next.magazine = gun.magazine + take;
        }
        9 => {
            // r357: one speed loader fills the cylinder; the old rounds drop.
            let from = fullest_spare(&gun.spare).ok_or(SimError::NoSpares)?;
            next.spare[from] = 0;
            next.magazine = gun.spare[from];
        }
        _ => {
            let from = fullest_spare(&gun.spare).ok_or(SimError::NoSpares)?;
            let rounds = gun.spare[from];
            if gun.magazine >= 1 {
                // The removed magazine returns to the freed spare slot (5.2).
                next.spare[from] = gun.magazine;
            } else {
                next.spare[from] = 0;
            }
            next.magazine = rounds;
        }
    }
    Ok(next)
}

/// The one word `MAG_CHECK` shows (5.2). Ratios: ≥ 0.95 Full, ≥ 0.65 More
/// than half, ≥ 0.35 About half, > 0 Low, 0 Empty.
pub fn mag_word(rounds: u8, capacity: u8) -> &'static str {
    let ratio = f32::from(rounds) / f32::from(capacity.max(1));
    if ratio >= 0.95 {
        "Full"
    } else if ratio >= 0.65 {
        "More than half"
    } else if ratio >= 0.35 {
        "About half"
    } else if rounds > 0 {
        "Low"
    } else {
        "Empty"
    }
}
