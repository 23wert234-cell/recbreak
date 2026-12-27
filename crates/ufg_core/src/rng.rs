//! SPEC.md 1.9 — seeded random streams.
//!
//! Simulation randomness uses `Pcg32` seeded per use:
//! `seed = blake3(match_seed, purpose_id, entity_net_id, counter)` truncated
//! to 64 bits. No generator state is stored in components; callers create a
//! stream for one use and discard it. `match_seed` is a random `u64` chosen
//! by the server and sent in `Welcome`. Presentation randomness uses a
//! separate thread-local generator and is not covered here.
use rand::RngExt;
use rand_pcg::Pcg32;

/// The per-use seed: `blake3(match_seed ‖ purpose_id ‖ entity_net_id ‖
/// counter)` truncated to 64 bits, each value as little-endian bytes.
pub fn stream_seed(match_seed: u64, purpose_id: u32, entity_net_id: u32, counter: u32) -> u64 {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&match_seed.to_le_bytes());
    hasher.update(&purpose_id.to_le_bytes());
    hasher.update(&entity_net_id.to_le_bytes());
    hasher.update(&counter.to_le_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&digest.as_bytes()[..8]);
    u64::from_le_bytes(bytes)
}

/// A fresh `Pcg32` for one use. The 64-bit seed drives both state and stream,
/// so the generator is fully determined by the four arguments.
pub fn sim_stream(match_seed: u64, purpose_id: u32, entity_net_id: u32, counter: u32) -> Pcg32 {
    let seed = stream_seed(match_seed, purpose_id, entity_net_id, counter);
    Pcg32::new(seed, seed)
}

/// Draw `count` random `u32` values from a fresh stream.
pub fn draw_u32(
    match_seed: u64,
    purpose_id: u32,
    entity_net_id: u32,
    counter: u32,
    count: usize,
) -> Vec<u32> {
    let mut rng = sim_stream(match_seed, purpose_id, entity_net_id, counter);
    (0..count).map(|_| rng.random::<u32>()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_seed_matches_blake3_truncation() {
        let seed = stream_seed(0xdead_beef_cafe_1234, 1, 2, 3);
        let mut hasher = blake3::Hasher::new();
        hasher.update(&0xdead_beef_cafe_1234_u64.to_le_bytes());
        hasher.update(&1_u32.to_le_bytes());
        hasher.update(&2_u32.to_le_bytes());
        hasher.update(&3_u32.to_le_bytes());
        let digest = hasher.finalize();
        let want = u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap());
        assert_eq!(seed, want);
    }

    /// The sequence for (match_seed 0xDEADBEEFCAFEBABE-style value, 1, 2, 3).
    /// PCG output is pure integer arithmetic, so it is identical on every
    /// system; CI runs this test on Linux and Windows.
    #[test]
    fn sequence_is_identical_on_both_systems() {
        let want = [3502563499_u32, 3604138984, 3865797411, 969723043];
        assert_eq!(draw_u32(0xdead_beef_cafe_1234, 1, 2, 3, 4), want);
    }
}
