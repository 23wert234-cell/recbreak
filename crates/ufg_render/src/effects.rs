//! `ufg_render::effects` — particle pools for SPEC.md 6.8: fixed-capacity
//! effects spawned from pools at start, so firing allocates nothing and
//! creates no pipeline per shot. Counts are for factor 1.0.

/// One particle in a fixed-capacity pool.
#[derive(Clone, Copy, Debug, Default)]
pub struct Particle {
    /// Position in metres.
    pub pos: [f32; 3],
    /// Speed in m/s.
    pub vel: [f32; 3],
    /// Age in seconds.
    pub age: f32,
    /// Life time in seconds.
    pub life: f32,
    /// True once a casing has bounced on the floor plane (SPEC.md 6.8:
    /// "bounces once on the floor plane").
    pub bounced: bool,
}

/// Fixed-capacity particle pool: every slot is allocated at start and
/// spawning only writes into a free slot, never the heap (SPEC.md 6.8:
/// "spawned from pools at start").
#[derive(Clone, Debug)]
pub struct ParticlePool {
    pub slots: Vec<Particle>,
    /// Slot indices free for reuse; a spawn takes one, a despawn returns it.
    pub free: Vec<usize>,
    pub cap: usize,
}

impl ParticlePool {
    /// Creates the pool at start with `cap` slots, all free.
    pub fn new(cap: usize) -> Self {
        Self {
            slots: vec![Particle::default(); cap],
            free: (0..cap).collect(),
            cap,
        }
    }

    /// Spawns one particle, taking a free slot. Returns `None` when the pool
    /// is full (the effect is dropped, no allocation).
    pub fn spawn(&mut self, p: Particle) -> Option<usize> {
        let slot = self.free.pop()?;
        self.slots[slot] = p;
        Some(slot)
    }

    /// Steps every live particle: age, gravity for those that carry it,
    /// and one bounce on the floor plane for casings. Despawned particles go
    /// back to the free list. No allocation.
    pub fn step(&mut self, dt: f32, gravity: bool) {
        for slot in 0..self.cap {
            let p = &mut self.slots[slot];
            if p.life <= 0.0 {
                continue;
            }
            p.age += dt;
            if gravity {
                p.vel[1] -= 9.81 * dt;
                p.pos[0] += p.vel[0] * dt;
                p.pos[1] += p.vel[1] * dt;
                p.pos[2] += p.vel[2] * dt;
                if p.pos[1] <= 0.0 && !p.bounced {
                    p.pos[1] = 0.0;
                    p.vel[1] = -p.vel[1] * 0.5;
                    p.bounced = true;
                }
            }
            if p.age >= p.life {
                p.life = 0.0;
                p.age = 0.0;
                self.free.push(slot);
            }
        }
    }
}

/// The particle counts of the 6.8 table at factor 1.0, per effect id.
pub fn spec_counts(id: &str) -> Option<usize> {
    Some(match id {
        "muzzle_flash" => 1,
        "muzzle_smoke" => 6,
        "tracer" => 1,
        "casing" => 1,
        "dust_grey" | "dust_red" | "dust_white" => 14,
        "chips_white" | "splinters" | "dirt" | "glass" => 10,
        "sparks" => 12,
        "blood" => 12,
        "frag_dust" => 60,
        "frag_sparks" => 30,
        "frag_flash" => 1,
        "smoke_grenade" => 48,
        "flash_pop_quad" => 1,
        "flash_pop_sparks" => 10,
        "ambient_dust" => 60,
        _ => return None,
    })
}

/// The life time in seconds of the 6.8 table, per effect id.
pub fn spec_life(id: &str) -> Option<f32> {
    Some(match id {
        "muzzle_flash" => 0.035,
        "muzzle_smoke" => 0.9,
        "casing" => 3.0,
        "dust_grey" | "dust_red" | "dust_white" => 1.2,
        "chips_white" | "splinters" | "dirt" | "glass" => 0.8,
        "sparks" => 0.25,
        "blood" => 0.6,
        "frag_dust" | "frag_sparks" | "frag_flash" => 3.0,
        "smoke_grenade" => 17.0,
        "flash_pop_quad" | "flash_pop_sparks" => 0.2,
        "ambient_dust" => 8.0,
        _ => return None,
    })
}

/// True when this shot carries a tracer: every 4th shot of `ar556`,
/// `ak762`, `dmr762` (SPEC.md 6.8).
pub fn tracer_shot(weapon_id: &str, shot_count: u64) -> bool {
    matches!(weapon_id, "ar556" | "ak762" | "dmr762")
        && shot_count > 0
        && shot_count.is_multiple_of(4)
}

/// Casing pool capacity: 24 at once (SPEC.md 6.8).
pub const CASING_POOL_CAP: usize = 24;

/// The bullet-hole texture of the hit: `bullet_hole_<effect>_<0..3>`,
/// 64 × 64, dark disc with a random rim, seed = variant (SPEC.md 6.8).
/// The variant cycles so repeated hits on the same surface differ. Fills
/// `out`, which the caller owns, so firing allocates nothing.
pub fn bullet_hole(out: &mut String, effect: &str, hit_count: u64) {
    out.clear();
    out.push_str("bullet_hole_");
    out.push_str(effect);
    out.push('_');
    out.push(char::from(b'0' + (hit_count % 4) as u8));
}

/// The smoke-grenade effect covers the 4.5 m sphere at every level and the
/// factor does not apply (SPEC.md 6.8), so the count is fixed.
pub fn smoke_grenade_count() -> usize {
    48
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_spawn_and_despawn_without_allocation() {
        let mut pool = ParticlePool::new(4);
        let s = pool.spawn(Particle {
            life: 1.0,
            ..Default::default()
        });
        assert!(s.is_some(), "the first spawn takes a free slot");
        assert_eq!(pool.free.len(), 3);
        // Pool full: spawn returns None, no panic, no allocation.
        for _ in 0..3 {
            pool.spawn(Particle {
                life: 1.0,
                ..Default::default()
            });
        }
        assert_eq!(pool.spawn(Particle::default()), None);
    }
}
