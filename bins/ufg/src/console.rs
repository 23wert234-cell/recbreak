//! CORE-10 — the development console window (SPEC.md 13.7): the window,
//! the 200-line history, the `> ` input line, the 32-line key history of
//! typed commands, and the one-line answer of every command. The console
//! exists in development builds only, opens with `F1`, and while it is
//! open no input reaches the game.
#![forbid(unsafe_code)]

use bevy::app::{App, Update};
use bevy::ecs::entity::Entity;
use bevy::ecs::message::MessageReader;
use bevy::ecs::system::Commands;
use bevy::ecs::world::World;
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseMotion;
use bevy::math::Vec3;
use bevy::prelude::*;
use bevy::time::Virtual;
use bevy::ui::{BackgroundColor, FlexDirection, Node, PositionType, Val};

use crate::offline;
use crate::{ConsoleCommand, ConsoleOpen, parse_console_line};

/// SPEC.md 13.7: the console window has 40 % of the window height.
pub const CONSOLE_HEIGHT_FRAC: f32 = 0.40;
/// SPEC.md 13.7: background `#0B0D0C` at 92 %.
pub const CONSOLE_BG: Color = Color::srgba(11.0 / 255.0, 13.0 / 255.0, 12.0 / 255.0, 0.92);
/// SPEC.md 13.7: the window shows the last 200 lines.
pub const CONSOLE_MAX_LINES: usize = 200;
/// SPEC.md 13.7: Up and Down go through the last 32 lines.
pub const CONSOLE_HISTORY_LEN: usize = 32;
/// SPEC.md 13.7: the input line starts with `> `.
pub const CONSOLE_PROMPT: &str = "> ";

/// The typed line, its 32-line history and the position in it (13.7).
#[derive(Resource, Default)]
pub struct ConsoleBuffer {
    /// The text of the line being typed.
    pub text: String,
    /// The last [`CONSOLE_HISTORY_LEN`] entered lines, oldest first.
    pub history: Vec<String>,
    /// The line Up/Down shows; `None` is the fresh line.
    pub hist_idx: Option<usize>,
}

/// Lines waiting to run (13.7: Enter runs the line).
#[derive(Resource, Default)]
pub struct ConsoleQueue(Vec<String>);

/// Every console answer, one line each (13.7).
#[derive(Resource, Default)]
pub struct ConsoleLog(pub Vec<String>);

/// The spawned window entities (13.7); `None` while the console is closed.
#[derive(Resource, Default)]
struct ConsoleUiEntities {
    root: Option<Entity>,
    log: Option<Entity>,
    input: Option<Entity>,
}

/// Install the console window, keys and answers into the app (CORE-10).
pub fn install_console(app: &mut App) -> &mut App {
    app.init_resource::<ConsoleBuffer>()
        .init_resource::<ConsoleQueue>()
        .init_resource::<ConsoleLog>()
        .init_resource::<ConsoleUiEntities>()
        .add_message::<KeyboardInput>()
        .add_systems(Update, (console_typing, console_run).chain())
        .add_systems(Update, console_ui);
    app
}

/// Push an entered line into the 32-line history (13.7).
fn push_history(buffer: &mut ConsoleBuffer, line: &str) {
    buffer.history.push(line.to_owned());
    if buffer.history.len() > CONSOLE_HISTORY_LEN {
        buffer.history.remove(0);
    }
    buffer.hist_idx = None;
}

/// Up: the previous line of the history, older the further up (13.7).
fn history_up(buffer: &mut ConsoleBuffer) {
    let len = buffer.history.len();
    let idx = match buffer.hist_idx {
        Some(i) if i > 0 => i - 1,
        _ => {
            if len == 0 {
                return;
            }
            len - 1
        }
    };
    buffer.hist_idx = Some(idx);
    buffer.text = buffer.history[idx].clone();
}

/// Down: the next newer line; past the newest it is the fresh line (13.7).
fn history_down(buffer: &mut ConsoleBuffer) {
    match buffer.hist_idx {
        Some(i) if i + 1 < buffer.history.len() => {
            buffer.hist_idx = Some(i + 1);
            buffer.text = buffer.history[i + 1].clone();
        }
        _ => {
            buffer.hist_idx = None;
            buffer.text.clear();
        }
    }
}

/// Read typed console lines while the console is open (13.7). Mouse motion
/// is drained so it never reaches the game while the console is open.
fn console_typing(
    mut readers: MessageReader<KeyboardInput>,
    mut motion: MessageReader<MouseMotion>,
    open: Res<ConsoleOpen>,
    mut buffer: ResMut<ConsoleBuffer>,
    mut queue: ResMut<ConsoleQueue>,
) {
    for _event in motion.read() {}
    if !crate::CONSOLE_ENABLED || !open.0 {
        return;
    }
    for event in readers.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        match event.key_code {
            KeyCode::Enter => {
                let line = buffer.text.trim().to_owned();
                if !line.is_empty() {
                    push_history(&mut buffer, &line);
                    queue.0.push(line);
                }
                buffer.text.clear();
            }
            KeyCode::Backspace => {
                buffer.text.pop();
            }
            KeyCode::ArrowUp => history_up(&mut buffer),
            KeyCode::ArrowDown => history_down(&mut buffer),
            _ => {
                if let Some(text) = event.text.as_deref() {
                    buffer.text.push_str(text);
                }
            }
        }
    }
}

/// Run the queued console lines; every command prints one line (13.7).
fn console_run(world: &mut World) {
    let lines = std::mem::take(&mut world.resource_mut::<ConsoleQueue>().0);
    for line in lines {
        let answer = execute_line(world, &line);
        world.resource_mut::<ConsoleLog>().0.push(answer.clone());
        info!("{answer}");
    }
}

/// Run one console line, returning its answer (13.7). Public so the tests
/// drive the commands directly.
pub fn run_console_line(app: &mut App, line: &str) -> String {
    let answer = execute_line(app.world_mut(), line);
    app.world_mut()
        .resource_mut::<ConsoleLog>()
        .0
        .push(answer.clone());
    answer
}

fn execute_line(world: &mut World, line: &str) -> String {
    match parse_console_line(line) {
        Err(error) => format!("{error}"),
        Ok(command) => run_command(world, &command),
    }
}

fn run_command(world: &mut World, command: &ConsoleCommand) -> String {
    match command.name.as_str() {
        "map" => map_command(world, command),
        "timescale" => timescale_command(world, command),
        "show_rooms" => show_rooms_command(world),
        "noclip" => noclip_command(world),
        "fov" => view_setting(world, command, 80.0..=120.0, |s| &mut s.fov_deg),
        "sensitivity" => view_setting(world, command, 0.05..=10.0, |s| &mut s.sensitivity),
        // 13.7: a command exists from its task row, else it answers this.
        _ => "not available yet".to_owned(),
    }
}

/// `map <id> [mode]` (13.7): load another cooked map into the offline match.
fn map_command(world: &mut World, command: &ConsoleCommand) -> String {
    let Some(id) = command.args.first() else {
        return "map <id> [mode]: missing map id".to_owned();
    };
    let Some(dir) = world
        .get_resource::<offline::OfflineDir>()
        .map(|d| d.0.clone())
    else {
        return format!("map {id}: no offline match loaded");
    };
    let (layout, map) = match offline::load_cooked(id, &dir) {
        Ok((layout, map, _bytes)) => (layout, map),
        Err(error) => return format!("map {id}: {error}"),
    };
    let data = match ufg_core::data::load_all() {
        Ok(data) => data,
        Err(e) => return format!("data: {e}"),
    };
    let cfg = data.player.clone();
    let inv =
        match ufg_sim::inventory::inventory_at_spawn(&ufg_sim::inventory::default_loadout(), &data)
        {
            Ok(inv) => inv,
            Err(e) => return format!("inventory: {e}"),
        };
    let Some((start, yaw, dummy_start)) = offline::offline_start(&layout, &map) else {
        return format!("map {id}: no player spawn and no spawn points");
    };
    let sim = ufg_sim::plugin::MatchSim::new(map, cfg, start, yaw, dummy_start, data, inv);
    // Bug #48 (1.13): the old world goes first, so no entity of it remains.
    if let Some(root) = world.resource::<offline::RoomsScene>().0 {
        offline::despawn_world(world, root);
    }
    world.insert_resource(offline::RoomsScene(None));
    world.insert_resource(offline::RoomRootCache::default());
    world.insert_resource(ufg_render::visibility::MapVisibility {
        rooms: ufg_render::visibility::room_boxes(&layout),
        closed_doors: offline::closed_doors_of(&sim),
        geometry: match ufg_map::geometry::build(&layout) {
            Ok(geom) => geom,
            Err(errors) => {
                world.insert_resource(sim);
                world.insert_resource(ufg_modes::RangeState::new(&layout));
                world.insert_resource(offline::RoomsGlb(None));
                world.insert_resource(offline::RoomsSpawned(true));
                return format!("map {id}: geometry: {errors:?}");
            }
        },
    });
    world.insert_resource(sim);
    world.insert_resource(ufg_modes::RangeState::new(&layout));
    world.insert_resource(offline::RoomsGlb(Some(
        world
            .resource::<bevy::asset::AssetServer>()
            .load::<bevy::gltf::Gltf>(format!("maps/{id}/rooms.glb")),
    )));
    world.insert_resource(offline::RoomsSpawned(false));
    format!("map {id} loaded")
}

/// `fov` and `sensitivity` (13.7): change a view setting of 13.4 until the
/// game ends; without a value print it.
fn view_setting(
    world: &mut World,
    command: &ConsoleCommand,
    range: std::ops::RangeInclusive<f32>,
    field: fn(&mut ufg_render::CameraSettings) -> &mut f32,
) -> String {
    let name = &command.name;
    let mut settings = world.get_resource_or_init::<ufg_render::CameraSettings>();
    let value = field(&mut settings);
    if let Some(raw) = command.args.first() {
        match raw.parse::<f32>() {
            Ok(new) if range.contains(&new) => *value = new,
            _ => {
                return format!(
                    "{name} <{} to {}>: value out of range",
                    range.start(),
                    range.end()
                );
            }
        }
    }
    format!("{name} {value}")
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
    let Some(mut show) = world.get_resource_mut::<offline::ShowRooms>() else {
        return "show_rooms: no offline match loaded".to_owned();
    };
    show.0 = !show.0;
    if show.0 {
        let rooms = world
            .resource::<ufg_render::visibility::MapVisibility>()
            .rooms
            .clone();
        let player_pos = Vec3::from(world.resource::<ufg_sim::plugin::MatchSim>().player.pos);
        // 6.7: the camera position decides the room; the feet can hang up to
        // 0.015 m below the floor and `room_at` would say "outside".
        let pos = world
            .query_filtered::<&GlobalTransform, With<ufg_render::WorldCamera>>()
            .single(world)
            .map(|transform| transform.translation())
            .unwrap_or(player_pos);
        let here = ufg_render::visibility::room_at(&rooms, pos);
        let id = here
            .map(|index| rooms[index as usize].id.clone())
            .unwrap_or_else(|| "outside".to_owned());
        format!("show_rooms on, room {id}")
    } else {
        "show_rooms off".to_owned()
    }
}

/// `noclip` (13.7, PLR-02): the own Body flies; again: off.
fn noclip_command(world: &mut World) -> String {
    let Some(mut sim) = world.get_resource_mut::<ufg_sim::plugin::MatchSim>() else {
        return "noclip: no body".to_owned();
    };
    sim.noclip = !sim.noclip;
    if sim.noclip {
        "noclip on".to_owned()
    } else {
        "noclip off".to_owned()
    }
}

/// The last [`CONSOLE_MAX_LINES`] answers as one string (13.7).
fn last_lines(log: &ConsoleLog) -> String {
    let start = log.0.len().saturating_sub(CONSOLE_MAX_LINES);
    log.0[start..].join("\n")
}

/// Draw the console window while it is open (13.7): top, full width, 40 %
/// of the height, background `#0B0D0C` at 92 %, the last 200 lines and the
/// `> ` input line below them. Bevy's built-in font until UI-01.
fn console_ui(
    mut commands: Commands,
    open: Res<ConsoleOpen>,
    mut ui: ResMut<ConsoleUiEntities>,
    log: Res<ConsoleLog>,
    buffer: Res<ConsoleBuffer>,
) {
    if !crate::CONSOLE_ENABLED {
        return;
    }
    if open.0 {
        if ui.root.is_none() {
            let root = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Percent(100.0),
                        height: Val::Percent(CONSOLE_HEIGHT_FRAC * 100.0),
                        // Bug #49: a column, so the input line sits below the
                        // answers instead of next to them.
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    BackgroundColor(CONSOLE_BG),
                    Name::new("console"),
                ))
                .id();
            let log_e = commands
                .spawn((Text::new(String::new()), Node::default()))
                .id();
            let input_e = commands
                .spawn((Text::new(CONSOLE_PROMPT.to_owned()), Node::default()))
                .id();
            commands.entity(root).add_child(log_e);
            commands.entity(root).add_child(input_e);
            ui.root = Some(root);
            ui.log = Some(log_e);
            ui.input = Some(input_e);
        }
        if let Some(e) = ui.log {
            commands.entity(e).insert(Text::new(last_lines(&log)));
        }
        if let Some(e) = ui.input {
            commands
                .entity(e)
                .insert(Text::new(format!("{CONSOLE_PROMPT}{}", buffer.text)));
        }
    } else if let Some(root) = ui.root {
        commands.entity(root).despawn();
        ui.root = None;
        ui.log = None;
        ui.input = None;
    }
}

/// The [`CurrentInput`] of the frame is untouched while the console is open
/// (13.7: no input reaches the game). Used as the `run_if` of the input
/// collection. Bug #47: the collection runs in release builds too — only
/// the console itself is compiled out.
pub fn game_input_allowed(open: Res<ConsoleOpen>) -> bool {
    !open.0
}
