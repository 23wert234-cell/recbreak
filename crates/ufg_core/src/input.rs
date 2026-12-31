//! SPEC.md 3.2 — `PlayerInput` and `Buttons`. One per tick through
//! lightyear's native input plugin.
#![forbid(unsafe_code)]

/// Bit flags, level state, not edges (3.2). Bits in spec order from
/// bit 0.
#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
    bevy::reflect::Reflect,
)]
pub struct Buttons(pub u16);

impl bevy::ecs::entity::MapEntities for Buttons {
    fn map_entities<E: bevy::ecs::entity::EntityMapper>(&mut self, _entity_mapper: &mut E) {}
}

impl Buttons {
    pub const FIRE: u16 = 1 << 0;
    pub const ADS: u16 = 1 << 1;
    pub const RELOAD: u16 = 1 << 2;
    pub const JUMP: u16 = 1 << 3;
    pub const CROUCH: u16 = 1 << 4;
    pub const SPRINT: u16 = 1 << 5;
    pub const WALK: u16 = 1 << 6;
    pub const LEAN_L: u16 = 1 << 7;
    pub const LEAN_R: u16 = 1 << 8;
    pub const USE: u16 = 1 << 9;
    pub const MELEE: u16 = 1 << 10;
    pub const FIRE_MODE: u16 = 1 << 11;
    pub const MAG_CHECK: u16 = 1 << 12;
    pub const LIGHT: u16 = 1 << 13;

    pub const fn has(&self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    pub fn set(&mut self, bit: u16) {
        self.0 |= bit;
    }

    pub fn clear(&mut self, bit: u16) {
        self.0 &= !bit;
    }
}

/// One tick of input (3.2). `move_x` right positive, `move_y` forward
/// positive; `look_dx`/`look_dy` in units of 0.005 degrees, right and
/// up positive; `select` 0 none, 1 primary, 2 secondary, 3 knife,
/// 4 grenade A, 5 grenade B.
#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
    bevy::reflect::Reflect,
)]
pub struct PlayerInput {
    pub move_x: i8,
    pub move_y: i8,
    pub look_dx: i16,
    pub look_dy: i16,
    pub buttons: Buttons,
    pub select: u8,
}

impl bevy::ecs::entity::MapEntities for PlayerInput {
    fn map_entities<E: bevy::ecs::entity::EntityMapper>(&mut self, _entity_mapper: &mut E) {}
}

impl PlayerInput {
    /// Neutral input: nothing held, no movement, no look.
    pub fn neutral() -> Self {
        Self::default()
    }
}
