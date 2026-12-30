//! REN-03 (SPEC.md 4.7, 4.8): the camera placement values, the motion
//! layers and the two "Done when" proofs — mouse movement shows in the
//! same frame, and the `camera_motion` setting at 0 % removes all motion.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::{App, Startup, Update};
use bevy::math::Vec3;
use bevy::prelude::*;
use ufg_core::data::{CAMERA_RON, Camera, PLAYER_RON, Player, Section, parse_file};
use ufg_render::camera::*;
use ufg_render::{LensMaterial, MousePending, RenderPlugin, WorldCamera};

fn section_name(section: &Section) -> &'static str {
    match section {
        Section::Player(_) => "player",
        Section::Camera(_) => "camera",
        _ => "other",
    }
}

fn camera_cfg() -> Camera {
    match parse_file("camera.ron", CAMERA_RON) {
        Ok(Section::Camera(c)) => c,
        Ok(other) => panic!("expected camera.ron, got {:?}", section_name(&other)),
        Err(e) => panic!("camera.ron: {e}"),
    }
}

fn player_cfg() -> Player {
    match parse_file("player.ron", PLAYER_RON) {
        Ok(Section::Player(p)) => p,
        Ok(other) => panic!("expected player.ron, got {:?}", section_name(&other)),
        Err(e) => panic!("player.ron: {e}"),
    }
}

fn rest_player() -> ViewPlayer {
    let mut player = ViewPlayer::default();
    player.motor.grounded = true;
    player
}

/// Every value of the 4.7 table and the 4.8 table against the spec.
#[test]
fn camera_ron_matches_spec_tables() {
    let c = camera_cfg();
    // 4.7: Near plane 0.03 m, Far plane 250 m.
    assert!(
        (c.near_plane - 0.03).abs() < 1e-9,
        "near_plane {}",
        c.near_plane
    );
    assert!(
        (c.far_plane - 250.0).abs() < 1e-9,
        "far_plane {}",
        c.far_plane
    );
    // 4.8: lerp(1, 0.25, ads_t).
    assert!(
        (c.ads_motion_multiplier - 0.25).abs() < 1e-9,
        "ads_motion_multiplier {}",
        c.ads_motion_multiplier
    );
    // 4.8 Steps: 1.45 m cycle, −0.028 / 0.016 m, 0.6° / 0.35°, v ≤ 5.0,
    // sprint ×1.9 and 1.1° extra yaw.
    assert!((c.steps.cycle_distance - 1.45).abs() < 1e-9);
    assert!((c.steps.vertical_amplitude - 0.028).abs() < 1e-9);
    assert!((c.steps.sideways_amplitude - 0.016).abs() < 1e-9);
    assert!((c.steps.roll_deg - 0.6).abs() < 1e-9);
    assert!((c.steps.pitch_deg - 0.35).abs() < 1e-9);
    assert!((c.steps.speed_limit - 5.0).abs() < 1e-9);
    assert!((c.steps.sprint_multiplier - 1.9).abs() < 1e-9);
    assert!((c.steps.sprint_extra_yaw_deg - 1.1).abs() < 1e-9);
    // 4.8 Breathing: 0.18° at 0.25 Hz; at stamina 0: 0.6° at 0.6 Hz.
    assert!((c.breathing.pitch_deg - 0.18).abs() < 1e-9);
    assert!((c.breathing.frequency_hz - 0.25).abs() < 1e-9);
    assert!((c.breathing.tired_pitch_deg - 0.6).abs() < 1e-9);
    assert!((c.breathing.tired_frequency_hz - 0.6).abs() < 1e-9);
    // 4.8 Turn lag: ω = 28 rad/s, maximum lag 2.5°.
    assert!((c.turn_lag.omega - 28.0).abs() < 1e-9);
    assert!((c.turn_lag.max_lag_deg - 2.5).abs() < 1e-9);
    // 4.8 Mount wobble: ω = 46 rad/s, ζ = 0.35, at most 1.2° and 8 mm.
    assert!((c.mount_wobble.omega - 46.0).abs() < 1e-9);
    assert!((c.mount_wobble.zeta - 0.35).abs() < 1e-9);
    assert!((c.mount_wobble.max_deg - 1.2).abs() < 1e-9);
    assert!((c.mount_wobble.max_mm - 8.0).abs() < 1e-9);
    // 4.8 Shot: 14°/s pitch, ±8°/s roll, weapon kick / 1.1°.
    assert!((c.shot.pitch_deg_per_s - 14.0).abs() < 1e-9);
    assert!((c.shot.roll_deg_per_s - 8.0).abs() < 1e-9);
    assert!((c.shot.kick_divisor_deg - 1.1).abs() < 1e-9);
    // 4.8 Landing: 6 mm and 0.8° per m/s of impact speed.
    assert!((c.landing.mm_per_m_per_s - 6.0).abs() < 1e-9);
    assert!((c.landing.deg_per_m_per_s - 0.8).abs() < 1e-9);
    // 4.8 Explosion: 40°/s · sat(1 − distance / 20 m).
    assert!((c.explosion.deg_per_s - 40.0).abs() < 1e-9);
    assert!((c.explosion.radius - 20.0).abs() < 1e-9);
    // 4.8 Hit: 25°/s away from the shot direction.
    assert!((c.hit.deg_per_s - 25.0).abs() < 1e-9);
    // 4.8 Death: box 6 × 8 × 3 cm, 0.2 kg.
    assert_eq!(c.death.box_cm, vec![6.0, 8.0, 3.0]);
    assert!((c.death.mass_kg - 0.2).abs() < 1e-9);
}

/// The camera values of `player.ron` against the spec (4.3 body table,
/// 4.4 lean table).
#[test]
fn player_ron_camera_values_match_spec() {
    let p = player_cfg();
    assert!((p.body.camera_height_stand - 1.62).abs() < 1e-9);
    assert!((p.body.camera_height_crouch - 1.05).abs() < 1e-9);
    assert!((p.body.camera_forward_offset - 0.08).abs() < 1e-9);
    assert!((p.lean.camera_offset_sideways - 0.32).abs() < 1e-9);
    assert!((p.lean.camera_offset_down - 0.06).abs() < 1e-9);
    assert!((p.lean.camera_roll_deg - 14.0).abs() < 1e-9);
    assert!((p.movement.walk - 2.6).abs() < 1e-9);
}

/// 4.8: every layer is multiplied by the `camera_motion` setting times
/// `lerp(1, 0.25, ads_t)`.
#[test]
fn motion_scale_matches_spec() {
    let cam = camera_cfg();
    assert!((motion_scale(1.0, 0.0, &cam) - 1.0).abs() < 1e-6);
    assert!((motion_scale(1.0, 1.0, &cam) - 0.25).abs() < 1e-6);
    assert!((motion_scale(0.5, 1.0, &cam) - 0.125).abs() < 1e-6);
    assert_eq!(motion_scale(0.0, 0.0, &cam), 0.0);
    assert_eq!(motion_scale(0.0, 1.0, &cam), 0.0);
}

/// 4.8 Steps at the spec amplitudes: phase `π/4` at the walk speed gives
/// vertical −0.028·sin φ, sideways 0.016·sin φ, roll 0.6°·sin φ, pitch
/// 0.35°·sin 2φ; sprint multiplies the step values by 1.9 and adds
/// 1.1°·sin φ yaw without a speed factor.
#[test]
fn steps_layer_matches_spec() {
    let cam = camera_cfg();
    let cfg = player_cfg();
    let mut motion = CameraMotion::default();
    let mut motor = rest_player().motor;
    motor.vel = [2.6, 0.0, 0.0];
    // phase = 1/8 cycle → sin φ = √2/2, sin 2φ = 1.
    let dt = 0.125 * (cam.steps.cycle_distance as f32) / 2.6;
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let (v, side, roll, pitch, yaw) = steps_layer(&mut motion, &motor, &cfg, &cam, dt, 1.0);
    assert!((v - (-0.028 * s)).abs() < 1e-5, "vertical {v}");
    assert!((side - 0.016 * s).abs() < 1e-5, "sideways {side}");
    assert!((roll - 0.6 * s).abs() < 1e-5, "roll {roll}");
    assert!((pitch - 0.35).abs() < 1e-5, "pitch {pitch}");
    assert_eq!(yaw, 0.0);

    // Sprint: step values ×1.9, extra yaw 1.1°·sin φ.
    let mut motion = CameraMotion::default();
    motor.sprinting = true;
    let (_, side_s, roll_s, pitch_s, yaw_s) = steps_layer(&mut motion, &motor, &cfg, &cam, dt, 1.0);
    assert!(
        (side_s - 0.016 * s * 1.9).abs() < 1e-5,
        "sprint sideways {side_s}"
    );
    assert!(
        (roll_s - 0.6 * s * 1.9).abs() < 1e-5,
        "sprint roll {roll_s}"
    );
    assert!(
        (pitch_s - 0.35 * 1.9).abs() < 1e-5,
        "sprint pitch {pitch_s}"
    );
    assert!((yaw_s - 1.1 * s).abs() < 1e-5, "sprint yaw {yaw_s}");
}

/// 4.8 Steps: `v` is limited to 5.0 m/s.
#[test]
fn steps_speed_is_limited() {
    let cam = camera_cfg();
    let cfg = player_cfg();
    let mut motion = CameraMotion::default();
    let mut motor = rest_player().motor;
    motor.vel = [100.0, 0.0, 0.0];
    let dt = 0.125 * (cam.steps.cycle_distance as f32) / 2.6;
    let (_, _, _, _, _) = steps_layer(&mut motion, &motor, &cfg, &cam, dt, 1.0);
    // The phase advanced by 5.0·dt/1.45 cycles, not 100·dt/1.45.
    let expected_phase = 5.0 * dt / (cam.steps.cycle_distance as f32);
    assert!((motion.step_phase - expected_phase).abs() < 1e-6);
}

/// 4.8 Breathing: 0.18° at 0.25 Hz; at stamina 0, 0.6° at 0.6 Hz.
#[test]
fn breathing_matches_spec() {
    let cam = camera_cfg();
    let mut motion = CameraMotion::default();
    let mut motor = rest_player().motor;
    // One second at 0.25 Hz is a quarter period: sin = 1.
    let full = breathing_layer(&mut motion, &motor, &cam, 1.0, 1.0);
    assert!((full - 0.18).abs() < 1e-5, "full {full}");
    motor.stamina = 0.0;
    let mut tired_motion = CameraMotion::default();
    let tired = breathing_layer(&mut tired_motion, &motor, &cam, 1.0, 1.0);
    let expected = 0.6 * (std::f32::consts::TAU * 0.6 * 1.0).sin();
    assert!((tired - expected).abs() < 1e-5, "tired {tired}");
    // The setting scales every layer.
    let mut motion = CameraMotion::default();
    let scaled = breathing_layer(&mut motion, &motor, &cam, 1.0, 0.0);
    assert_eq!(scaled, 0.0);
}

/// 4.8 Turn lag: a critically damped spring (ω = 28 rad/s) with the lag
/// limited to 2.5°.
#[test]
fn turn_lag_matches_spec() {
    let cam = camera_cfg();
    let mut motion = CameraMotion::default();
    // One huge frame: the spring cannot follow, the lag clamps to 2.5°
    // (it overshoots the target, the deviation stays within the limit).
    let (_, _) = turn_lag(&mut motion, 90.0, 0.0, &cam, 1.0, 1.0);
    assert!(
        (motion.lag_yaw - 90.0).abs() <= 2.5 + 1e-3,
        "lag {}",
        motion.lag_yaw
    );
    // Over time the spring settles on the target.
    for _ in 0..300 {
        turn_lag(&mut motion, 90.0, 0.0, &cam, 1.0 / 64.0, 1.0);
    }
    assert!(
        (motion.lag_yaw - 90.0).abs() < 0.01,
        "settled {}",
        motion.lag_yaw
    );
}

/// 4.8 Mount wobble: springs driven by the body acceleration, limited
/// to 1.2° and 8 mm.
#[test]
fn mount_wobble_matches_spec() {
    let cam = camera_cfg();
    let mut motion = CameraMotion::default();
    let mut motor = rest_player().motor;
    motor.vel = [2.6, 0.0, 0.0];
    // First frame: the acceleration jump drives the forward spring.
    let (pitch, roll, pos) = mount_wobble(&mut motion, &motor, &cam, 1.0 / 64.0, 1.0);
    assert!(pitch > 0.0, "forward accel drives pitch, got {pitch}");
    assert!(pitch <= cam.mount_wobble.max_deg as f32 + 1e-6);
    assert!(roll.abs() < 1e-6, "no sideways accel, got {roll}");
    assert!(pos.abs() < 1e-6, "no vertical accel, got {pos}");
}

/// 4.8 Shot, Landing, Explosion, Hit impulses with the spec numbers.
#[test]
fn impulses_match_spec() {
    let cam = camera_cfg();
    let mut motion = CameraMotion::default();
    push_shot(&mut motion, 2.2, &cam); // kick 2.2° = 2 × 1.1°
    assert!(
        (motion.wob_pitch_v - 28.0).abs() < 1e-4,
        "shot pitch {}",
        motion.wob_pitch_v
    );
    assert!(
        (motion.wob_roll_v - 16.0).abs() < 1e-4,
        "shot roll {}",
        motion.wob_roll_v
    );

    let mut motion = CameraMotion::default();
    push_landing(&mut motion, 3.0, &cam);
    assert!(
        (motion.wob_pos_v - 0.018).abs() < 1e-6,
        "landing pos {}",
        motion.wob_pos_v
    );
    assert!(
        (motion.wob_roll_v - 2.4).abs() < 1e-6,
        "landing roll {}",
        motion.wob_roll_v
    );

    let mut motion = CameraMotion::default();
    push_explosion(&mut motion, 10.0, &cam); // sat(1 − 10/20) = 0.5
    assert!(
        (motion.wob_pitch_v - 20.0).abs() < 1e-4,
        "explosion {}",
        motion.wob_pitch_v
    );
    let mut motion = CameraMotion::default();
    push_explosion(&mut motion, 25.0, &cam); // beyond the radius: nothing
    assert!(motion.wob_pitch_v.abs() < 1e-6);

    let mut motion = CameraMotion::default();
    push_hit(&mut motion, Vec3::X, &cam);
    assert!(
        (motion.wob_roll_v - 25.0).abs() < 1e-4,
        "hit roll {}",
        motion.wob_roll_v
    );
}

/// 4.7 step smoothing: opposite sign, ±0.35 m limit, `exp(−dt/0.08 s)`
/// decay per rendered frame.
#[test]
fn step_smoothing_matches_spec() {
    let cfg = player_cfg();
    let mut motion = CameraMotion::default();
    let mut motor = rest_player().motor;
    motor.pos = [0.0, 18.0, 0.0];
    motion.prev_height = 18.0;
    let _ = step_smoothing(&mut motion, &motor, &cfg, 0.0);
    // Second grounded tick, body height jumps 0.2 m onto a ledge.
    motor.pos[1] = 18.2;
    let height = step_smoothing(&mut motion, &motor, &cfg, 0.0);
    assert!(
        (motion.step_offset - (-0.2)).abs() < 1e-5,
        "offset {}",
        motion.step_offset
    );
    // The returned camera height carries the opposite sign: 1.62 − 0.2.
    assert!((height - 1.42).abs() < 1e-5, "height {height}");
    // Decay: exp(−0.08/0.08) = 1/e.
    let height = step_smoothing(&mut motion, &motor, &cfg, 0.08);
    let expected_offset = -0.2 * (-1.0f32).exp();
    assert!(
        (motion.step_offset - expected_offset).abs() < 1e-5,
        "decayed {}",
        motion.step_offset
    );
    let expected_height = 1.62 + expected_offset;
    assert!(
        (height - expected_height).abs() < 1e-5,
        "decayed height {height}"
    );
    // The limit is ±0.35 m: a 30 m jump clamps to −0.35.
    let mut motion = CameraMotion::default();
    motor.pos = [0.0, 0.0, 0.0];
    motion.prev_height = 0.0;
    let _ = step_smoothing(&mut motion, &motor, &cfg, 0.0);
    motor.pos[1] = 30.0;
    let _ = step_smoothing(&mut motion, &motor, &cfg, 0.0);
    assert!(
        (motion.step_offset - (-0.35)).abs() < 1e-5,
        "clamped {}",
        motion.step_offset
    );
    let _ = step_smoothing(&mut motion, &motor, &cfg, 0.0);
    assert!(
        (motion.step_offset - (-0.35)).abs() < 1e-5,
        "clamped {}",
        motion.step_offset
    );
}

/// "Setting 0 % removes all motion": with `camera_motion` 0 the
/// placement is exactly the base of 4.7 step 3 — body position, camera
/// height, forward offset, lean offset — with no motion layer.
#[test]
fn camera_motion_zero_removes_all_motion() {
    let cfg = player_cfg();
    let cam = camera_cfg();
    let mut player = rest_player();
    player.motor.pos = [10.0, 18.0, 20.0];
    player.motor.lean = 1.0;
    player.motor.vel = [2.6, 0.0, 0.0];
    player.motor.sprinting = true;
    player.motor.stamina = 0.0;
    player.aim.view_yaw_deg = 90.0;
    player.aim.view_pitch_deg = 10.0;
    let mut motion = CameraMotion::default();
    let place = view_placement(&mut player, &mut motion, &cfg, &cam, 0.0, 1.0 / 64.0);

    // Base position: body + height + forward + lean offsets, hand built
    // from the spec tables (1.62, 0.08, 0.32, 0.06).
    let expected_pos = Vec3::new(10.0, 18.0, 20.0)
        + Vec3::Y * 1.62
        + Vec3::X * 0.08 // yaw 90° faces east (+X)
        + Vec3::Z * 0.32 // full lean right: sideways +Z, down 0.06
        - Vec3::Y * 0.06;
    assert!(
        (place.position - expected_pos).length() < 1e-4,
        "position {:?} != {:?}",
        place.position,
        expected_pos
    );
    // Base rotation: yaw 90°, pitch 10°, lean roll 14° (1.12 order).
    let expected_rot = Quat::from_rotation_y(-90.0f32.to_radians())
        * Quat::from_rotation_x(10.0f32.to_radians())
        * Quat::from_rotation_z(-14.0f32.to_radians());
    assert!(
        place.rotation.angle_between(expected_rot).abs() < 1e-4,
        "rotation {:?}",
        place.rotation
    );
}

/// 4.8 Death: the camera detaches and falls with gravity until respawn.
#[test]
fn death_camera_falls() {
    let cfg = player_cfg();
    let cam = camera_cfg();
    let mut player = rest_player();
    player.dead = true;
    player.dead_pos = Vec3::new(5.0, 19.0, 5.0);
    let mut motion = CameraMotion::default();
    let place = view_placement(&mut player, &mut motion, &cfg, &cam, 1.0, 0.1);
    // v = −9.81·0.1 = −0.981; the fall is −0.0981 m.
    assert!(
        (player.dead_vel - (-0.981)).abs() < 1e-4,
        "vel {}",
        player.dead_vel
    );
    assert!(
        (place.position.y - 19.0 + 0.0981).abs() < 1e-4,
        "pos {:?}",
        place.position
    );
}

/// "Mouse movement shows in the same frame": a mouse event sent before a
/// rendered frame moves the world camera in that frame (4.7 step 2 runs
/// the pending delta through `step_aim`), and the near and far planes
/// come from `data/camera.ron` (4.7 table).
#[test]
fn mouse_moves_the_camera_in_the_same_frame() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    // Bug #47: the camera shows the counts no tick has taken, held in
    // `MousePending`.
    app.init_resource::<MousePending>();
    // MinimalPlugins has no AssetPlugin: the embedded shader registry and
    // the asset resources the plugin build and setup system need must
    // exist before RenderPlugin::build runs.
    app.add_plugins(bevy::asset::AssetPlugin::default());
    app.init_resource::<Assets<Image>>();
    app.init_resource::<Assets<Mesh>>();
    app.init_resource::<Assets<LensMaterial>>();
    app.add_plugins(RenderPlugin);
    app.world_mut().run_schedule(Startup);

    // Frame 1: the data loads and the camera is placed at rest.
    app.world_mut().run_schedule(Update);
    let before = {
        let mut query = app.world_mut().query::<(&Transform, &WorldCamera)>();
        query
            .iter(app.world())
            .next()
            .map(|(transform, _)| transform.rotation)
            .expect("world camera")
    };

    // A mouse delta of 400°: the elliptical limit (9° hip yaw) overflows
    // into the view, so the view yaw jumps by ~391° in this frame.
    app.world_mut().resource_mut::<MousePending>().counts = [f64::from(400.0 / DEG_PER_COUNT), 0.0];

    // Frame 2: the same frame carries the movement.
    app.world_mut().run_schedule(Update);
    let after = {
        let mut query = app.world_mut().query::<(&Transform, &WorldCamera)>();
        query
            .iter(app.world())
            .next()
            .map(|(transform, _)| transform.rotation)
            .expect("world camera")
    };

    let yaw_change = after.angle_between(before);
    assert!(
        yaw_change > 6.0f32.to_radians(),
        "the camera did not move in the same frame: {:?}",
        after.angle_between(before)
    );

    // 4.7 table: near 0.03 m, far 250 m on the world camera.
    let projection = {
        let mut query = app.world_mut().query::<(&Projection, &WorldCamera)>();
        query
            .iter(app.world())
            .next()
            .map(|(projection, _)| projection.clone())
            .expect("world camera")
    };
    match projection {
        Projection::Perspective(p) => {
            assert!((p.near - 0.03).abs() < 1e-6, "near {}", p.near);
            assert!((p.far - 250.0).abs() < 1e-6, "far {}", p.far);
        }
        other => panic!("expected a perspective camera, got {other:?}"),
    }
}

/// 6.3: the picture has the field of view of the setting. A point 50° to the
/// right is at the right edge of a 16:9 window at F = 100°, a point 42.5° to
/// the right at F = 85°. The world camera once kept Bevy's default of 45°, so
/// the edge showed only 30°.
#[test]
fn the_screen_edge_is_at_the_field_of_view() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
    app.init_resource::<MousePending>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<LensMaterial>>()
        .add_plugins(RenderPlugin);
    app.world_mut().spawn((
        bevy::window::Window {
            resolution: bevy::window::WindowResolution::new(1280, 720),
            ..Default::default()
        },
        bevy::window::PrimaryWindow,
    ));
    app.world_mut().run_schedule(Startup);
    let aspect = 1280.0 / 720.0;
    for f in [100.0f64, 85.0, 110.0] {
        app.world_mut().resource_mut::<CameraSettings>().fov_deg = f as f32;
        app.world_mut().run_schedule(Update);
        let world = app.world_mut();
        let mut query = world.query_filtered::<&Projection, With<WorldCamera>>();
        let Projection::Perspective(camera) = query.single(world).expect("camera") else {
            panic!("no perspective camera");
        };
        // Where the camera draws the point in its image (0..1).
        let half = (f64::from(camera.fov) / 2.0).tan() * aspect;
        let source = 0.5 + 0.5 * (f / 2.0).to_radians().tan() / half;
        // Where the lens on the screen shows that place, read from the
        // material the lens camera draws with.
        let lens = world
            .resource::<Assets<LensMaterial>>()
            .iter()
            .next()
            .expect("lens material")
            .1
            .lens;
        let uv = ufg_render::lens::source_uv_to_window_uv(
            [source, 0.5],
            aspect,
            f64::from(lens.a_const),
            0.0001,
        );
        assert!((uv[0] - 1.0).abs() < 0.001, "F {f}: edge at {uv:?}");
    }
}
