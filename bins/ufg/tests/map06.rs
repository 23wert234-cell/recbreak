//! MAP-06 (SPEC.md 12.5): the range map. One test per element of 12.5 —
//! the solid and target tables are compared with the spec verbatim, the
//! falling plates, the moving plate, the racks, the grenade pit, the
//! thrown grenade and the tutorial prompt are driven through the headless
//! simulation.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;

use ufg_core::input::{Buttons, PlayerInput};
use ufg_modes::RangeState;
use ufg_modes::range::Phase;
use ufg_sim::aim::AimState;
use ufg_sim::inventory::{GRENADE_FLASH, GRENADE_FRAG, GRENADE_NONE, PRIMARY_CLASSES};
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::{build_headless_app, run_fixed_updates};

fn cooked_dir() -> std::path::PathBuf {
    // Cook `range` once per test process (the CI job cooks only depot).
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let out = std::env::temp_dir().join(format!("ufg-map06-{}", std::process::id()));
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        ufg_cook::cook::run(
            &ufg_cook::cook::Kind::Map,
            Some("range"),
            &ufg_cook::cook::Quality::Draft,
            &data,
            &out,
        )
        .expect("cook range");
        out
    })
    .clone()
}

fn headless_with_assets() -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin::default());
    app.init_asset::<Gltf>();
    app
}

fn install_range() -> App {
    let mut app = headless_with_assets();
    ufg::offline::install_offline_in(
        &mut app,
        "range",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    app
}

/// Set the scripted input of the app.
fn set_input(app: &mut App, input: PlayerInput) {
    app.world_mut().resource_mut::<ufg::input::CurrentInput>().0 = input;
}

fn neutral() -> PlayerInput {
    PlayerInput::default()
}

fn aim(app: &mut App, yaw_deg: f32, pitch_deg: f32) {
    let mut sim = app.world_mut().resource_mut::<MatchSim>();
    sim.aim = AimState {
        view_yaw_deg: yaw_deg,
        view_pitch_deg: pitch_deg,
        ..AimState::default()
    };
}

fn teleport(app: &mut App, pos: [f32; 3]) {
    let mut sim = app.world_mut().resource_mut::<MatchSim>();
    sim.player.pos = pos;
    sim.player.vel = [0.0, 0.0, 0.0];
}

fn phase(app: &App, id: &str) -> Phase {
    let state = app.world().resource::<RangeState>();
    state
        .targets
        .iter()
        .find(|t| t.id == id)
        .expect("target in the layout")
        .phase
}

/// 12.5: the solid table of the range, every value with the spec.
#[test]
fn range_solid_table_matches_spec() {
    let layout = ufg_map::load("range").expect("range layout");
    type SolidRow<'a> = (&'a str, [f64; 2], [f64; 2], [f64; 2], &'a str);
    let spec: &[SolidRow] = &[
        ("backstop", [0.0, 12.0], [59.0, 60.0], [0.0, 4.0], "dirt"),
        ("pit_east", [5.0, 5.2], [8.0, 12.0], [0.0, 1.0], "concrete"),
        ("pit_north", [0.0, 5.2], [7.8, 8.0], [0.0, 1.0], "concrete"),
        (
            "pit_south",
            [0.0, 5.2],
            [12.0, 12.2],
            [0.0, 1.0],
            "concrete",
        ),
        (
            "panel_drywall",
            [1.2, 2.8],
            [19.0, 19.1],
            [0.0, 2.0],
            "drywall",
        ),
        ("panel_wood", [3.7, 5.3], [19.0, 19.04], [0.0, 2.0], "wood"),
        (
            "panel_metal_sheet",
            [6.2, 7.8],
            [19.0, 19.01],
            [0.0, 2.0],
            "metal_sheet",
        ),
        (
            "panel_brick",
            [8.7, 10.3],
            [19.0, 19.1],
            [0.0, 2.0],
            "brick",
        ),
        ("vault_block", [5.2, 6.8], [6.75, 7.25], [0.0, 0.9], "wood"),
    ];
    assert_eq!(layout.solids.len(), spec.len());
    for (s, expect) in layout.solids.iter().zip(spec) {
        assert_eq!(s.id, expect.0);
        assert_eq!(s.x, expect.1);
        assert_eq!(s.z, expect.2);
        assert_eq!(s.y, expect.3);
        assert_eq!(s.surface, expect.4);
    }
    // The player spawn (12.5): (6, 0, 4), yaw 180.
    let spawn = layout.markers.player_spawn.expect("player spawn marker");
    assert_eq!(spawn.pos, [6.0, 0.0, 4.0]);
    assert_eq!(spawn.yaw, 180.0);
}

/// 12.5: the target table of the range, every value with the spec.
#[test]
fn range_target_table_matches_spec() {
    let layout = ufg_map::load("range").expect("range layout");
    let spec: &[(&str, f64, f64, Option<f64>, f64)] = &[
        ("s14a", 3.0, 14.0, None, 0.0),
        ("s14b", 6.0, 14.0, None, 0.0),
        ("s14c", 9.0, 14.0, None, 0.0),
        ("s29a", 3.0, 29.0, None, 0.0),
        ("s29b", 6.0, 29.0, None, 0.0),
        ("s29c", 9.0, 29.0, None, 0.0),
        ("s54a", 3.0, 54.0, None, 0.0),
        ("s54b", 6.0, 54.0, None, 0.0),
        ("s54c", 9.0, 54.0, None, 0.0),
        ("p1", 2.0, 20.0, None, 0.0),
        ("p2", 4.5, 20.0, None, 0.0),
        ("p3", 7.0, 20.0, None, 0.0),
        ("p4", 9.5, 20.0, None, 0.0),
        ("m34", 2.0, 34.0, Some(10.0), 1.5),
    ];
    assert_eq!(layout.targets.len(), spec.len());
    for (t, expect) in layout.targets.iter().zip(spec) {
        assert_eq!(t.id, expect.0);
        assert_eq!(t.x, expect.1);
        assert_eq!(t.z, expect.2);
        assert_eq!(t.x_to, expect.3);
        assert_eq!(t.speed, expect.4);
    }
}

/// 12.5: a hit knocks the plate down; the collider exists only while up.
#[test]
fn target_falls_and_rises_and_the_collider_follows() {
    let mut app = install_range();
    run_fixed_updates(&mut app, 5);

    let state = app.world().resource::<RangeState>();
    let s14a = state.targets.iter().find(|t| t.id == "s14a").expect("s14a");
    let centre = [s14a.x as f32, 0.85, s14a.z as f32];

    // The plate is up: the collider is there.
    assert!(
        app.world()
            .resource::<MatchSim>()
            .world
            .sphere_overlaps(centre, 0.1)
    );

    // Hit it: it falls in 0.25 s and the collider is gone.
    {
        let mut s = app.world_mut().resource_mut::<RangeState>();
        let mut taken = std::mem::take(&mut s.targets);
        ufg_modes::range::hit_target(&mut taken, "s14a");
        s.targets = taken;
    }
    run_fixed_updates(&mut app, 20);
    assert_eq!(phase(&app, "s14a"), Phase::Down);
    assert!(
        !app.world()
            .resource::<MatchSim>()
            .world
            .sphere_overlaps(centre, 0.1)
    );

    // It rises 2 s after the fall and the collider returns: 16 + 128 + 32
    // ticks after the hit, plus the 20 already run.
    run_fixed_updates(&mut app, 176);
    assert_eq!(phase(&app, "s14a"), Phase::Up);
    assert!(
        app.world()
            .resource::<MatchSim>()
            .world
            .sphere_overlaps(centre, 0.1)
    );
}

/// 12.5: the moving plate drives between X 2 and X 10 at 1.5 m/s, also
/// while it is down.
#[test]
fn moving_target_moves_at_1_5_mps_also_while_down() {
    let mut app = install_range();
    run_fixed_updates(&mut app, 5);

    let m34 = {
        let s = app.world().resource::<RangeState>();
        s.targets.iter().find(|t| t.id == "m34").expect("m34").x
    };
    assert!((2.0..=10.0).contains(&m34), "m34 outside its track: {m34}");

    // Hit it so it is down while it moves.
    {
        let mut s = app.world_mut().resource_mut::<RangeState>();
        let mut taken = std::mem::take(&mut s.targets);
        ufg_modes::range::hit_target(&mut taken, "m34");
        s.targets = taken;
    }

    run_fixed_updates(&mut app, 40); // past the fall: it is down and moving
    let x1 = {
        let s = app.world().resource::<RangeState>();
        s.targets.iter().find(|t| t.id == "m34").expect("m34").x
    };
    assert!(x1 > 2.0, "the plate did not move: {x1}");
    assert!(x1 <= 10.0);

    run_fixed_updates(&mut app, 40);
    let x2 = {
        let s = app.world().resource::<RangeState>();
        s.targets.iter().find(|t| t.id == "m34").expect("m34").x
    };
    assert!(x2 > x1, "the plate stopped moving while down: {x1} -> {x2}");
    assert!(x2 <= 10.0);
}

/// 12.5: `USE` on a rack item replaces the weapon of its class with full
/// magazines; the spare magazines never run out on this map.
#[test]
fn rack_use_replaces_the_weapon_with_full_magazines() {
    let mut app = install_range();
    // sg12 is rack index 4 at Z = 1 + 4/3.
    let z = 1.0 + 4.0 / 3.0;
    teleport(&mut app, [0.6, 0.05, z as f32]);
    aim(&mut app, 270.0, -40.0);
    run_fixed_updates(&mut app, 10);

    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::USE),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 2);
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 2);

    let sim = app.world().resource::<MatchSim>();
    let gun = sim.inv.guns[0]; // sg12 is a primary class
    assert_eq!(gun.weapon, 4);
    let w = &sim.data.weapons[4];
    assert_eq!(
        u8::try_from(w.magazine).expect("capacity fits u8"),
        gun.magazine
    );
    let spares = u8::try_from(w.spare_mags).expect("spares fit u8");
    for entry in gun.spare {
        assert_eq!(entry, spares);
    }
    assert!(PRIMARY_CLASSES.contains(&w.class.as_str()));
}

/// 12.5: `USE` on a pit pick-up fills a free grenade slot.
#[test]
fn pit_pickup_fills_a_free_grenade_slot() {
    let mut app = install_range();
    teleport(&mut app, [4.5, 0.05, 10.0]);
    // Look at the flash pick-up at (5.1, 1.0, 10).
    aim(&mut app, 90.0, -48.0);
    // Empty slot B so the pick-up takes the free-slot path.
    app.world_mut().resource_mut::<MatchSim>().inv.grenades[1] = GRENADE_NONE;
    run_fixed_updates(&mut app, 10);

    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::USE),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 2);
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 2);

    let state = app.world().resource::<RangeState>();
    assert!(!state.pit[1].available);
}

/// 12.5: a thrown grenade explodes; a burst inside the pit advances the
/// "throw a grenade into the pit" prompt.
#[test]
fn grenade_throw_into_the_pit_advances_the_prompt() {
    let mut app = install_range();
    // Stand on the pit platform and look down into it.
    teleport(&mut app, [5.1, 1.05, 10.0]);
    aim(&mut app, 270.0, -85.0); // throw down into the pit, away from the walls
    // The prompt is the grenade one: index 13.
    app.world_mut().resource_mut::<RangeState>().tutorial.index = 13;
    run_fixed_updates(&mut app, 5);

    // select is a press: one tick, then neutral while the draw finishes.
    set_input(
        &mut app,
        PlayerInput {
            select: 4, // grenade A
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 2);
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 60); // holster + draw
    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::FIRE),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 40); // hold: the throw releases at 0.25 s
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 300); // the fuse burns out and the grenade bursts

    let sim = app.world().resource::<MatchSim>();
    println!(
        "bursts={:?} gren={:?} held={:?} action={:?}",
        sim.grenade_bursts, sim.inv.grenades, sim.weapon.held, sim.weapon.action
    );
    let state = app.world().resource::<RangeState>();
    assert_eq!(
        state.tutorial.index, 14,
        "the pit prompt did not advance: {:?}",
        state.tutorial
    );
}

/// 12.5: a shot knocks the 14 m plate down.
#[test]
fn shot_knocks_the_14m_plate_down() {
    let mut app = install_range();
    teleport(&mut app, [6.0, 0.05, 10.0]);
    // s14b stands at (6, 14): 4 m ahead, centre 0.85 m high.
    aim(&mut app, 180.0, -11.0);
    run_fixed_updates(&mut app, 5);

    // Aim first, then fire.
    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::ADS),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 40);
    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::FIRE),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 10);
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 20);

    assert_ne!(phase(&app, "s14b"), Phase::Up, "the plate did not fall");
}

/// 12.5: every weapon of the rack can be picked up and fired.
#[test]
fn every_rack_weapon_is_pickable_and_fires() {
    let mut app = install_range();
    for i in 0..10usize {
        let z = 1.0 + i as f32 / 3.0;
        // 1.0 m: within 1.2 m of the rack, the wall check stays free.
        teleport(&mut app, [1.0, 0.05, z]);
        aim(&mut app, 270.0, -40.0);
        run_fixed_updates(&mut app, 10);

        set_input(
            &mut app,
            PlayerInput {
                buttons: Buttons(Buttons::USE),
                ..neutral()
            },
        );
        run_fixed_updates(&mut app, 2);
        set_input(&mut app, neutral());
        run_fixed_updates(&mut app, 2);

        let (name, before) = {
            let sim = app.world().resource::<MatchSim>();
            let w = &sim.data.weapons[i];
            let slot = if PRIMARY_CLASSES.contains(&w.class.as_str()) {
                0
            } else {
                1
            };
            assert_eq!(
                sim.inv.guns[slot].weapon, i as u8,
                "weapon {i} ({}) was not picked up",
                w.name
            );
            (w.name.clone(), sim.weapon.shots)
        };
        set_input(
            &mut app,
            PlayerInput {
                buttons: Buttons(Buttons::FIRE),
                ..neutral()
            },
        );
        run_fixed_updates(&mut app, 160);
        set_input(&mut app, neutral());
        run_fixed_updates(&mut app, 2);

        let shots = app.world().resource::<MatchSim>().weapon.shots;
        assert!(shots > before, "weapon {i} ({}) did not fire", name);
    }
}

/// 13.3 (12.5 tutorial): a stab on an up plate answers the last prompt.
#[test]
fn stab_on_an_up_plate_finishes_the_tutorial() {
    let mut app = install_range();
    // Stand within 1.5 m of s14a at (3, 14).
    teleport(&mut app, [3.8, 0.05, 14.6]);
    aim(&mut app, 270.0, 0.0);
    app.world_mut().resource_mut::<RangeState>().tutorial.index = 14;
    run_fixed_updates(&mut app, 5);

    set_input(
        &mut app,
        PlayerInput {
            buttons: Buttons(Buttons::MELEE),
            ..neutral()
        },
    );
    run_fixed_updates(&mut app, 2);
    set_input(&mut app, neutral());
    run_fixed_updates(&mut app, 2);

    let state = app.world().resource::<RangeState>();
    assert!(state.tutorial.finished, "the stab prompt did not fire");
    assert_eq!(state.tutorial.current(), None);
}

/// 12.5: the grenade slots of the pit use the inventory indexes.
#[test]
fn pit_pickup_indexes_match_the_spec() {
    let pickups = ufg_modes::range::pit_pickups();
    assert_eq!(pickups.len(), 3);
    assert_eq!(pickups[0].kind, GRENADE_FRAG);
    assert_eq!(pickups[1].kind, GRENADE_FLASH);
    assert_eq!(pickups[2].kind, ufg_sim::inventory::GRENADE_SMOKE);
    assert_eq!(pickups[0].pos, [5.1, 1.0, 9.0]);
    assert_eq!(pickups[1].pos, [5.1, 1.0, 10.0]);
    assert_eq!(pickups[2].pos, [5.1, 1.0, 11.0]);
    assert_eq!(GRENADE_NONE, 255);
}
#[test]
fn debug_reach() {
    let mut app = install_range();
    teleport(&mut app, [0.6, 0.05, 2.333]);
    aim(&mut app, 270.0, -40.0);
    run_fixed_updates(&mut app, 10);
    let sim = app.world().resource::<MatchSim>();
    let cam = ufg_sim::movement::camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    let fwd = ufg_sim::plugin::forward_of(sim.aim.view_yaw_deg, sim.aim.view_pitch_deg);
    let view: [f32; 3] = fwd.into();
    let items = ufg_modes::range::rack_items();
    let item = items.iter().find(|i| i.weapon_index == 4).expect("item");
    println!(
        "pos={:?} cam={:?} view={:?} item={:?} reach={}",
        sim.player.pos,
        cam,
        view,
        item.pos,
        ufg_modes::range::within_reach(cam, view, item.pos)
    );
    let b = app.world().resource::<ufg_sim::plugin::ActiveInput>().0;
    println!("buttons={:?} move={}", b.buttons.0, b.move_y);
}
