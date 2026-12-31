//! REN-06 done-when: no allocation or pipeline creation while firing
//! (SPEC.md 6.8: fixed-capacity effects spawned from pools at start).
//! The counting allocator (ufg_testkit, 15.1) proves firing allocates
//! nothing after the pools are created at start.

use ufg_render::effects::{
    CASING_POOL_CAP, Particle, ParticlePool, bullet_hole, spec_counts, spec_life, tracer_shot,
};
use ufg_testkit::alloc_count;

#[test]
fn no_allocation_while_firing() {
    // Pools at start (allowed: allocation before the counter reset).
    let mut pools: Vec<ParticlePool> = Vec::with_capacity(16);
    for _ in 0..16 {
        pools.push(ParticlePool::new(64));
    }
    let mut asset = String::with_capacity(64);

    // The firing pass, run twice: the first pass is warm-up (lazy
    // initialization of the harness and the runtime), the second is the
    // measured pass and must allocate nothing.
    let fire = |pools: &mut [ParticlePool], asset: &mut String| {
        let mut shot = 0_u64;
        let pool_count = pools.len();
        for round in 0..1000 {
            shot += 1;
            for id in [
                "muzzle_flash",
                "muzzle_smoke",
                "casing",
                "dust_grey",
                "chips_white",
                "sparks",
                "blood",
            ] {
                let n = spec_counts(id).expect("count in the 6.8 table");
                let life = spec_life(id).expect("life in the 6.8 table");
                let pool = &mut pools[(round + n) % pool_count];
                for _ in 0..n {
                    let _ = pool.spawn(Particle {
                        life,
                        ..Default::default()
                    });
                }
            }
            if tracer_shot("ar556", shot) {
                let _ = pools[2].spawn(Particle {
                    life: 0.0,
                    ..Default::default()
                });
                bullet_hole(asset, "concrete", shot);
            }
            pools[0].step(0.05, true);
        }
    };
    fire(&mut pools, &mut asset); // warm-up
    alloc_count::reset();
    fire(&mut pools, &mut asset); // measured

    assert_eq!(
        alloc_count::counts().allocations,
        0,
        "firing allocated {} times",
        alloc_count::counts().allocations
    );
}

#[test]
fn spec_table_counts_and_lives() {
    let table: [(&str, usize, f32); 12] = [
        ("muzzle_flash", 1, 0.035),
        ("muzzle_smoke", 6, 0.9),
        ("casing", 1, 3.0),
        ("dust_grey", 14, 1.2),
        ("dust_red", 14, 1.2),
        ("dust_white", 14, 1.2),
        ("chips_white", 10, 0.8),
        ("splinters", 10, 0.8),
        ("sparks", 12, 0.25),
        ("blood", 12, 0.6),
        ("smoke_grenade", 48, 17.0),
        ("ambient_dust", 60, 8.0),
    ];
    for (id, count, life) in table {
        assert_eq!(spec_counts(id), Some(count), "count of {id}");
        assert_eq!(spec_life(id), Some(life), "life of {id}");
    }
    assert_eq!(spec_counts("tracer"), Some(1), "count of tracer");
    assert_eq!(CASING_POOL_CAP, 24, "24 at once (SPEC.md 6.8)");
    assert!(tracer_shot("ar556", 4));
    assert!(!tracer_shot("ar556", 5));
    assert!(!tracer_shot("smg9", 4));
    let mut hole = String::new();
    bullet_hole(&mut hole, "concrete", 1);
    assert_eq!(hole, "bullet_hole_concrete_1");
}
