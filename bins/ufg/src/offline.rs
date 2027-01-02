//! SPEC.md 1.5, 1.13, 1.14 — offline matches. `--map <id> --mode <id>`
//! and `--sandbox <map>` start an offline match through the embedded
//! server: the server App runs on its own thread bound to `127.0.0.1:0`
//! (1.5), the client connects to it over UDP loopback with the netcode
//! key, and the greybox rooms are drawn from `rooms.glb`. Missing cooked
//! files name the cook command and exit 4.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use bevy::app::{App, PostUpdate, Update};
use bevy::gizmos::gizmos::Gizmos;
use bevy::gltf::{Gltf, GltfMaterialName};
use bevy::image::Image;
use bevy::math::Vec3;
use bevy::prelude::*;
use bevy::render::render_resource::Face;
use bevy::world_serialization::WorldAssetRoot;
use lightyear::netcode::NetcodeClient;
use lightyear::netcode::prelude::Authentication;
use lightyear::prelude::LocalAddr;
use lightyear::prelude::client::NetcodeConfig as ClientNetcodeConfig;
use lightyear::prelude::client::{Client, ClientPlugins, Connect};
use lightyear::prelude::input::client::InputSystems as ClientInputSystems;
use lightyear::prelude::input::native::{ActionState, InputMarker};
use lightyear::prelude::{ReplicationReceiver, UdpIo};
use thiserror::Error;

use ufg_core::data::{MaterialDef, Section, load_all, parse_file};
use ufg_core::dirs::cooked_dir;
use ufg_core::input::PlayerInput;
use ufg_core::tick::TICK_HZ;
use ufg_map::Layout;
use ufg_map::geometry;
use ufg_map::mapbin::{self, MapBin};
use ufg_modes::ModeId;
use ufg_render::camera::ViewPlayer;
use ufg_render::visibility::{
    DoorLeaf, MapVisibility, portal_box, room_at, room_boxes, room_mesh_bundle, shadow_proxy_layers,
};
use ufg_sim::plugin::{MatchSim, PlayerInputMessage, SimPlugin, SimRole, SimSet};
use ufg_sim::weapon::Held;

use crate::input::CurrentInput;
use crate::{AppState, ConsoleOpen, enter_main_menu};

/// SPEC.md 1.13: a cooked file is missing or unreadable. The message names
/// the cook command; the process exits with [`ufg_core::exit::EXIT_BAD_COOKED_FILE`].
#[derive(Debug, Error)]
#[error("{0}")]
pub struct OfflineError(pub String);

/// The handle of the greybox `rooms.glb` of the loaded map (1.14: the world
/// is drawn from `rooms.glb`). `None` until the asset is ready.
#[derive(Resource, Default)]
pub(crate) struct RoomsGlb(pub(crate) Option<Handle<Gltf>>);

/// Whether the world scene has been spawned (1.14: once).
#[derive(Resource, Default)]
pub(crate) struct RoomsSpawned(pub(crate) bool);

/// SPEC.md 13.7 `show_rooms`: the room boxes and portals are drawn as lines.
#[derive(Resource)]
pub(crate) struct ShowRooms(pub(crate) bool);

/// The entity the world scene was spawned under (1.14, bug #48): `map <id>`
/// removes it before the new world loads.
#[derive(Resource, Default)]
pub(crate) struct RoomsScene(pub(crate) Option<Entity>);

/// One root entity per room id for the dressing systems, cleared on `map <id>`.
#[derive(Resource, Default)]
pub(crate) struct RoomRootCache(BTreeMap<String, Entity>);

/// The `materials.ron` rows by material id, loaded once (6.6).
#[derive(Resource)]
struct WorldMaterials(BTreeMap<String, MaterialDef>);

/// Bug #48: the mesh has its materials, layers and room root (6.6, 6.7.5).
#[derive(Component)]
struct Dressed;

/// The cooked directory in use, for the `map` console command (13.7).
#[derive(Resource)]
pub(crate) struct OfflineDir(pub(crate) PathBuf);

/// SPEC.md 1.13: the offline match settings. Bots arrive with BOT-07; the
/// mode drives the rules from MODE-01 on.
#[derive(Resource)]
pub struct OfflineMatch {
    /// The mode id of the offline match (1.13).
    pub mode: ModeId,
    /// The number of bots (1.13 `--bots`).
    pub bots: u8,
    /// The bot level name (1.13 `--bot-level`, 14-servers).
    pub bot_level: String,
}

/// Read the cooked files of one map (1.13, 1.15): the layout, `map.bin` and
/// `rooms.glb`. Every missing file names the cook command. Returns the
/// layout, the decoded map and the raw `map.bin` bytes (3.7 step 4 hashes
/// them).
pub(crate) fn load_cooked(
    map_id: &str,
    dir: &std::path::Path,
) -> Result<(Layout, MapBin, Vec<u8>), OfflineError> {
    let hint = format!("cargo run -p ufg-cook -- map --id {map_id}");
    let layout_path = dir.join("maps").join(format!("{map_id}.layout.ron"));
    let text = std::fs::read_to_string(&layout_path)
        .map_err(|e| OfflineError(format!("{}: {e}; run `{hint}`", layout_path.display())))?;
    let end = first_expression_end(&text)
        .ok_or_else(|| OfflineError(format!("{}: no layout found", layout_path.display())))?;
    let layout = match parse_file(map_id, &text[..end])
        .map_err(|e| OfflineError(format!("{}: {e}; run `{hint}`", layout_path.display())))?
    {
        Section::Layout(layout) => layout,
        _ => {
            return Err(OfflineError(format!(
                "{}: expected a layout; run `{hint}`",
                layout_path.display()
            )));
        }
    };
    let map_path = dir.join("maps").join(map_id).join("map.bin");
    let bytes = std::fs::read(&map_path)
        .map_err(|e| OfflineError(format!("{}: {e}; run `{hint}`", map_path.display())))?;
    let map = mapbin::decode(&bytes)
        .map_err(|e| OfflineError(format!("{}: {e}; run `{hint}`", map_path.display())))?;
    let glb_path = dir.join("maps").join(map_id).join("rooms.glb");
    if !glb_path.is_file() {
        return Err(OfflineError(format!(
            "{}: missing; run `{hint}`",
            glb_path.display()
        )));
    }
    Ok((layout, map, bytes))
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
pub(crate) fn offline_start(
    layout: &Layout,
    map: &MapBin,
) -> Option<([f32; 3], f32, Option<[f32; 3]>)> {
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

pub(crate) fn closed_doors_of(sim: &MatchSim) -> BTreeSet<u8> {
    sim.door_closed
        .iter()
        .enumerate()
        .filter(|(_, closed)| **closed)
        .map(|(index, _)| index as u8)
        .collect()
}

/// Install an offline match (1.13, 1.14): load the cooked files, start the
/// embedded server on its own thread, connect the client over UDP loopback,
/// run the client simulation in [`SimRole::Client`], draw the greybox rooms
/// and wire the CORE-09 console commands. The states go `Connecting` →
/// `LoadingMap` → `InMatch` once the loopback connection is up.
pub fn install_offline(
    app: &mut App,
    map_id: &str,
    mode: ModeId,
    bots: u8,
    bot_level: &str,
) -> Result<(), OfflineError> {
    let dir = cooked_dir().ok_or_else(|| {
        OfflineError(format!(
            "no cooked directory found; run `cargo run -p ufg-cook -- map --id {map_id}`"
        ))
    })?;
    install_offline_in(app, map_id, &dir, mode, bots, bot_level)
}

/// [`install_offline`] with a 3.10 network profile (`--net-sim`).
pub fn install_offline_net(
    app: &mut App,
    map_id: &str,
    mode: ModeId,
    bots: u8,
    bot_level: &str,
    net: ufg_net::prediction::NetProfile,
) -> Result<(), OfflineError> {
    let dir = cooked_dir().ok_or_else(|| {
        OfflineError(format!(
            "no cooked directory found; run `cargo run -p ufg-cook -- map --id {map_id}`"
        ))
    })?;
    install_offline_in_net(app, map_id, &dir, mode, bots, bot_level, Some(net))
}

/// [`install_offline`] with an explicit cooked directory (tests).
pub fn install_offline_in(
    app: &mut App,
    map_id: &str,
    dir: &std::path::Path,
    mode: ModeId,
    bots: u8,
    bot_level: &str,
) -> Result<(), OfflineError> {
    install_offline_in_net(app, map_id, dir, mode, bots, bot_level, None)
}

/// [`install_offline_in`] with a 3.10 network profile on both sides.
pub fn install_offline_in_net(
    app: &mut App,
    map_id: &str,
    dir: &std::path::Path,
    mode: ModeId,
    bots: u8,
    bot_level: &str,
    net: Option<ufg_net::prediction::NetProfile>,
) -> Result<(), OfflineError> {
    let (layout, map, map_bytes) = load_cooked(map_id, dir)?;
    let mut data = load_all().map_err(|e| OfflineError(format!("data: {e}")))?;
    let cfg = data.player.clone();
    let inv = ufg_sim::inventory::inventory_at_spawn(&ufg_sim::inventory::default_loadout(), &data)
        .map_err(|e| OfflineError(format!("inventory: {e}")))?;
    // ufg_sim does not read `materials`; take it out so `data` stays whole.
    let materials = std::mem::take(&mut data.materials);
    let table: BTreeMap<String, MaterialDef> = materials
        .into_iter()
        .map(|def| (def.id.clone(), def))
        .collect();
    let geom = geometry::build(&layout).map_err(|e| OfflineError(format!("geometry: {e:?}")))?;
    let (start, yaw, dummy_start) = offline_start(&layout, &map).ok_or_else(|| {
        OfflineError(format!("map {map_id}: no player spawn and no spawn points"))
    })?;

    // 1.5: the embedded server runs on its own thread, bound to loopback
    // with an OS-assigned port; the bound port arrives through the channel.
    let (port_tx, port_rx) = sync_channel(1);
    let _shutdown = ufg_server::spawn(
        ufg_server::ServerConfig {
            bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            map: map_id.to_owned(),
            mode,
            dir: Some(dir.to_path_buf()),
            join: ufg_net::connection::JoinSettings::default(),
            net,
        },
        port_tx,
    );
    let port = match port_rx.recv() {
        Ok(Ok(port)) => port,
        Ok(Err(e)) => return Err(OfflineError(e.0)),
        Err(e) => return Err(OfflineError(format!("server: {e}"))),
    };
    let server_addr = SocketAddr::from(([127, 0, 0, 1], port));

    // 3.1: the client builds the connect token with the key both sides hold.
    let auth = Authentication::Manual {
        server_addr,
        client_id: 1,
        private_key: ufg_net::protocol::NETCODE_KEY,
        protocol_id: ufg_net::protocol::netcode_protocol_id(),
    };
    let client = NetcodeClient::new(auth, ClientNetcodeConfig::default())
        .map_err(|e| OfflineError(format!("netcode: {e}")))?;

    let sim = MatchSim::new(map, cfg, start, yaw, dummy_start, data, inv);

    // 1.14: the world is drawn from `rooms.glb`. The asset root is the
    // cooked directory (main.rs sets it), so the path is relative to it.
    let rooms_glb = app
        .world()
        .resource::<AssetServer>()
        .load::<Gltf>(format!("maps/{map_id}/rooms.glb"));

    app.insert_resource(OfflineDir(dir.to_path_buf()))
        .insert_resource(OfflineMatch {
            mode,
            bots,
            bot_level: bot_level.to_owned(),
        })
        .init_resource::<ConsoleOpen>()
        .init_resource::<crate::input::CurrentInput>()
        .insert_resource(RoomsGlb(Some(rooms_glb)))
        .insert_resource(RoomsScene(None))
        .insert_resource(RoomRootCache::default())
        .insert_resource(WorldMaterials(table))
        .insert_resource(ShowRooms(false))
        .insert_resource(MapVisibility {
            rooms: room_boxes(&layout),
            geometry: geom,
            closed_doors: closed_doors_of(&sim),
        })
        .insert_resource(sim)
        .insert_resource(ufg_modes::RangeState::new(&layout))
        .insert_resource(RoomsSpawned(false))
        .add_plugins(SimPlugin {
            role: SimRole::Client,
        })
        .add_plugins(ufg_modes::RangePlugin)
        .add_plugins(ufg_render::weapon_view::WeaponViewPlugin);
    // Replicon's `init_state` needs the `StateTransition` schedule; the
    // game shell adds StatesPlugin already, test apps may not.
    if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
        app.add_plugins(bevy::state::app::StatesPlugin);
    }
    // 3.1–3.3: the protocol on the client side. The server registers its
    // channels inside `build_app` before `ServerPlugins`, so the client must
    // register its channels before `ClientPlugins`: channel IDs follow
    // registration order and both sides must agree.
    ufg_net::protocol::register_protocol(app);

    app.add_plugins(ClientPlugins {
        tick_duration: Duration::from_secs_f64(1.0 / TICK_HZ as f64),
    })
    // 3.4: the client predicts and reconciles against the server.
    .add_plugins(ufg_net::prediction::ClientPredictionPlugin)
    .add_systems(
        FixedUpdate,
        ufg_render::weapon_view::collect_shot_events
            .after(ufg_sim::plugin::projectile_set)
            .before(ufg_modes::range_targets),
    );
    ufg_net::protocol::configure_interpolation(app);

    // 3.7: the client asks the embedded server for a slot; the welcome
    // drives `Connecting` → `LoadingMap` → `InMatch`.
    app.add_plugins(ufg_net::connection::ClientPlugin)
        .insert_resource(ufg_net::connection::ClientJoin {
            name: "Player".to_owned(),
            password: None,
            data_hash: ufg_net::connection::map_hash(&map_bytes),
            team: 0,
        });

    // 3.10: the profile conditions the client link.
    if let Some(profile) = net {
        app.insert_resource(ufg_net::prediction::NetSim(profile))
            .add_plugins(ufg_net::prediction::NetSimPlugin);
    }

    // 1.5: the loopback client entity; `Connect` starts the netcode
    // handshake, `UdpIo` binds the socket on `LinkStart`.
    let client_entity = app
        .world_mut()
        .spawn((
            Client,
            UdpIo::default(),
            LocalAddr(SocketAddr::from(([127, 0, 0, 1], 0))),
            ReplicationReceiver,
            client,
            InputMarker::<PlayerInput>::default(),
        ))
        .id();
    app.world_mut()
        .entity_mut(client_entity)
        .trigger(|e| Connect { entity: e });

    // 1.13, 3.7: Boot → MainMenu → Connecting; the welcome takes the client
    // to LoadingMap and InMatch, a reject or a silence back to the menu.
    // The shell's `enter_main_menu` runs first; the last write to
    // `NextState` wins.
    app.add_systems(Startup, enter_connecting.after(enter_main_menu))
        .add_systems(
            Update,
            loading_map
                .run_if(in_state(AppState::Connecting))
                .run_if(join_accepted),
        )
        .add_systems(
            Update,
            enter_in_match.run_if(in_state(AppState::LoadingMap)),
        )
        .add_systems(Update, join_failed);

    // 1.14, 3.2: the input of the client runs through the simulation and
    // through the network. Bug #47: collected per tick, sent per tick,
    // right after the collection.
    app.add_systems(
        FixedPreUpdate,
        push_action_state
            .after(crate::input::collect_input)
            .after(crate::input::neutral_input)
            .before(ClientInputSystems::BufferClientInputs),
    );
    app.add_systems(
        FixedPreUpdate,
        send_input
            .after(ClientInputSystems::BufferClientInputs)
            .before(SimSet),
    );

    // The camera follows the simulation (1.14), after the render plugin has
    // placed it, so the aim is not applied twice.
    app.add_systems(Update, sync_view.before(ufg_render::place_view_camera))
        .add_systems(Update, sync_doors);

    // 1.14: spawn the world scene once the asset is ready.
    app.add_systems(Update, spawn_world_glb);

    // Bug #48 (6.6, 6.7.5, 12.1): dress the spawned meshes (materials from
    // `materials.ron`, layers, room roots, door leaves) and turn the door
    // leaf meshes with the simulation. PostUpdate so the children spawned in
    // `SpawnScene` of the same frame are dressed the same frame.
    app.add_systems(
        PostUpdate,
        (dress_materials, dress_hierarchy, sync_door_meshes).chain(),
    );

    // 13.7: `show_rooms` draws the rooms while they are shown.
    app.add_systems(
        Update,
        draw_rooms
            .run_if(in_state(AppState::InMatch))
            .run_if(rooms_shown),
    );

    // 12.5: the range targets, racks and pit pick-ups are drawn as boxes;
    // a target turns with the simulation about its lower edge.
    app.add_systems(Startup, spawn_range_visuals);
    app.add_systems(PostUpdate, (sync_range_visuals, sync_pit_visuals).chain());
    Ok(())
}

/// Marks a drawn range target so [`sync_range_visuals`] can turn it.
#[derive(Component)]
struct RangeTargetVisual(String);

/// Marks a drawn pit pick-up so [`sync_pit_visuals`] can hide it.
#[derive(Component)]
struct PitPickupVisual(usize);

/// The rack items; the other maps have no targets and no racks.
fn range_racks(state: &ufg_modes::RangeState) -> Vec<ufg_modes::range::RackItem> {
    if state.targets.is_empty() {
        return Vec::new();
    }
    ufg_modes::range::rack_items()
}

/// 12.5: spawn the targets, the rack weapons and the pit pick-ups.
fn spawn_range_visuals(
    mut commands: Commands,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    state: Res<ufg_modes::RangeState>,
    sim: Res<MatchSim>,
) {
    let Some(mut meshes) = meshes else {
        return;
    };
    let Some(mut materials) = materials else {
        return;
    };
    let target_mat = materials.add(StandardMaterial {
        // Orange, so the plates stand out from the grey walls.
        base_color: Color::srgb(0.85, 0.32, 0.08),
        ..default()
    });
    for t in &state.targets {
        commands.spawn((
            Name::new(format!("target_{}", t.id)),
            Mesh3d(meshes.add(bevy::shape::Cuboid {
                half_size: Vec3::new(0.25, 0.85, 0.01),
            })),
            MeshMaterial3d(target_mat.clone()),
            Transform::from_xyz(t.x as f32, 0.85, t.z as f32),
            RangeTargetVisual(t.id.clone()),
        ));
    }
    // The racks show the gun itself, muzzle up on the wall.
    let models = ufg_render::weapon_view::ModelAssets::new(&mut meshes, &mut materials);
    for item in range_racks(&state) {
        let Some(w) = sim.data.weapons.get(item.weapon_index) else {
            continue;
        };
        models.spawn(
            &mut commands,
            format!("rack_{}", w.id),
            Transform::from_xyz(item.pos[0], item.pos[1], item.pos[2])
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            &ufg_render::weapon_view::gun_parts(w),
        );
    }
    let pit_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.2, 0.6, 0.3),
        ..default()
    });
    let pit: &[_] = if state.targets.is_empty() {
        &[]
    } else {
        &state.pit
    };
    for (i, p) in pit.iter().enumerate() {
        commands.spawn((
            Name::new(format!("pit_{}", p.kind)),
            Mesh3d(meshes.add(bevy::shape::Cuboid {
                half_size: Vec3::splat(0.08),
            })),
            MeshMaterial3d(pit_mat.clone()),
            Transform::from_xyz(p.pos[0], p.pos[1], p.pos[2]),
            PitPickupVisual(i),
        ));
    }
}

/// 12.5: a fallen target turns 90° about its lower edge, tip toward +Z.
fn sync_range_visuals(
    mut visuals: Query<(&RangeTargetVisual, &mut Transform)>,
    state: Res<ufg_modes::RangeState>,
) {
    for (vis, mut tf) in &mut visuals {
        let Some(t) = state.targets.iter().find(|t| t.id == vis.0) else {
            continue;
        };
        let a = ufg_modes::range::fall_angle_deg(t).to_radians();
        tf.rotation = Quat::from_rotation_x(a);
        // The lower edge stays at [x, 0, z]; the centre rides 0.85 m out.
        tf.translation = Vec3::new(t.x as f32, 0.85 * a.cos(), t.z as f32 + 0.85 * a.sin());
    }
}

/// 12.5: a taken pit pick-up is hidden until it returns.
fn sync_pit_visuals(
    mut visuals: Query<(&PitPickupVisual, &mut Transform)>,
    state: Res<ufg_modes::RangeState>,
) {
    for (vis, mut tf) in &mut visuals {
        tf.scale = if state.pit[vis.0].available {
            Vec3::splat(1.0)
        } else {
            Vec3::splat(0.001)
        };
    }
}

/// `Boot` → `MainMenu` → `Connecting` (1.13): the connection is requested
/// at install; the handshake runs on the loopback link.
fn enter_connecting(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::Connecting);
}

/// The welcome arrived (3.7 step 4): `Connecting` → `LoadingMap`.
fn join_accepted(join: Res<ufg_net::connection::JoinState>) -> bool {
    *join == ufg_net::connection::JoinState::Accepted
}

/// 3.7: a reject, a handshake timeout or [`CLIENT_MENU`] of silence returns
/// the client to the menu with the error text (1.8: the menu shows it).
fn join_failed(
    join: Res<ufg_net::connection::JoinState>,
    error: Res<ufg_net::connection::JoinError>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let failed = matches!(
        join.as_ref(),
        ufg_net::connection::JoinState::Rejected(_)
            | ufg_net::connection::JoinState::HandshakeTimeout
            | ufg_net::connection::JoinState::Lost
    );
    if !failed || !matches!(state.get(), AppState::Connecting | AppState::LoadingMap) {
        return;
    }
    warn!("join: {}", error.0.as_deref().unwrap_or("failed"));
    next.set(AppState::MainMenu);
}

fn loading_map(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::LoadingMap);
}

fn enter_in_match(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::InMatch);
}

/// 3.2: the collected input becomes the `ActionState` the client input
/// plugin buffers and sends to the server.
pub fn push_action_state(
    current: Res<CurrentInput>,
    mut states: Query<&mut ActionState<PlayerInput>>,
) {
    for mut state in states.iter_mut() {
        state.0 = current.0;
    }
}

/// Feed the local simulation from the exact `ActionState` snapshot that was
/// buffered for this tick. During replay Lightyear restores that snapshot, so
/// the replayed tick consumes the same input the live tick did.
pub fn send_input(
    input: Query<&ActionState<PlayerInput>>,
    fixed_time: Res<bevy::time::Time<bevy::time::Fixed>>,
    local_timeline: Res<lightyear::prelude::LocalTimeline>,
    interpolation_timeline: Res<lightyear::prelude::InterpolationTimeline>,
    mut writers: MessageWriter<PlayerInputMessage>,
    mut sim: ResMut<MatchSim>,
) {
    if let Some(state) = input.iter().next() {
        let delay =
            ufg_net::lag::shot_delay_ticks(&fixed_time, &local_timeline, &interpolation_timeline);
        writers.write(PlayerInputMessage(state.0));
        sim.shot_delay_ticks = delay;
    }
}

/// The camera and the aim follow the simulation (1.14).
fn sync_view(
    sim: Res<MatchSim>,
    prediction: Res<ufg_net::prediction::PredictionState>,
    mut view: ResMut<ViewPlayer>,
) {
    let (pos, yaw, pitch) = prediction.correction.offset(Instant::now());
    view.motor = sim.player.clone();
    view.aim = sim.aim;
    view.motor.pos = [
        view.motor.pos[0] + pos[0],
        view.motor.pos[1] + pos[1],
        view.motor.pos[2] + pos[2],
    ];
    view.aim.view_yaw_deg += yaw;
    view.aim.view_pitch_deg += pitch;
    view.ads_t = sim.ads_t;
    view.armed = sim.armed;
    view.sight = match sim.weapon.held {
        Held::Primary => Some(&sim.inv.guns[0]),
        Held::Secondary => Some(&sim.inv.guns[1]),
        _ => None,
    }
    .and_then(|gun| {
        let w = sim.data.weapons.get(usize::from(gun.weapon))?;
        Some(ufg_render::weapon_view::sight_of_gun(w, gun.sight))
    });
    view.dead = sim.dead;
    if sim.dead {
        // The camera lies on the floor, not in it.
        view.dead_pos = Vec3::from(sim.player.pos) + Vec3::Y * 0.25;
    } else {
        view.dead_vel = 0.0;
    }
}

/// The visibility of the closed doors follows the simulation (6.7, 12.1).
fn sync_doors(sim: Res<MatchSim>, mut visibility: ResMut<MapVisibility>) {
    visibility.closed_doors = closed_doors_of(&sim);
}

/// Remove the old map; children go with their parent.
pub(crate) fn despawn_world(world: &mut World, root: Entity) {
    world.despawn(root);
}

/// Spawn the greybox world once `rooms.glb` is ready (1.14).
fn spawn_world_glb(
    mut commands: Commands,
    gltfs: Res<Assets<Gltf>>,
    rooms: Res<RoomsGlb>,
    mut spawned: ResMut<RoomsSpawned>,
    mut scene: ResMut<RoomsScene>,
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
    if let Some(scene_asset) = gltf.default_scene.clone() {
        let root = commands
            .spawn((
                WorldAssetRoot(scene_asset),
                Transform::default(),
                Visibility::default(),
            ))
            .id();
        scene.0 = Some(root);
    }
}

/// The placeholder base colour texture of a material (6.6): the client loads
/// `cooked/tex/<id>_bc.png` when it exists; without it the tint alone shows.
fn placeholder_texture(
    dir: &OfflineDir,
    asset_server: &AssetServer,
    id: &str,
) -> Option<Handle<Image>> {
    let path = dir.0.join("tex").join(format!("{id}_bc.png"));
    if path.is_file() {
        Some(
            asset_server
                .load_builder()
                .with_settings(|s: &mut bevy::image::ImageLoaderSettings| {
                    s.sampler = bevy::image::ImageSampler::Descriptor(
                        bevy::image::ImageSamplerDescriptor {
                            address_mode_u: bevy::image::ImageAddressMode::Repeat,
                            address_mode_v: bevy::image::ImageAddressMode::Repeat,
                            ..bevy::image::ImageSamplerDescriptor::linear()
                        },
                    );
                })
                .load::<Image>(format!("tex/{id}_bc.png")),
        )
    } else {
        None
    }
}

/// Bug #48 (6.6, 6.7.5, 6.7.3): the greybox `rooms.glb` carries one white
/// placeholder material for everything and no layers. The client colours
/// every mesh from `materials.ron` by its glb material name, puts the room
/// meshes under one [`RoomRoot`] per room with [`room_mesh_bundle`], the
/// `shadow_proxy` on the shadow layer only, and marks the door leaves.
/// [`sync_door_meshes`] turns the leaves with the simulation.
///
/// The glb carries a node per mesh: the node has the name (`D01__concrete`,
/// `door_d03_0`, `shadow_proxy`), the child has the mesh and the glb
/// material name. Materials are dressed on the child, the hierarchy on the
/// node.
fn dress_materials(
    mut commands: Commands,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    asset_server: Res<AssetServer>,
    dir: Res<OfflineDir>,
    table: Res<WorldMaterials>,
    meshes: Query<(Entity, &GltfMaterialName, Option<&Dressed>)>,
) {
    let Some(mut materials) = materials else {
        return;
    };
    for (entity, gltf_name, _dressed) in meshes.iter().filter(|(_, _, d)| d.is_none()) {
        let material_name = gltf_name.0.as_str();
        let Some(def) = table.0.get(material_name) else {
            continue;
        };
        let handle = materials.add(StandardMaterial {
            base_color: Color::srgb(
                def.tint[0] as f32 / 255.0,
                def.tint[1] as f32 / 255.0,
                def.tint[2] as f32 / 255.0,
            ),
            perceptual_roughness: def.roughness,
            metallic: def.metallic,
            base_color_texture: placeholder_texture(&dir, &asset_server, material_name),
            cull_mode: if def.cutout || def.double_sided {
                None
            } else {
                Some(Face::Back)
            },
            emissive: if def.emissive_strength > 0.0 {
                LinearRgba::rgb(
                    def.tint[0] as f32 / 255.0 * def.emissive_strength,
                    def.tint[1] as f32 / 255.0 * def.emissive_strength,
                    def.tint[2] as f32 / 255.0 * def.emissive_strength,
                )
            } else {
                LinearRgba::BLACK
            },
            ..default()
        });
        commands
            .entity(entity)
            .insert(MeshMaterial3d(handle))
            .insert(Dressed);
    }
}

/// Bug #48 (6.7, 6.7.5, 12.1): the hierarchy and the layer of every named
/// node — the shadow proxy casts on the shadow layer, room meshes go under
/// their room root, door leaves follow the simulation.
fn dress_hierarchy(
    mut commands: Commands,
    visibility: Res<MapVisibility>,
    sim: Res<MatchSim>,
    mut roots: ResMut<RoomRootCache>,
    scene: Res<RoomsScene>,
    nodes: Query<(Entity, &Name, Option<&Dressed>)>,
    children: Query<(Entity, &ChildOf)>,
) {
    for (entity, name, _dressed) in nodes.iter().filter(|(_, _, d)| d.is_none()) {
        let name = name.as_str();
        if name == "shadow_proxy" {
            // Bug #48 (6.7): the proxy is not drawn, it casts.
            commands.entity(entity).insert(shadow_proxy_layers());
            for (child, parent) in children.iter() {
                if parent.parent() == entity {
                    commands.entity(child).insert(shadow_proxy_layers());
                }
            }
            commands.entity(entity).insert(Dressed);
            continue;
        }
        if let Some((room, _surface)) = name.split_once("__") {
            // Room mesh: layer 0, no shadow, under the room's root.
            let Some(index) = visibility
                .rooms
                .iter()
                .position(|r| r.id == room)
                .map(|index| index as u8)
            else {
                continue;
            };
            let root = *roots.0.entry(room.to_owned()).or_insert_with(|| {
                // Bug #48 (1.13): the room roots hang under the world root,
                // so despawning the world takes them and everything below.
                if let Some(parent) = scene.0 {
                    commands
                        .spawn((
                            ufg_render::visibility::RoomRoot(index),
                            Transform::default(),
                            Visibility::Visible,
                            ChildOf(parent),
                        ))
                        .id()
                } else {
                    commands
                        .spawn((
                            ufg_render::visibility::RoomRoot(index),
                            Transform::default(),
                            Visibility::Visible,
                        ))
                        .id()
                }
            });
            commands.entity(entity).insert(room_mesh_bundle());
            commands.entity(entity).insert(ChildOf(root));
            for (child, parent) in children.iter() {
                if parent.parent() == entity {
                    commands.entity(child).insert(room_mesh_bundle());
                }
            }
            commands.entity(entity).insert(Dressed);
        } else if let Some(rest) = name
            .strip_prefix("door_")
            .filter(|rest| rest.ends_with("_0") || rest.ends_with("_1"))
            && let Some((id, leaf)) = rest.rsplit_once('_')
            && let Some(index) = sim.map.doors.iter().position(|d| d.id == id)
        {
            // Door leaf: not under the room root (6.7.3); the leaf system
            // turns it and the visibility system hides it.
            commands.entity(entity).insert(DoorLeaf {
                door: index,
                second: leaf == "1",
            });
            commands.entity(entity).insert(Dressed);
        }
    }
}

/// Bug #48 (12.1, 6.7.3): turn every door leaf mesh around its hinge with
/// the simulation. The first leaf turns by −(dir × angle), the second by
/// +(dir × angle), so both tips swing away from the user and the drawn leaf
/// agrees with [`ufg_sim::doors::leaf_bounds`].
fn sync_door_meshes(sim: Res<MatchSim>, mut leaves: Query<(&DoorLeaf, &mut Transform)>) {
    for (leaf, mut transform) in leaves.iter_mut() {
        let Some(door) = sim.door_sims.get(leaf.door) else {
            continue;
        };
        let a = door.state.dir as f32 * door.angle_deg().to_radians();
        transform.rotation = Quat::from_rotation_y(if leaf.second { a } else { -a });
    }
}

/// SPEC.md 13.7: `show_rooms` draws the room boxes and the portals as lines
/// and prints the current room ID; again it turns them off.
fn draw_rooms(
    mut gizmos: Gizmos,
    sim: Res<MatchSim>,
    visibility: Res<MapVisibility>,
    mut last_room: Local<Option<String>>,
) {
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
    let id = here
        .map(|index| visibility.rooms[index as usize].id.clone())
        .unwrap_or_else(|| "outside".to_owned());
    // Bug #49: one log line when the room changes, not one per frame.
    if last_room.as_deref() != Some(id.as_str()) {
        info!("show_rooms: {id}");
        *last_room = Some(id);
    }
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
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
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
