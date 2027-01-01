//! Shooting as a player sees it (SPEC.md 4.6, 5.3, 5.4, 5.8, 5.9, 7.4): real
//! mouse and key messages through the sandbox, and the drawn weapon.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButton, MouseButtonInput};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use ufg_core::data::{CAMERA_RON, PLAYER_RON, Section, parse_file};
use ufg_render::{
    CameraMotion, CameraSettings, ViewData, ViewPlayer, WorldCamera, place_view_camera,
};
use ufg_sim::inventory::GRENADE_NONE;
use ufg_sim::plugin::MatchSim;
use ufg_sim::weapon::{Action, Held};
use ufg_testkit::headless::build_headless_app;

fn cooked() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let out = std::env::temp_dir().join(format!("ufg-shooting-{}", std::process::id()));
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

/// The range with the asset stores the drawn weapon needs, 64 fps.
fn range() -> App {
    let mut a = build_headless_app();
    a.add_plugins(InputPlugin)
        .add_plugins(AssetPlugin::default());
    a.init_asset::<Gltf>()
        .init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>();
    ufg::install_shell(&mut a);
    a.init_resource::<ViewPlayer>()
        .init_resource::<CameraMotion>()
        .init_resource::<CameraSettings>();
    let Ok(Section::Player(player)) = parse_file("player.ron", PLAYER_RON) else {
        panic!()
    };
    let Ok(Section::Camera(camera)) = parse_file("camera.ron", CAMERA_RON) else {
        panic!()
    };
    a.insert_resource(ViewData {
        player: Some(player),
        camera: Some(camera),
        ready: true,
    });
    a.world_mut()
        .spawn((WorldCamera, Transform::default(), Projection::default()));
    a.add_systems(Update, place_view_camera);
    ufg::offline::install_offline_in(
        &mut a,
        "range",
        &cooked(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .unwrap();
    ufg_testkit::headless::no_timeline_wait(&mut a);
    a.finish();
    a.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / 64.0),
    ));
    run(&mut a, 20);
    a
}

fn run(a: &mut App, frames: usize) {
    for _ in 0..frames {
        a.update();
    }
}

fn mouse(a: &mut App, button: MouseButton, down: bool) {
    a.world_mut()
        .resource_mut::<Messages<MouseButtonInput>>()
        .write(MouseButtonInput {
            button,
            state: state(down),
            window: Entity::PLACEHOLDER,
        });
}

fn state(down: bool) -> ButtonState {
    if down {
        ButtonState::Pressed
    } else {
        ButtonState::Released
    }
}

fn tap(a: &mut App, k: KeyCode) {
    for down in [true, false] {
        a.world_mut()
            .resource_mut::<Messages<KeyboardInput>>()
            .write(KeyboardInput {
                key_code: k,
                logical_key: Key::Character(String::new().into()),
                state: state(down),
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        run(a, 3);
    }
}

fn sim(a: &App) -> &MatchSim {
    a.world().resource::<MatchSim>()
}

/// The names of the visible weapon models.
fn shown(a: &mut App) -> Vec<String> {
    let mut q = a.world_mut().query::<(&Name, &Visibility)>();
    q.iter(a.world())
        .filter(|(n, v)| n.starts_with("view_") && **v == Visibility::Visible)
        .map(|(n, _)| n.to_string())
        .collect()
}

/// 5.4: the spring angle turns the barrel and returns; only the climb share
/// stays in the view. One second of fire once turned the view by 90°.
#[test]
fn a_burst_only_climbs_by_the_climb_share() {
    let mut a = range();
    let before = sim(&a).aim;
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 64);
    mouse(&mut a, MouseButton::Left, false);
    run(&mut a, 64);
    let s = sim(&a);
    let shots = s.weapon.shots as f32;
    assert!(shots >= 12.0, "{shots} shots in one second");
    let w = &s.data.weapons[0];
    let climb = (w.kick_pitch_deg * w.climb_share) as f32 * 1.25 * shots;
    let pitch = s.aim.view_pitch_deg + s.aim.off_pitch_deg - before.view_pitch_deg;
    assert!(
        (pitch - climb).abs() < 0.1,
        "{shots} shots: pitch {pitch}°, want {climb}°"
    );
    assert!(
        s.recoil.x[0].abs() < 20,
        "the spring is back: {:?}",
        s.recoil
    );
    let yaw = (s.aim.view_yaw_deg + s.aim.off_yaw_deg - before.view_yaw_deg).abs();
    assert!(yaw < 3.0, "yaw {yaw}°");
}

/// 4.6: the shot leaves along the barrel, not along the middle of the view.
#[test]
fn the_shot_follows_the_barrel() {
    for off in [-7.0f32, 0.0, 7.0] {
        let mut a = range();
        {
            let mut s = a.world_mut().resource_mut::<MatchSim>();
            s.aim.off_yaw_deg = off;
            // Over the plates, so the bullet still flies after one tick.
            s.aim.view_pitch_deg = 2.0;
        }
        let want = {
            let s = sim(&a);
            s.barrel_deg(&s.aim)[0]
        };
        mouse(&mut a, MouseButton::Left, true);
        // The bullet is seen in its first tick, before it reaches a wall.
        let mut dir = None;
        for _ in 0..4 {
            a.update();
            let s = sim(&a);
            if let Some(p) = s.projectiles.first() {
                dir = Some(p.vel);
                break;
            }
        }
        let v = dir.expect("a projectile in flight");
        let yaw = v[0].atan2(-v[2]).to_degrees().rem_euclid(360.0);
        assert!(
            (yaw - want.rem_euclid(360.0)).abs() < 0.6,
            "offset {off}: bullet {yaw}°, barrel {want}°"
        );
    }
}

/// 5.3 table: aiming stays while the weapon fires.
#[test]
fn aiming_stays_while_firing() {
    let mut a = range();
    mouse(&mut a, MouseButton::Right, true);
    run(&mut a, 40);
    assert_eq!(sim(&a).ads_t, 1.0);
    mouse(&mut a, MouseButton::Left, true);
    for _ in 0..64 {
        a.update();
        assert_eq!(sim(&a).ads_t, 1.0, "the sight dropped");
    }
}

/// 5.3 and 5.8: one click throws the grenade, then the gun comes back.
#[test]
fn one_click_throws_a_grenade_and_the_gun_returns() {
    let mut a = range();
    tap(&mut a, KeyCode::Digit4);
    run(&mut a, 64);
    assert_eq!(sim(&a).weapon.held, Held::GrenadeA);
    assert_eq!(shown(&mut a), ["view_11"]);
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 2);
    mouse(&mut a, MouseButton::Left, false);
    run(&mut a, 24);
    let s = sim(&a);
    assert_eq!(s.grenades.len(), 1, "{:?}", s.weapon);
    assert_eq!(s.inv.grenades[0], GRENADE_NONE);
    run(&mut a, 120);
    assert_eq!(sim(&a).weapon.held, Held::Primary);
    assert_eq!(sim(&a).weapon.action, Action::Ready);
    // The empty slot cannot be drawn again.
    tap(&mut a, KeyCode::Digit4);
    run(&mut a, 64);
    assert_eq!(sim(&a).weapon.held, Held::Primary);
}

/// 5.9: the knife stab lands on the dummy in front of the player.
#[test]
fn the_knife_hits_the_dummy() {
    let mut a = range();
    tap(&mut a, KeyCode::Digit3);
    run(&mut a, 64);
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        let at = s.player.pos;
        // One metre ahead: the player faces +Z.
        s.dummy = Some(ufg_sim::movement::MotorState::new(
            [at[0], at[1], at[2] + 1.0],
            100.0,
        ));
    }
    let before = sim(&a).health[1].hp;
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 30);
    let after = sim(&a).health[1].hp;
    assert!(before - after >= 99.0, "health {before} -> {after}");
}

/// 7.4: exactly one model shows, it is the held item, it points along the
/// barrel, and while aiming its sight line goes through the eye.
#[test]
fn the_held_weapon_is_drawn_along_the_barrel() {
    let mut a = range();
    assert_eq!(shown(&mut a), ["view_0"]);
    mouse(&mut a, MouseButton::Right, true);
    run(&mut a, 40);
    let want = {
        let s = sim(&a);
        s.barrel_deg(&a.world().resource::<ViewPlayer>().aim)
    };
    let eye = a
        .world_mut()
        .query_filtered::<&Transform, With<WorldCamera>>()
        .single(a.world())
        .copied()
        .unwrap();
    let mut q = a.world_mut().query::<(&Name, &Transform)>();
    let gun = q
        .iter(a.world())
        .find(|(n, _)| n.as_str() == "view_0")
        .map(|(_, t)| *t)
        .unwrap();
    let (yaw, pitch) = (want[0].to_radians(), want[1].to_radians());
    let dir = Vec3::new(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    );
    let forward = gun.rotation * Vec3::NEG_Z;
    assert!(forward.angle_between(dir) < 0.002, "{forward} != {dir}");
    // The rear sight is 0.04 m above the model origin.
    let sight = gun.translation + gun.rotation * Vec3::Y * 0.04;
    let line = (sight - eye.translation).normalize();
    assert!(line.angle_between(dir) < 0.002, "{line} != {dir}");

    mouse(&mut a, MouseButton::Right, false);
    for (key, model) in [
        (KeyCode::Digit2, "view_7"),
        (KeyCode::Digit3, "view_10"),
        (KeyCode::Digit5, "view_12"),
        (KeyCode::Digit1, "view_0"),
    ] {
        tap(&mut a, key);
        run(&mut a, 90);
        assert_eq!(shown(&mut a), [model]);
    }
}

/// 6.3: the scope zooms the picture and hides the gun; every rack weapon
/// comes with a sight that fits it.
#[test]
fn every_rack_weapon_has_a_sight_that_fits() {
    let mut a = range();
    for i in 0..10usize {
        {
            let mut s = a.world_mut().resource_mut::<MatchSim>();
            // 1.0 m: within 1.2 m of the rack, the wall check stays free.
            s.player.pos = [1.0, 0.05, 1.0 + i as f32 / 3.0];
            s.player.vel = [0.0; 3];
            s.aim.view_yaw_deg = 270.0;
            s.aim.view_pitch_deg = -30.0;
            s.aim.off_yaw_deg = 0.0;
            s.aim.off_pitch_deg = 0.0;
        }
        run(&mut a, 3);
        tap(&mut a, KeyCode::KeyF);
        run(&mut a, 60);
        let (want, sight) = {
            let s = sim(&a);
            let slot = usize::from(s.weapon.held == Held::Secondary);
            let gun = s.inv.guns[slot];
            assert_eq!(usize::from(gun.weapon), i);
            (["iron", "dot", "scope"][usize::from(gun.sight)], i)
        };
        assert!(
            sim(&a).data.weapons[sight]
                .sights
                .iter()
                .any(|s| s.starts_with(want)),
            "weapon {i} has the sight {want}"
        );
        assert_eq!(shown(&mut a), [format!("view_{i}")]);
        mouse(&mut a, MouseButton::Right, true);
        run(&mut a, 60);
        let hidden = shown(&mut a).is_empty();
        assert_eq!(hidden, want == "scope", "weapon {i}");
        mouse(&mut a, MouseButton::Right, false);
        run(&mut a, 60);
    }
}

/// 6.8: firing takes its effects from the pools and spawns nothing.
#[test]
fn firing_spawns_no_entity() {
    let mut a = range();
    // The loopback connection creates the predicted local body while it
    // settles. Count the firing leak against a fully connected match.
    run(&mut a, 64);
    let count = |a: &mut App| a.world_mut().query::<Entity>().iter(a.world()).count();
    let before = count(&mut a);
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 200);
    assert!(sim(&a).weapon.shots >= 30);
    assert_eq!(count(&mut a), before);
}

/// 1.14 and 5.7: health comes back, and a dead player starts again.
#[test]
fn a_dead_player_starts_again() {
    let mut a = range();
    let start = sim(&a).player.pos;
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.player.pos = [3.0, 0.02, 30.0];
        s.health[0].hp = 0.0;
    }
    run(&mut a, 64);
    assert!(sim(&a).dead, "still dead after one second");
    assert!(shown(&mut a).is_empty(), "a dead player holds no gun");
    run(&mut a, 80);
    let s = sim(&a);
    assert!(!s.dead);
    assert_eq!(s.health[0].hp, 100.0);
    let off = (s.player.pos[0] - start[0]).hypot(s.player.pos[2] - start[2]);
    assert!(off < 0.1, "back at the start, not {:?}", s.player.pos);

    // 6 s without damage, then 10 per second.
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        let tick = s.tick;
        s.health[0].hp = 50.0;
        s.health[0].last_damage_tick = tick;
    }
    run(&mut a, 6 * 64 - 8);
    assert_eq!(sim(&a).health[0].hp, 50.0);
    run(&mut a, 2 * 64 + 8);
    let hp = sim(&a).health[0].hp;
    assert!((hp - 70.0).abs() < 1.0, "health {hp} two seconds later");
}

/// Throws the grenade of `kind` at the feet and runs until it has burst.
/// Returns the lowest health and whether the player was blinded.
fn grenade_at_the_feet(kind: u8) -> (f32, bool) {
    let mut a = range();
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.inv.grenades[0] = kind;
        s.player.pos = [6.0, 0.02, 40.0];
        s.aim.view_pitch_deg = -80.0;
    }
    tap(&mut a, KeyCode::Digit4);
    run(&mut a, 64);
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 2);
    mouse(&mut a, MouseButton::Left, false);
    let (mut hp, mut blind) = (100.0f32, false);
    for _ in 0..280 {
        a.update();
        let s = sim(&a);
        hp = hp.min(s.health[0].hp);
        blind |= s.flash.is_some();
    }
    (hp, blind)
}

/// 5.8: the frag kills at the feet, the flash blinds, the smoke does
/// neither. A grenade on the floor once hurt nobody, and every kind blinded.
#[test]
fn every_grenade_has_only_its_own_effect() {
    assert_eq!(grenade_at_the_feet(0), (0.0, false), "frag");
    assert_eq!(grenade_at_the_feet(1), (100.0, true), "flash");
    assert_eq!(grenade_at_the_feet(2), (100.0, false), "smoke");
}

/// 4.6 and 5.3 `Blocked`: 0.3 m in front of the west wall, facing it, the
/// weapon cannot fire and the state is `Blocked`; turned away it fires.
#[test]
fn the_weapon_near_a_wall_blocks_and_unblocks() {
    let mut a = range();
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.player.pos = [0.3, 0.02, 10.0];
        s.aim.view_yaw_deg = 270.0; // the west wall at x = 0
        s.aim.off_yaw_deg = 0.0;
        s.aim.off_pitch_deg = 0.0;
    }
    run(&mut a, 2);
    let before = sim(&a).weapon.shots;
    mouse(&mut a, MouseButton::Left, true);
    run(&mut a, 64);
    let s = sim(&a);
    assert_eq!(s.weapon.shots, before, "fired into the wall");
    assert_eq!(s.weapon.action, Action::Blocked);
    // 4.6: the drawn weapon moves back from the wall.
    let eye = a
        .world_mut()
        .query_filtered::<&Transform, With<WorldCamera>>()
        .single(a.world())
        .copied()
        .unwrap();
    let mut q = a.world_mut().query::<(&Name, &Transform)>();
    let at_wall = q
        .iter(a.world())
        .find(|(n, _)| n.as_str() == "view_0")
        .map(|(_, t)| t.translation.distance(eye.translation))
        .unwrap();
    // Turned away from the wall it fires again.
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.aim.view_yaw_deg = 90.0;
        s.aim.off_yaw_deg = 0.0;
        s.aim.off_pitch_deg = 0.0;
    }
    run(&mut a, 64);
    let s = sim(&a);
    assert!(
        s.weapon.shots > before,
        "{} shots, want more than {before}",
        s.weapon.shots
    );
    assert_ne!(s.weapon.action, Action::Blocked);
    let eye = a
        .world_mut()
        .query_filtered::<&Transform, With<WorldCamera>>()
        .single(a.world())
        .copied()
        .unwrap();
    let mut q = a.world_mut().query::<(&Name, &Transform)>();
    let free = q
        .iter(a.world())
        .find(|(n, _)| n.as_str() == "view_0")
        .map(|(_, t)| t.translation.distance(eye.translation))
        .unwrap();
    assert!(
        free - at_wall > 0.15,
        "the drawn gun moved {:.3} m, want more than 0.15",
        free - at_wall
    );
}

/// 5.3 Stress: a frag that bursts 5 m away raises the stress to
/// `0.6 · (1 − 5/15)`, and it falls by 0.12 per second. The panel between
/// the burst and the player keeps the frag damage out.
#[test]
fn a_frag_five_metres_away_raises_the_stress_and_it_decays() {
    let mut a = range();
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.player.pos = [2.0, 0.02, 18.5];
        s.grenades.push(ufg_sim::grenade::Grenade {
            kind: ufg_sim::grenade::FRAG,
            pos: [2.0, 0.5, 23.5],
            vel: [0.0; 3],
            fuse_ticks: 4,
            elapsed: 0,
            alive: true,
            at_rest: false,
        });
    }
    let mut burst = None;
    for _ in 0..20 {
        a.update();
        if let Some(b) = sim(&a).grenade_bursts.first() {
            burst = Some(b.clone());
            break;
        }
    }
    let b = burst.expect("the frag bursts");
    let s = sim(&a);
    let p = s.player.pos;
    let d =
        ((b.pos[0] - p[0]).powi(2) + (b.pos[1] - p[1]).powi(2) + (b.pos[2] - p[2]).powi(2)).sqrt();
    assert!((d - 5.0).abs() < 0.6, "the burst is at {d} m, want 5 m");
    let want = 0.6 * (1.0 - d / 15.0);
    assert!(
        (s.stress.value - want).abs() < 0.02,
        "stress {:?}, want {want}",
        s.stress
    );
    assert_eq!(s.health[0].hp, 100.0, "the panel takes the damage");
    let before = s.stress.value;
    run(&mut a, 64);
    let after = sim(&a).stress.value;
    assert!(
        (before - after - 0.12).abs() < 0.02,
        "stress {before} -> {after}, want a fall of 0.12"
    );
}

/// 5.3 Stress: a reload started at stress 0.50 is the hurried variant.
#[test]
fn a_reload_at_stress_fifty_is_hurried() {
    let mut a = range();
    {
        let mut s = a.world_mut().resource_mut::<MatchSim>();
        s.stress.value = 0.50;
        s.inv.guns[0].magazine = 20;
    }
    tap(&mut a, KeyCode::KeyR);
    run(&mut a, 4);
    let s = sim(&a);
    assert_eq!(s.weapon.action, Action::Reloading, "{:?}", s.weapon);
    assert_eq!(s.weapon.reload_factor, 1);
}
