//! SPEC.md 3.3 — identifiers shared by simulation and netcode.
//!
//! `NetId` identifies an entity on the wire, `SlotId` a player slot (16 fixed
//! slots, reused on respawn), `VaultId` a vault obstacle. The types carry no
//! behaviour beyond validation so they serialise like their inner values.
use serde::{Deserialize, Serialize};

/// The number of fixed player slots (SPEC.md 3.3, "Slot (16 fixed)").
pub const MAX_SLOTS: u8 = 16;

/// Entity identifier on the wire (SPEC.md 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NetId(pub u32);

/// Player slot, `0..MAX_SLOTS` (SPEC.md 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SlotId(pub u8);

impl SlotId {
    /// The slot if it exists, `None` for an index at or past `MAX_SLOTS`.
    pub fn new(value: u8) -> Option<Self> {
        (value < MAX_SLOTS).then_some(Self(value))
    }

    /// The next slot, wrapping at `MAX_SLOTS`.
    pub fn next(self) -> Self {
        Self((self.0 + 1) % MAX_SLOTS)
    }
}

/// Vault obstacle identifier (SPEC.md 3.3, `vault_id u16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VaultId(pub u16);
