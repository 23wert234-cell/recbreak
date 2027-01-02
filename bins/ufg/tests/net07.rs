//! NET-07: a human shot uses the network's reported interpolation delay
//! (SPEC.md 3.5). This baseline drives the actual weapon system through
//! real mouse and `PlayerInput` messages; it observes the reported delay.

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
use ufg_modes::ModeId;
use ufg_net::prediction::NetProfile;
use ufg_testkit::headless::build_headless_app;

static TEMP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Resource, Default)]
struct FireOnce {
    armed: bool,
    pressed: bool,
}

fn repo_cooked_dir() -> std::path::PathBuf {
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let out = std::env::temp_dir().join(format!("ufg-net07-testbox-{n}"));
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

fn headless_app(profile: NetProfile) -> App {
    let dir = repo_cooked_dir();
    // SAFETY: tests are single-threaded here; the variable is process-wide.
    unsafe { std::env::set_var("UFG_COOKED", &dir) };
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
        Some(profile),
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    // A single real mouse pulse, processed by Bevy's normal input system.
    app.add_systems(
        FixedPreUpdate,
        drive_input
            .after(ufg::input::collect_input)
            .run_if(in_state(AppState::InMatch)),
    );
    app.insert_resource(FireOnce {
        armed: true,
        pressed: false,
    });
    app.finish();
    app
}

fn drive_input(
    sim: Res<ufg_sim::plugin::MatchSim>,
    mut messages: ResMut<Messages<MouseButtonInput>>,
    mut pulse: ResMut<FireOnce>,
) {
    if pulse.armed && sim.tick >= 16 {
        messages.write(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        pulse.pressed = true;
        pulse.armed = false;
    } else if pulse.pressed {
        messages.write(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        pulse.pressed = false;
    }
}

fn reported_delay_ticks(app: &App) -> f32 {
    let world = app.world();
    // This is exactly the computation that stamps InputMessage in
    // lightyear_inputs::client::send_input_messages. The local client does not
    // store an InterpolationDelay component; the server stores it on its input
    // entity, so a standalone test cannot read the sender's component.
    let fixed_time = world.resource::<bevy::time::Time<Fixed>>();
    let local_timeline = world.resource::<LocalTimeline>();
    let interpolation_timeline = world.resource::<InterpolationTimeline>();
    let delay = local_timeline.instant(fixed_time) - interpolation_timeline.now();
    if delay.is_negative() {
        return 0.0;
    }
    // PositiveTickDelta stores a whole-tick part and an overstep towards the
    // next tick. Subtracting it from Tick(3) gives (0, 0.6) for 2.4 ticks:
    // the fractional contribution is one minus the stored overstep.
    let reported: PositiveTickDelta = delay.into();
    let mut total = reported.tick_diff() as f32;
    let overstep = reported.overstep().to_f32();
    if !reported.overstep().value().is_zero() {
        total += 1.0 - overstep;
    }
    total.min(16.0)
}

#[test]
fn human_shot_uses_reported_delay() {
    let mut app = headless_app(NetProfile::by_name("lan").expect("lan profile"));
    let mut ticks = 0;
    while current_state(&app) != AppState::InMatch && ticks < 64 * 3 {
        app.update();
        std::thread::sleep(Duration::from_secs_f64(1.0 / 64.0));
        ticks += 1;
    }
    assert_eq!(current_state(&app), AppState::InMatch);

    for _ in 0..96 {
        app.update();
        std::thread::sleep(Duration::from_secs_f64(1.0 / 64.0));
        let sim = app.world().resource::<ufg_sim::plugin::MatchSim>();
        if !sim.projectiles.is_empty() {
            let expected = reported_delay_ticks(&app);
            eprintln!("native reported shot delay: {expected:.6} ticks");
            assert!(
                expected > 0.0,
                "the native delay must be positive after warmup"
            );
            let projectile = &sim.projectiles[0];
            assert_eq!(
                projectile.delay_ticks, expected,
                "a human shot must retain the reported sub-tick delay"
            );
            return;
        }
    }
    panic!("the real FIRE pulse did not create a projectile");
}
