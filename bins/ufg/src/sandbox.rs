//! SPEC.md 1.13, 1.14 — the sandbox mode. `--sandbox <map>` starts the
//! simulation without a server: the cooked files of one map, the simulation
//! of [`ufg_sim`] in [`SimRole::Sandbox`], and the greybox rooms drawn from
//! `rooms.glb`. Missing cooked files name the cook command and exit 4.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use bevy::app::{App, Update};
use bevy::asset::AssetServer;
use bevy::gizmos::gizmos::Gizmos;
use bevy::gltf::Gltf;
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::math::Vec3;
use bevy::prelude::*;
use bevy::time::Virtual;
use bevy::world_serialization::WorldAssetRoot;
use thiserror::Error;

use ufg_core::data::{Section, load_all, parse_file};
use ufg_core::dirs::cooked_dir;
use ufg_map::Layout;
use ufg_map::geometry;
use ufg_map::mapbin::{self, MapBin};
use ufg_render::camera::ViewPlayer;
use ufg_render::visibility::{MapVisibility, portal_box, room_at, room_boxes};
use ufg_sim::plugin::{MatchSim, PlayerInputMessage, SimPlugin, SimRole};

use crate::input::CurrentInput;
use crate::{AppState, ConsoleCommand, ConsoleOpen, enter_main_menu, parse_console_line};

/// SPEC.md 1.13: a cooked file is missing or unreadable. The message names
/// the cook command; the process exits with [`ufg_core::exit::EXIT_BAD_COOKED_FILE`].
#[derive(Debug, Error)]
#[error("{0}")]
pub struct SandboxError(pub String);

/// The handle of the greybox `rooms.glb` of the loaded map (1.14: the world
/// is drawn from `rooms.glb`). `None` until the asset is ready.
#[derive(Resource, Default)]
struct RoomsGlb(Option<Handle<Gltf>>);

/// Whether the world scene has been spawned (1.14: once).
#[derive(Resource, Default)]
struct RoomsSpawned(bool);

/// SPEC.md 13.7 `show_rooms`: the room boxes and portals are drawn as lines.
#[derive(Resource)]
struct ShowRooms(bool);

/// The console input buffer while the console is open (CORE-10 adds the
/// window; the keys are read here so the CORE-09 commands work).
#[derive(Resource, Default)]
struct ConsoleBuffer(String);

/// Console lines waiting to run.
#[derive(Resource, Default)]
struct ConsoleQueue(Vec<String>);

/// Every console answer, one line each (13.7).
#[derive(Resource, Default)]
pub struct ConsoleLog(pub Vec<String>);

/// The cooked directory in use, for the `map` console command (13.7).
#[derive(Resource)]
struct SandboxDir(PathBuf);

/// Read the cooked files of one map (1.13, 1.15): the layout, `map.bin` and
/// `rooms.glb`. Every missing file names the cook command.
fn load_cooked(map_id: &str, dir: &std::path::Path) -> Result<(Layout, MapBin), SandboxError> {
    let hint = format!("cargo run -p ufg-cook -- map --id {map_id}");
    let layout_path = dir.join("maps").join(format!("{map_id}.layout.ron"));
    let text = std::fs::read_to_string(&layout_path)
        .map_err(|e| SandboxError(format!("{}: {e}; run `{hint}`", layout_path.display())))?;
    let end = first_expression_end(&text)
        .ok_or_else(|| SandboxError(format!("{}: no layout found", layout_path.display())))?;
    let layout = match parse_file(map_id, &text[..end])
        .map_err(|e| SandboxError(format!("{}: {e}; run `{hint}`", layout_path.display())))?
    {
        Section::Layout(layout) => layout,
        _ => {
            return Err(SandboxError(format!(
                "{}: expected a layout; run `{hint}`",
                layout_path.display()
            )));
        }
    };
    let map_path = dir.join("maps").join(map_id).join("map.bin");
    let bytes = std::fs::read(&map_path)
        .map_err(|e| SandboxError(format!("{}: {e}; run `{hint}`", map_path.display())))?;
    let map = mapbin::decode(&bytes)
        .map_err(|e| SandboxError(format!("{}: {e}; run `{hint}`", map_path.display())))?;
    let glb_path = dir.join("maps").join(map_id).join("rooms.glb");
    if !glb_path.is_file() {
        return Err(SandboxError(format!(
            "{}: missing; run `{hint}`",
            glb_path.display()
        )));
    }
    Ok((layout, map))
}

/// The end of the first top-level RON expression: the cooked layout file
/// also holds the materials table after it (the cooker concatenates its
/// inputs), so only the layout part is parsed here.
fn first_expression_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut in_comment = false;
    for (i, b) in bytes.iter().enumerate() {
        if in_comment {
            if *b == b'\n' {
                in_comment = false;
            }
            continue;
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if *b == b'\\' {
                escaped = true;
            } else if *b == b'"' {
                in_string = false;
            }
            continue;
        }
        match *b {
            b'"' => in_string = true,
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => in_comment = true,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// 1.14: the start is the player spawn marker, else spawn point 0; the dummy
/// stands on spawn point 1 without input.
fn sandbox_start(layout: &Layout, map: &MapBin) -> Option<([f32; 3], f32, Option<[f32; 3]>)> {
    let (start, yaw) = match &layout.markers.player_spawn {
        Some(spawn) => (
            [
                spawn.pos[0] as f32,
                spawn.pos[1] as f32,
                spawn.pos[2] as f32,
            ],
            spawn.yaw as f32,
        ),
        None => {
            let point = map.spawns.first()?;
            (point.pos, point.yaw_deg)
        }
    };
    let dummy_start = map.spawns.get(1).map(|point| point.pos);
    Some((start, yaw, dummy_start))
}

fn closed_doors_of(sim: &MatchSim) -> BTreeSet<u8> {
    sim.door_closed
        .iter()
        .enumerate()
        .filter(|(_, closed)| **closed)
        .map(|(index, _)| index as u8)
        .collect()
}

/// Install the sandbox (1.13, 1.14): load the cooked files, start the
/// simulation in [`SimRole::Sandbox`], draw the greybox rooms and wire the
/// CORE-09 console commands. `Boot` goes to `LoadingMap` and then to
/// `InMatch` without a server.
pub fn install_sandbox(app: &mut App, map_id: &str) -> Result<(), SandboxError> {
    let dir = cooked_dir().ok_or_else(|| {
        SandboxError(format!(
            "no cooked directory found; run `cargo run -p ufg-cook -- map --id {map_id}`"
        ))
    })?;
    install_sandbox_in(app, map_id, &dir)
}

/// [`install_sandbox`] with an explicit cooked directory (tests).
pub fn install_sandbox_in(
    app: &mut App,
    map_id: &str,
    dir: &std::path::Path,
) -> Result<(), SandboxError> {
    let (layout, map) = load_cooked(map_id, dir)?;
    let cfg = load_all()
        .map_err(|e| SandboxError(format!("data: {e}")))?
        .player;
    let geom = geometry::build(&layout).map_err(|e| SandboxError(format!("geometry: {e:?}")))?;
    let (start, yaw, dummy_start) = sandbox_start(&layout, &map).ok_or_else(|| {
        SandboxError(format!("map {map_id}: no player spawn and no spawn points"))
    })?;

    let sim = MatchSim::new(map, cfg, start, yaw, dummy_start);

    // 1.14: the world is drawn from `rooms.glb`. The asset root is the
    // cooked directory (main.rs sets it), so the path is relative to it.
    let rooms_glb = app
        .world()
        .resource::<AssetServer>()
        .load::<Gltf>(format!("maps/{map_id}/rooms.glb"));

    app.insert_resource(SandboxDir(dir.to_path_buf()))
        .init_resource::<ConsoleOpen>()
        .init_resource::<ConsoleBuffer>()
        .init_resource::<ConsoleQueue>()
        .init_resource::<ConsoleLog>()
        .insert_resource(RoomsGlb(Some(rooms_glb)))
        .insert_resource(ShowRooms(false))
        .insert_resource(MapVisibility {
            rooms: room_boxes(&layout),
            geometry: geom,
            closed_doors: closed_doors_of(&sim),
        })
        .insert_resource(sim)
        .insert_resource(RoomsSpawned(false))
        .add_plugins(SimPlugin {
            role: SimRole::Sandbox,
        });

    // 1.13: Boot → LoadingMap → InMatch without a server. The shell's
    // `enter_main_menu` runs first; the last write to `NextState` wins.
    app.add_systems(Startup, enter_sandbox.after(enter_main_menu))
        .add_systems(
            Update,
            enter_in_match.run_if(in_state(AppState::LoadingMap)),
        );

    // 1.14: the input of the client runs through the simulation.
    app.add_systems(Update, send_input);

    // The camera follows the simulation (1.14), after the render plugin has
    // placed it, so the aim is not applied twice.
    app.add_systems(Update, sync_view.before(ufg_render::place_view_camera))
        .add_systems(Update, sync_doors);

    // 1.14: spawn the world scene once the asset is ready.
    app.add_systems(Update, spawn_world_glb);

    // 13.7: the three CORE-09 commands, typed while the console is open.
    app.add_systems(Update, console_typing)
        .add_systems(Update, console_run)
        .add_systems(
            Update,
            draw_rooms
                .run_if(in_state(AppState::InMatch))
                .run_if(rooms_shown),
        );
    Ok(())
}

/// `Boot` → `LoadingMap` (1.13): the files are already loaded, so the map
/// enters `InMatch` on the next frame.
fn enter_sandbox(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::LoadingMap);
}

fn enter_in_match(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::InMatch);
}

/// The client input of the frame runs through the simulation (1.7, 1.14).
fn send_input(current: Res<CurrentInput>, mut writers: MessageWriter<PlayerInputMessage>) {
    writers.write(PlayerInputMessage(current.0));
}

/// The camera and the aim follow the simulation (1.14).
fn sync_view(sim: Res<MatchSim>, mut view: ResMut<ViewPlayer>) {
    view.motor = sim.player.clone();
    view.aim = sim.aim;
    view.ads_t = sim.ads_t;
    view.dead = sim.dead;
    if sim.dead {
        view.dead_pos = Vec3::from(sim.player.pos);
    }
}

/// The visibility of the closed doors follows the simulation (6.7, 12.1).
fn sync_doors(sim: Res<MatchSim>, mut visibility: ResMut<MapVisibility>) {
    visibility.closed_doors = closed_doors_of(&sim);
}

/// Spawn the greybox world once `rooms.glb` is ready (1.14).
fn spawn_world_glb(
    mut commands: Commands,
    gltfs: Res<Assets<Gltf>>,
    rooms: Res<RoomsGlb>,
    mut spawned: ResMut<RoomsSpawned>,
) {
    if spawned.0 {
        return;
    }
    let Some(handle) = rooms.0.as_ref() else {
        return;
    };
    let Some(gltf) = gltfs.get(handle) else {
        return;
    };
    spawned.0 = true;
    if let Some(scene) = gltf.default_scene.clone() {
        commands.spawn((
            WorldAssetRoot(scene),
            Transform::default(),
            Visibility::default(),
        ));
    }
}

/// SPEC.md 13.7: `show_rooms` draws the room boxes and the portals as lines
/// and prints the current room ID; again it turns them off.
fn draw_rooms(mut gizmos: Gizmos, sim: Res<MatchSim>, visibility: Res<MapVisibility>) {
    let room_color = Color::srgb(0.2, 0.6, 1.0);
    let portal_color = Color::srgb(1.0, 0.8, 0.2);
    for room in &visibility.rooms {
        box_edges(&mut gizmos, room.min, room.max, room_color);
    }
    for portal in &visibility.geometry.portals {
        let (min, max) = portal_box(portal);
        box_edges(&mut gizmos, min, max, portal_color);
    }
    let here = room_at(&visibility.rooms, Vec3::from(sim.player.pos));
    info!(
        "show_rooms: {}",
        here.map(|index| visibility.rooms[index as usize].id.clone())
            .unwrap_or_else(|| "outside".to_owned())
    );
}

fn rooms_shown(show: Res<ShowRooms>) -> bool {
    show.0
}

/// The 12 edges of an axis-aligned box.
fn box_edges(gizmos: &mut Gizmos, min: Vec3, max: Vec3, color: Color) {
    let corners = [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in edges {
        gizmos.line(corners[a], corners[b], color);
    }
}

/// Read typed console lines while the console is open (13.7; CORE-10 adds
/// the window, the keys work here).
fn console_typing(
    mut readers: MessageReader<KeyboardInput>,
    open: Res<ConsoleOpen>,
    mut buffer: ResMut<ConsoleBuffer>,
    mut queue: ResMut<ConsoleQueue>,
) {
    if !crate::CONSOLE_ENABLED || !open.0 {
        return;
    }
    for event in readers.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        if let Some(text) = event.text.as_deref() {
            buffer.0.push_str(text);
        }
        match event.key_code {
            KeyCode::Enter => {
                if !buffer.0.trim().is_empty() {
                    queue.0.push(std::mem::take(&mut buffer.0));
                }
            }
            KeyCode::Backspace => {
                buffer.0.pop();
            }
            _ => {}
        }
    }
}

/// Run the queued console lines; every command prints one line (13.7).
fn console_run(world: &mut World) {
    let asset_server = world.resource::<AssetServer>().clone();
    let lines = std::mem::take(&mut world.resource_mut::<ConsoleQueue>().0);
    for line in lines {
        let answer = execute_line(world, &line, &asset_server);
        world.resource_mut::<ConsoleLog>().0.push(answer.clone());
        info!("{answer}");
    }
}

/// Parse and run one console line, returning its answer (13.7). Public so
/// the tests drive the commands directly.
pub fn run_console_line(app: &mut App, line: &str) -> String {
    let asset_server = app.world().resource::<AssetServer>().clone();
    let answer = execute_line(app.world_mut(), line, &asset_server);
    app.world_mut()
        .resource_mut::<ConsoleLog>()
        .0
        .push(answer.clone());
    answer
}

fn execute_line(world: &mut World, line: &str, asset_server: &AssetServer) -> String {
    match parse_console_line(line) {
        Err(error) => format!("{error}"),
        Ok(command) => run_command(world, &command, asset_server),
    }
}

fn run_command(world: &mut World, command: &ConsoleCommand, asset_server: &AssetServer) -> String {
    match command.name.as_str() {
        "map" => map_command(world, command, asset_server),
        "timescale" => timescale_command(world, command),
        "show_rooms" => show_rooms_command(world),
        // 13.7: a command exists from its task row, else it answers this.
        _ => "not available yet".to_owned(),
    }
}

/// `map <id> [mode]` (13.7): load another cooked map into the sandbox.
fn map_command(world: &mut World, command: &ConsoleCommand, asset_server: &AssetServer) -> String {
    let Some(id) = command.args.first() else {
        return "map <id> [mode]: missing map id".to_owned();
    };
    let dir = world.resource::<SandboxDir>().0.clone();
    let (layout, map) = match load_cooked(id, &dir) {
        Ok(pair) => pair,
        Err(error) => return format!("map {id}: {error}"),
    };
    let cfg = match load_all() {
        Ok(data) => data.player,
        Err(e) => return format!("data: {e}"),
    };
    let Some((start, yaw, dummy_start)) = sandbox_start(&layout, &map) else {
        return format!("map {id}: no player spawn and no spawn points");
    };
    let sim = MatchSim::new(map, cfg, start, yaw, dummy_start);
    world.insert_resource(MapVisibility {
        rooms: room_boxes(&layout),
        closed_doors: closed_doors_of(&sim),
        geometry: match geometry::build(&layout) {
            Ok(geom) => geom,
            Err(errors) => {
                world.insert_resource(sim);
                world.insert_resource(RoomsGlb(None));
                world.insert_resource(RoomsSpawned(true));
                return format!("map {id}: geometry: {errors:?}");
            }
        },
    });
    world.insert_resource(sim);
    world.insert_resource(RoomsGlb(Some(
        asset_server.load::<Gltf>(format!("maps/{id}/rooms.glb")),
    )));
    world.insert_resource(RoomsSpawned(false));
    format!("map {id} loaded")
}

/// `timescale <0.1 to 4>` (13.7): the speed of [`Time<Virtual>`], offline.
fn timescale_command(world: &mut World, command: &ConsoleCommand) -> String {
    let Some(raw) = command.args.first() else {
        return "timescale <0.1 to 4>: missing value".to_owned();
    };
    match raw.parse::<f32>() {
        Ok(value) if (0.1..=4.0).contains(&value) => {
            world
                .resource_mut::<Time<Virtual>>()
                .set_relative_speed(value);
            format!("timescale {value}")
        }
        _ => "timescale <0.1 to 4>: value out of range".to_owned(),
    }
}

/// `show_rooms` (13.7): draw the room boxes and portals; again: off.
fn show_rooms_command(world: &mut World) -> String {
    let mut show = world.resource_mut::<ShowRooms>();
    show.0 = !show.0;
    if show.0 {
        let visibility = world.resource::<MapVisibility>();
        let sim = world.resource::<MatchSim>();
        let here = room_at(&visibility.rooms, Vec3::from(sim.player.pos));
        let id = here
            .map(|index| visibility.rooms[index as usize].id.clone())
            .unwrap_or_else(|| "outside".to_owned());
        format!("show_rooms on, room {id}")
    } else {
        "show_rooms off".to_owned()
    }
}
