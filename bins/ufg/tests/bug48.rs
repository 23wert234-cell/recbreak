#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Bug #48: the sandbox world must match the spec, not a grey placeholder.
//!
//! 6.5 lights and tone mapping, 6.6 materials from `data/materials.ron`,
//! the test cube only outside the sandbox (6.1), the shadow proxy on the
//! shadow layer only (6.7), hidden rooms hidden (6.7.2), door leaves moving
//! with the simulation (12.1) and `map <id>` replacing the old world (1.13).

use std::time::Duration;

use bevy::app::App;
use bevy::asset::AssetPlugin;
use bevy::camera::visibility::RenderLayers;
use bevy::gltf::{GltfMaterialName, GltfPlugin};
use bevy::image::ImagePlugin;
use bevy::light::DirectionalLight;
use bevy::light::GlobalAmbientLight;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::view::Tonemapping;
use bevy::scene::ScenePlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::WorldSerializationPlugin;
use ufg::install_shell;
use ufg::install_window_parts;
use ufg::offline::install_offline_in;
use ufg::run_console_line;
use ufg_cook::cook::{Kind, Quality, run};
use ufg_core::data::load_all;
use ufg_render::WorldCamera;
use ufg_render::visibility::MapVisibility;
use ufg_render::visibility::RoomRoot;
use ufg_render::visibility::ViewParams;
use ufg_render::visibility::visible_rooms;
use ufg_sim::doors::door_centre;
use ufg_sim::doors::side_of;
use ufg_sim::doors::use_door;
use ufg_sim::plugin::MatchSim;
use ufg_testkit::headless::build_headless_app;

fn data_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Cook the named maps into one fresh temp dir and return its path.
fn cook_maps(ids: &[&str]) -> std::path::PathBuf {
    let out = std::env::temp_dir().join(format!(
        "ufg-bug48-{}",
        ids.iter().fold(0usize, |acc, id| acc
            .wrapping_mul(31)
            .wrapping_add(id.len()))
    ));
    for id in ids {
        run(&Kind::Map, Some(id), &Quality::Draft, &data_dir(), &out).expect("cook");
    }
    out
}

/// The repo's cooked dir (already cooked by `xtask placeholders` and the
/// game's own cooking), used for the depot tests.
fn repo_cooked_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked")
}

/// A headless app with the full client (shell, window parts, sandbox) on
/// `dir`, and a fixed tick length so every `app.update()` is one tick.
fn headless_app(dir: &std::path::Path, map_id: &str) -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin {
        file_path: dir.to_string_lossy().into_owned(),
        ..AssetPlugin::default()
    });
    app.add_plugins(ImagePlugin::default());
    app.add_plugins(GltfPlugin::default());
    app.add_plugins(ScenePlugin);
    app.add_plugins(WorldSerializationPlugin);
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
    install_offline_in(&mut app, map_id, dir, ufg_modes::ModeId::Tdm, 0, "regular")
        .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    // Plugin::finish registers the real asset loaders (GltfPlugin and
    // ImagePlugin only preregister in build()); without it every load task
    // blocks on the pending-loader channel forever.
    app.finish();
    app
}

/// One frame. `app.update()` runs the whole Main schedule, including
/// `SpawnScene` where the WorldAssetRoot children spawn.
fn tick(app: &mut App) {
    app.update();
}

/// Run updates until `predicate` holds or 400 updates pass.
fn update_until(app: &mut App, predicate: impl Fn(&mut App) -> bool) {
    for _ in 0..400 {
        tick(app);
        if predicate(app) {
            return;
        }
    }
    panic!("predicate never became true");
}

/// The entity with the given name, if any.
fn named(world: &mut World, name: &str) -> Option<Entity> {
    world
        .iter_entities()
        .find(|e| e.get::<Name>().is_some_and(|n| n.as_str() == name))
        .map(|e| e.id())
}

/// Every entity that carries a name.
fn all_names(world: &World) -> Vec<(Entity, String)> {
    world
        .iter_entities()
        .filter_map(|e| e.get::<Name>().map(|n| (e.id(), n.as_str().to_owned())))
        .collect()
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.01,
        "{what}: {actual} != {expected}"
    );
}

/// Bug #48 test 1 (6.5): the temporary light table and tone mapping.
#[test]
fn lights_and_tone_mapping() {
    let mut app = headless_app(&repo_cooked_dir(), "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });

    let directional: Vec<Entity> = app
        .world()
        .iter_entities()
        .filter(|e| e.get::<DirectionalLight>().is_some())
        .map(|e| e.id())
        .collect();
    assert_eq!(directional.len(), 1, "exactly one DirectionalLight");
    let light = app
        .world()
        .get_entity(directional[0])
        .expect("light")
        .get::<DirectionalLight>()
        .expect("light");
    assert_close(light.illuminance, 1500.0, "illuminance");
    assert!(
        !light.shadow_maps_enabled,
        "the temporary light casts no shadows"
    );
    let ambient = app.world().resource::<GlobalAmbientLight>();
    assert_close(ambient.brightness, 1000.0, "ambient brightness");

    let camera = app
        .world()
        .iter_entities()
        .find(|e| e.get::<WorldCamera>().is_some())
        .expect("world camera");
    let tonemapping = camera.get::<Tonemapping>().expect("tone mapping");
    assert!(matches!(tonemapping, Tonemapping::AgX), "AgX tone mapping");

    // Bug #48 (6.7): the lens camera and its quad are on layer 2 only, so
    // the room lines on layer 0 are drawn by the world camera alone.
    for entity in app.world().iter_entities() {
        let is_lens = entity.get::<ufg_render::LensCamera>().is_some()
            || entity.get::<ufg_render::LensQuad>().is_some();
        if !is_lens {
            continue;
        }
        let layers = entity.get::<RenderLayers>().expect("lens layers");
        assert!(layers.iter().any(|l| l == 2), "lens camera on layer 2");
        assert!(
            !layers.iter().any(|l| l == 0),
            "lens camera not on the world layer"
        );
    }
}

/// Bug #48 test 2 (6.6): every mesh is coloured from `materials.ron` by its
/// glb material name, and the test cube is not in the sandbox.
#[test]
fn materials_from_table_no_test_cube() {
    let mut app = headless_app(&repo_cooked_dir(), "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });

    let table = load_all().expect("data").materials;
    let mut checked = 0;
    let assets = app.world().resource::<Assets<StandardMaterial>>();
    for entity in app.world().iter_entities() {
        let Some(gltf_name) = entity.get::<GltfMaterialName>() else {
            continue;
        };
        let Some(mesh_material) = entity.get::<MeshMaterial3d<StandardMaterial>>() else {
            continue;
        };
        let def = table
            .iter()
            .find(|m| m.id == gltf_name.0.as_str())
            .unwrap_or_else(|| panic!("{}: not in materials.ron", gltf_name.0));
        let material = assets.get(&mesh_material.0).expect("material asset");
        let expected = Color::srgb(
            def.tint[0] as f32 / 255.0,
            def.tint[1] as f32 / 255.0,
            def.tint[2] as f32 / 255.0,
        );
        let actual = material.base_color.to_srgba();
        let want = expected.to_srgba();
        let actual = [actual.red, actual.green, actual.blue];
        let want = [want.red, want.green, want.blue];
        for channel in 0..3 {
            assert!(
                (actual[channel] - want[channel]).abs() < 1.0 / 255.0,
                "{}: channel {channel} {} != {}",
                gltf_name.0,
                actual[channel],
                want[channel]
            );
        }
        checked += 1;
    }
    assert!(checked >= 10, "checked {checked} materials");
    assert!(
        named(app.world_mut(), "test_cube").is_none(),
        "the test cube is not in the sandbox"
    );
}

/// Bug #48 test 3 (6.7, 6.7.5): the shadow proxy is on the shadow layer
/// only, and every room mesh sits under the room's root.
#[test]
fn shadow_proxy_and_room_roots() {
    let mut app = headless_app(&repo_cooked_dir(), "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });

    let proxy = named(app.world_mut(), "shadow_proxy").expect("shadow_proxy");
    let layers = app
        .world()
        .get_entity(proxy)
        .expect("proxy")
        .get::<RenderLayers>()
        .expect("layers on the shadow proxy");
    assert!(
        layers.iter().any(|l| l == 1),
        "the proxy is on the shadow layer"
    );
    assert!(
        !layers.iter().any(|l| l == 0),
        "the proxy is not on the world layer"
    );

    let room_ids: Vec<String> = app
        .world()
        .resource::<ufg_render::visibility::MapVisibility>()
        .rooms
        .iter()
        .map(|r| r.id.clone())
        .collect();
    let names = all_names(app.world());
    let mut checked = 0;
    for (entity, name) in names {
        let Some((room, _surface)) = name.split_once("__") else {
            continue;
        };
        let index = room_ids
            .iter()
            .position(|id| id == room)
            .unwrap_or_else(|| panic!("{name}: room {room} not in the layout"));
        let parent = app
            .world()
            .get::<ChildOf>(entity)
            .unwrap_or_else(|| panic!("{name}: no parent"))
            .parent();
        let root = app
            .world()
            .get_entity(parent)
            .expect("parent")
            .get::<RoomRoot>()
            .unwrap_or_else(|| panic!("{name}: parent has no RoomRoot"));
        assert_eq!(root.0, index as u8, "{name}: wrong RoomRoot index");
        // The node's mesh child carries the geometry and must not cast.
        let child = app
            .world()
            .iter_entities()
            .find(|e| e.get::<ChildOf>().is_some_and(|c| c.parent() == entity))
            .unwrap_or_else(|| panic!("{name}: no mesh child"));
        assert!(
            app.world().get::<NotShadowCaster>(child.id()).is_some(),
            "{name}: room mesh must not cast shadows"
        );
        checked += 1;
    }
    assert!(checked >= 10, "checked {checked} room meshes");
}

/// Bug #48 test 4 (6.7.2): rooms the camera cannot see are hidden.
#[test]
fn hidden_rooms_are_hidden() {
    let mut app = headless_app(&repo_cooked_dir(), "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });
    for _ in 0..8 {
        tick(&mut app);
    }
    let world = app.world();
    let camera = world
        .iter_entities()
        .find(|e| e.get::<WorldCamera>().is_some())
        .expect("the world camera");
    let transform = *camera.get::<GlobalTransform>().expect("camera transform");
    let projection = camera.get::<Projection>().expect("projection").clone();
    let Projection::Perspective(perspective) = projection else {
        panic!("the world camera is perspective");
    };
    let forward = transform.forward();
    let view = ViewParams {
        pos: transform.translation(),
        yaw_deg: forward.x.atan2(-forward.z).to_degrees(),
        pitch_deg: (forward.y / forward.length()).asin().to_degrees(),
        fov_deg: perspective.fov.to_degrees(),
        aspect: perspective.aspect_ratio as f64,
        near_m: perspective.near,
        far_m: perspective.far,
    };
    let map = world.resource::<MapVisibility>();
    let visible = visible_rooms(&map.rooms, &map.geometry, &view, &map.closed_doors, None);
    let mut checked = 0;
    let mut hidden = 0;
    for entity in world.iter_entities() {
        let Some(root) = entity.get::<RoomRoot>() else {
            continue;
        };
        let visibility = matches!(entity.get::<Visibility>(), Some(&Visibility::Visible));
        assert_eq!(
            visibility,
            visible.contains(&root.0),
            "room {} visibility {} != expected {}",
            root.0,
            visibility,
            visible.contains(&root.0)
        );
        hidden += u32::from(!visibility);
        checked += 1;
    }
    assert!(checked >= 10, "checked {checked} room roots");
    assert!(hidden >= 1, "at least one room is hidden");
}

/// Bug #48 test 5 (12.1): the door leaf turns with the simulation.
#[test]
fn door_leaves_follow_the_simulation() {
    let mut app = headless_app(&repo_cooked_dir(), "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });

    let centre = {
        let sim = app.world().resource::<MatchSim>();
        let index = sim
            .map
            .doors
            .iter()
            .position(|door| door.id == "d03")
            .expect("door d03 in the table");
        door_centre(&sim.map.doors[index])
    };
    // Stand 1 m from the door plane; the leaf must open away from the user.
    let cam = [centre[0], centre[1], centre[2] + 1.0];
    {
        let mut sim = app.world_mut().resource_mut::<MatchSim>();
        let index = sim
            .map
            .doors
            .iter()
            .position(|door| door.id == "d03")
            .expect("door d03 in the table");
        let door = sim.map.doors[index].clone();
        let state = use_door(
            &mut sim.door_sims[index],
            cam,
            0.0,
            &door,
            side_of(&door, cam),
        )
        .expect("the door opens from 1 m");
        assert_eq!(state.dir, -1, "the leaf opens away from the user");
    }
    // 29 move ticks later the leaf is fully open.
    for _ in 0..30 {
        tick(&mut app);
    }
    let leaf = named(app.world_mut(), "door_d03_0").expect("the door leaf mesh");
    let rotation = app
        .world()
        .get::<Transform>(leaf)
        .expect("transform")
        .rotation;
    let expected = Quat::from_rotation_y(100.0f32.to_radians());
    assert!(
        rotation.dot(expected) > 0.9999,
        "the leaf turned +100 degrees away from the user, got {rotation:?}"
    );
}

/// Bug #48 test 6 (1.13): `map <id>` replaces the old world.
#[test]
fn map_command_replaces_the_world() {
    let dir = cook_maps(&["depot", "testbox"]);
    let mut app = headless_app(&dir, "depot");
    update_until(&mut app, |app| {
        named(app.world_mut(), "shadow_proxy").is_some()
    });

    let output = run_console_line(&mut app, "map testbox");
    assert!(output.contains("testbox"), "map testbox ran: {output}");

    update_until(&mut app, |app| {
        let names = all_names(app.world());
        names.iter().any(|(_, n)| n.starts_with("B01__"))
            && !names.iter().any(|(_, n)| n.starts_with("D0"))
    });
    for (_, name) in all_names(app.world()) {
        assert!(!name.starts_with("D0"), "depot mesh {name} remains");
    }
}
