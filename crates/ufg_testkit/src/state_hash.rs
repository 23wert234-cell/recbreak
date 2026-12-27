//! Deterministic state hash (SPEC.md 15.1 "Determinism": 5 000 ticks of
//! recorded input give the same state hash on Windows and Linux).
//!
//! blake3 is platform-independent, so the hash of the same bytes is the same
//! on every system. The hash is the first 8 bytes of the digest, little
//! endian — the same truncation rule as the seeded random streams (1.9).

/// A deterministic hash of simulation state.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct StateHash(pub u64);

impl StateHash {
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// Hash arbitrary state bytes.
pub fn state_hash(state: &[u8]) -> StateHash {
    let digest = blake3::hash(state);
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&digest.as_bytes()[..8]);
    StateHash(u64::from_le_bytes(bytes))
}
