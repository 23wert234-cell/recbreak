// NET-07 acceptance for SPEC.md 3.5 and 15-quality: a shot at an enemy moving
// sideways at 5 m/s, aimed at its drawn position, must hit in at least 95% of
// 200 trials with the average profile (at least 190). Every trial uses real
// match data and production simulation functions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use bevy::app::App;
use bevy::asset::AssetPlugin;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButton, MouseButtonInput};
use bevy::prelude::*;
use bevy::time::{Fixed, TimeUpdateStrategy};
use lightyear::core::time::PositiveTickDelta;
use lightyear::prelude::{InterpolationTimeline, LocalTimeline, NetworkTimeline};
use ufg::AppState;
use ufg::install_shell;
use ufg::install_window_parts;
use ufg::offline::install_offline_in_net;
use ufg_core::data::load_all;
use ufg_core::input::{Buttons, PlayerInput};
use ufg_modes::ModeId;
use ufg_net::prediction::NetProfile;
use ufg_sim::history::HitboxCache;
use ufg_sim::movement::{MoveInput, camera_position, step_lean, step_move};
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::{build_headless_app, no_timeline_wait};

const TRIALS: usize = 200;
/// Exactly 95% of 200, from SPEC.md 15-quality.
const MIN_HITS: usize = 190;
/// Warmup is an input scenario only; this test observes the real delays.
const FIRE_AT_TICK: u32 = 32;
const MAX_TRIAL_TICKS: u32 = 96;

#[derive(Resource)]
struct Trial {
    firing: bool,
    released: bool,
    body_hit: bool,
    reported_before_fire: f32,
    projectile_count: usize,
}

fn cooked_testbox() -> std::path::PathBuf {
    static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-net07-acceptance-{n}"));
    ufg_cook::cook::run(
        &ufg_cook::cook::Kind::Map,
        Some("testbox"),
        &ufg_cook::cook::Quality::Draft,
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
        &out,
    )
    .expect("cook testbox");
    out
}

fn current_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn headless_app(dir: std::path::PathBuf) -> App {
    let mut app = build_headless_app();
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(AssetPlugin {
        file_path: dir.to_string_lossy().into_owned(),
        ..AssetPlugin::default()
    });
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins(bevy::gltf::GltfPlugin::default());
    app.add_plugins(bevy::scene::ScenePlugin);
    app.add_plugins(bevy::world_serialization::WorldSerializationPlugin);
    app.add_plugins(bevy::mesh::MeshPlugin);
    app.add_plugins(bevy::camera::CameraPlugin);
    app.add_plugins(bevy::gizmos::GizmoPlugin);
    app.add_plugins(bevy::light::LightPlugin);
    app.init_asset::<bevy::shader::Shader>();
    app.add_plugins(bevy::pbr::PbrPlugin::default());
    install_shell(&mut app);
    install_window_parts(&mut app);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 64.0,
    )));
    install_offline_in_net(
        &mut app,
        "testbox",
        &dir,
        ModeId::Tdm,
        0,
        "regular",
        Some(NetProfile::by_name("average").expect("average profile")),
    )
    .expect("install offline average");
    no_timeline_wait(&mut app);
    app.insert_resource(Trial {
        firing: false,
        released: false,
        body_hit: false,
        reported_before_fire: 0.0,
        projectile_count: 0,
    });

    // Real mouse messages reach collect_input, ActionState and the native
    // PlayerInputMessage before the fixed simulation steps.
    app.add_systems(
        FixedPreUpdate,
        pulse_input
            .after(ufg::input::collect_input)
            .before(ufg::offline::push_action_state)
            .run_if(in_state(AppState::InMatch)),
    );
    app.add_systems(
        FixedPreUpdate,
        observe_native_input
            .after(ufg::offline::send_input)
            .run_if(in_state(AppState::InMatch)),
    );
    app.add_systems(
        FixedUpdate,
        verify_new_shot_delay
            .after(ufg_sim::plugin::weapon_set)
            .before(ufg_sim::plugin::projectile_set)
            .run_if(in_state(AppState::InMatch)),
    );
    app.add_systems(
        FixedUpdate,
        observe_body_hits
            .after(ufg_sim::plugin::projectile_set)
            .run_if(in_state(AppState::InMatch)),
    );
    app.add_systems(
        FixedUpdate,
        drive_sideways_enemy
            .after(ufg_sim::plugin::move_set)
            .before(ufg_sim::plugin::aim_set),
    );
    app.add_systems(
        FixedUpdate,
        aim_at_drawn_hitbox
            .after(ufg_sim::plugin::aim_set)
            .before(ufg_sim::plugin::weapon_set),
    );
    app.finish();
    app
}

fn pulse_input(
    mut trial: ResMut<Trial>,
    sim: Res<MatchSim>,
    mut messages: ResMut<Messages<MouseButtonInput>>,
) {
    if !trial.firing && sim.tick >= FIRE_AT_TICK {
        messages.write(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        trial.firing = true;
    } else if trial.firing && !trial.released {
        messages.write(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        trial.released = true;
    }
}

fn observe_native_input(
    mut trial: ResMut<Trial>,
    fixed_time: Res<bevy::time::Time<Fixed>>,
    local_timeline: Res<LocalTimeline>,
    interpolation_timeline: Res<InterpolationTimeline>,
) {
    let actual =
        ufg_net::lag::shot_delay_ticks(&fixed_time, &local_timeline, &interpolation_timeline);
    let expected = reported_delay_ticks(&fixed_time, &local_timeline, &interpolation_timeline);
    assert_eq!(
        actual, expected,
        "native input delay differs from its formula"
    );
    trial.reported_before_fire = actual;
}

fn verify_new_shot_delay(mut trial: ResMut<Trial>, sim: Res<MatchSim>) {
    if sim.projectiles.len() > trial.projectile_count {
        let shot_number = trial.projectile_count + 1;
        for (index, projectile) in sim.projectiles[trial.projectile_count..].iter().enumerate() {
            let number = shot_number + index;
            assert!(
                projectile.delay_ticks > 0.0,
                "fired shot must have positive delay"
            );
            assert!(projectile.delay_ticks <= ufg_net::lag::MAX_SHOT_DELAY);
            assert_eq!(
                projectile.delay_ticks, trial.reported_before_fire,
                "shot {number} does not retain the input interpolation delay",
            );
        }
    }
    trial.projectile_count = sim.projectiles.len();
}

fn observe_body_hits(sim: Res<MatchSim>, mut trial: ResMut<Trial>) {
    if sim
        .hits
        .iter()
        .any(|hit| matches!(hit, ufg_sim::projectile::Hit::Hitbox { slot: 1, .. }))
    {
        trial.body_hit = true;
    }
}

/// Move the real dummy with production movement functions. At north-facing yaw
/// zero, this input is pure sideways +X motion; its steady velocity is 5 m/s.
fn drive_sideways_enemy(mut sim: ResMut<MatchSim>) {
    if sim.tick < 2 || sim.dummy.is_none() {
        return;
    }
    let input = PlayerInput {
        move_x: 127,
        buttons: Buttons(Buttons::WALK),
        ..PlayerInput::default()
    };
    let movement = MoveInput {
        input: &input,
        view_yaw_deg: 0.0,
        ads_t: 0.0,
        weapon_mass_kg: sim.held_mass_kg(),
    };
    let moved = step_move(sim.dummy.as_ref().unwrap(), &movement, &sim.cfg, &sim.world);

    // The local dummy otherwise receives an idle movement step after this
    // driver, which would brake the injected sideways speed to zero.
    *sim.dummy.as_mut().unwrap() = step_lean(&moved, &movement, &sim.cfg, &sim.world);
    sim.dummy_yaw_deg = 0.0;
}

/// Chest centre at a tick selected through the real hitbox history. This is
/// geometry lookup for aiming, not another implementation of hitboxes or lag.
fn history_chest(sim: &MatchSim, target_tick: f32) -> Option<Vec3> {
    let pose = sim.hitbox_history.pose_at(1, target_tick)?;
    let index = sim
        .data
        .hitboxes
        .stand
        .iter()
        .position(|c| c.name == "chest")?;
    let capsule = &pose.capsules[index];
    let center = [
        (capsule.a[0] + capsule.b[0]) / 2.0,
        (capsule.a[1] + capsule.b[1]) / 2.0,
        (capsule.a[2] + capsule.b[2]) / 2.0,
    ];
    Some(Vec3::new(
        center[0] as f32,
        center[1] as f32,
        center[2] as f32,
    ))
}

/// Chest centre at N - reported_delay from the real hitbox history. There is no
/// extrapolation: a zero-delay shot aims at the current pose in aim_set itself.
fn drawn_chest(sim: &MatchSim) -> Option<Vec3> {
    let target = f64::from(sim.tick) - f64::from(sim.shot_delay_ticks.max(0.0));
    if sim.shot_delay_ticks == 0.0 && target == f64::from(sim.tick) {
        return None;
    }
    history_chest(sim, target as f32)
}

fn aim_at_drawn_hitbox(mut sim: ResMut<MatchSim>) {
    let Some(chest) = drawn_chest(&sim) else {
        return;
    };
    let camera = camera_position(
        sim.player.pos,
        sim.player.stance_t,
        sim.aim.view_yaw_deg,
        sim.player.lean,
        &sim.cfg,
    );
    let direction = chest - Vec3::from(camera);
    let yaw = direction.x.atan2(-direction.z).to_degrees();
    let horizontal = (direction.x * direction.x + direction.z * direction.z).sqrt();
    let pitch = if horizontal > 0.0 {
        (direction.y / horizontal).atan().to_degrees()
    } else {
        0.0
    };
    sim.aim.view_yaw_deg = yaw;
    sim.aim.view_pitch_deg = pitch.clamp(-89.0, 89.0);
    sim.aim.off_yaw_deg = 0.0;
    sim.aim.off_pitch_deg = 0.0;
}

/// Independent observation of the native input delay; production stamping is
/// exercised by send_input and checked against this raw timeline calculation.
fn reported_delay_ticks(
    fixed_time: &bevy::time::Time<Fixed>,
    local_timeline: &LocalTimeline,
    interpolation_timeline: &InterpolationTimeline,
) -> f32 {
    let delay = local_timeline.instant(fixed_time) - interpolation_timeline.now();
    if delay.is_negative() {
        return 0.0;
    }
    let reported: PositiveTickDelta = delay.into();
    let mut total = reported.tick_diff() as f32;
    let overstep = reported.overstep().to_f32();
    if !reported.overstep().value().is_zero() {
        total += 1.0 - overstep;
    }
    total.min(16.0)
}

/// Bevy's fixed-update call chain exceeds libtest's default thread stack in
/// this long acceptance run. Keep the unchanged 200-trial check on a dedicated
/// large-stack thread rather than shrinking or removing its work.
#[test]
fn sideways_5m_s_average_profile_hits_at_least_95_percent() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(run_acceptance)
        .expect("acceptance thread starts")
        .join()
        .expect("acceptance thread completed without panicking");
}

fn run_acceptance() {
    let dir = cooked_testbox();
    // SAFETY: this single-threaded integration test sets a process-wide env var.
    unsafe { std::env::set_var("UFG_COOKED", &dir) };
    let mut app = headless_app(dir);
    let mut startup_ticks = 0;
    while current_state(&app) != AppState::InMatch {
        app.update();
        std::thread::sleep(Duration::from_secs_f64(1.0 / 64.0));
        startup_ticks += 1;
        assert!(startup_ticks <= 256, "headless app did not reach InMatch");
    }

    let (base_map, base_config) = {
        let sim = app.world().resource::<MatchSim>();
        (sim.map.clone(), sim.cfg.clone())
    };
    let mut hits = 0;
    let mut bad_speed = 0;
    let mut missing_shots = 0;
    let mut delays = Vec::with_capacity(TRIALS);

    for trial in 0..TRIALS {
        let data = load_all().expect("load real match data");
        let inventory =
            ufg_sim::inventory::inventory_at_spawn(&ufg_sim::inventory::default_loadout(), &data)
                .expect("real spawn inventory");
        let mut cfg = base_config.clone();
        cfg.movement.slow_walk = 5.0;
        cfg.movement.strafe_factor = 1.0;
        // The local dummy otherwise receives an idle movement step after this
        // driver, which would brake the injected sideways speed to zero.
        cfg.movement.ground_braking = 0.0;
        cfg.movement.weapon_mass_factor_per_kg = 0.0;
        app.insert_resource(MatchSim::new(
            base_map.clone(),
            cfg,
            [4.0, 0.2, 16.0],
            0.0,
            Some([4.0, 0.2, 4.0]),
            data,
            inventory,
        ));
        app.insert_resource(HitboxCache::default());
        *app.world_mut().resource_mut::<Trial>() = Trial {
            firing: false,
            released: false,
            body_hit: false,
            reported_before_fire: 0.0,
            projectile_count: 0,
        };
        *app.world_mut().resource_mut::<ufg::input::CurrentInput>() =
            ufg::input::CurrentInput(PlayerInput {
                buttons: Buttons(Buttons::ADS),
                ..PlayerInput::default()
            });

        let mut shot_delay = None;
        let mut speed_ok = true;
        let mut hit = false;
        for tick in 0..MAX_TRIAL_TICKS {
            app.update();
            // Alternate elapsed time to exercise both whole and fractional
            // native interpolation delays without assigning a fixed value.
            let sleep = if trial % 2 == 0 {
                1.0 / 64.0
            } else {
                3.0 / 64.0
            };
            // Timing variation is only needed to observe the input stamp.
            // Once the shot exists its retained delay is checked every tick,
            // so ballistic flight can run without waiting on wall time.
            if shot_delay.is_none() {
                std::thread::sleep(Duration::from_secs_f64(sleep));
            }

            let sim = app.world().resource::<MatchSim>();
            if sim.tick >= FIRE_AT_TICK {
                let sideways = sim.dummy.as_ref().unwrap().vel[0];
                speed_ok &= (sideways - 5.0).abs() < 0.001;
            }
            if shot_delay.is_none() && !sim.projectiles.is_empty() {
                let observed = sim.projectiles[0].delay_ticks;
                assert!(observed > 0.0, "native input delay must be positive");
                assert!(observed <= ufg_net::lag::MAX_SHOT_DELAY);
                delays.push(observed);
                shot_delay = Some(observed);
            }
            if let Some(expected) = shot_delay {
                for projectile in &sim.projectiles {
                    assert_eq!(
                        projectile.delay_ticks, expected,
                        "a fired shot must retain its delay for the whole flight"
                    );
                }
            }
            if app.world().resource::<Trial>().body_hit {
                hit = true;
                break;
            }
            if shot_delay.is_some() && tick > FIRE_AT_TICK + 48 {
                break;
            }
        }

        match (shot_delay, hit) {
            (Some(_), true) => hits += 1,
            (Some(_), false) => {}
            (None, _) => missing_shots += 1,
        }
        if !speed_ok {
            bad_speed += 1;
        }
        assert!(
            shot_delay.is_some(),
            "trial {trial} did not fire a delayed shot"
        );
        assert!(speed_ok, "the enemy must move sideways at exactly 5 m/s");
        if (trial + 1) % 50 == 0 {
            eprintln!("NET-07 completed {} trials; hits so far: {hits}", trial + 1);
        }
    }

    let min_delay = delays.iter().copied().reduce(f32::min).unwrap();
    let max_delay = delays.iter().copied().reduce(f32::max).unwrap();
    let fractional = delays.iter().filter(|d| d.fract() != 0.0).count();
    eprintln!("NET-07 acceptance: {hits}/{TRIALS} body hits");
    eprintln!(
        "missing shots: {missing_shots}; speed failures: {bad_speed}; native delay range \
         {min_delay:.6}..{max_delay:.6}; fractional observations: {fractional}"
    );

    assert_eq!(
        missing_shots, 0,
        "every trial must fire a real delayed shot"
    );
    assert_eq!(
        bad_speed, 0,
        "the enemy must move sideways at exactly 5 m/s"
    );
    assert!(
        fractional > 0,
        "the average client must exercise sub-tick delays"
    );
    assert!(
        hits >= MIN_HITS,
        "at least 190 of 200 shots must hit: {hits}"
    );
}
