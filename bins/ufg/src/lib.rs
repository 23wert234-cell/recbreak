//! ufg — client binary library (SPEC.md 1.1): the app shell.
//!
//! CORE-08 (SPEC.md 1.8, 13.7): app states, overlay state and the
//! development console. The shell is empty — no window content beyond
//! `DefaultPlugins`, no assets: `Boot` leaves immediately so a fresh start
//! reaches an empty main menu.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::state::app::StatesPlugin;
use bevy::window::{CursorGrabMode, CursorOptions, WindowResizeConstraints};
use thiserror::Error;

pub mod bench;
pub mod console;
pub mod input;
pub mod offline;
pub use console::{ConsoleLog, run_console_line};

/// SPEC.md 1.8 app states, in spec order.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    /// Enter: process start. Leave: core assets loaded, pipelines warmed,
    /// settings read — the empty shell has none of these yet, so it leaves
    /// immediately.
    #[default]
    Boot,
    /// Enter: boot finished or match left. Leave: user starts or joins a match.
    MainMenu,
    /// Enter: connection requested. Leave: `Welcome` received → `LoadingMap`;
    /// failure → `MainMenu` with the error text.
    Connecting,
    /// Enter: `Welcome` received. Leave: map cooked files and lightmaps on the
    /// GPU → `InMatch`.
    LoadingMap,
    /// Enter: map ready. Leave: disconnect or leave → `MainMenu`.
    InMatch,
}

/// SPEC.md 1.8 overlay states. `Overlay` is an independent state while in
/// [`AppState::InMatch`]; the simulation never pauses.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OverlayState {
    /// No overlay.
    #[default]
    None,
    Scoreboard,
    Loadout,
    Pause,
}

/// SPEC.md 1.8 app states, in spec order — mirrors [`AppState`].
pub const APP_STATES: &[&str] = &["Boot", "MainMenu", "Connecting", "LoadingMap", "InMatch"];

/// SPEC.md 1.8 overlay states, in spec order — mirrors [`OverlayState`].
pub const OVERLAY_STATES: &[&str] = &["None", "Scoreboard", "Loadout", "Pause"];

/// SPEC.md 13.7 console commands, in spec order.
pub const CONSOLE_COMMANDS: &[&str] = &[
    "map",
    "bot_add",
    "bot_kick",
    "bot_level",
    "give",
    "noclip",
    "god",
    "timescale",
    "net_sim",
    "ai_debug",
    "show_hitboxes",
    "show_rooms",
    "bench",
    "quality",
    "fov",
    "sensitivity",
];

/// SPEC.md 13.7: the console exists in development builds only.
#[cfg(debug_assertions)]
pub const CONSOLE_ENABLED: bool = true;
#[cfg(not(debug_assertions))]
pub const CONSOLE_ENABLED: bool = false;

/// SPEC.md 13.7: whether the development console is open.
#[derive(Resource, Default)]
pub struct ConsoleOpen(pub bool);

/// SPEC.md 13.7 parse error.
#[derive(Debug, Error, PartialEq)]
pub enum ConsoleError {
    /// The line is empty or its first word is not a console command.
    /// 13.7: the answer of an unknown command is `unknown command: <name>`.
    #[error("unknown command: {0}")]
    UnknownCommand(String),
}

/// A parsed console line: a known command plus its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleCommand {
    /// The command name — always one of [`CONSOLE_COMMANDS`].
    pub name: String,
    /// Everything after the command name, whitespace-split.
    pub args: Vec<String>,
}

/// Parse one console line (SPEC.md 13.7). The first word must be a known
/// command; the rest are arguments.
pub fn parse_console_line(line: &str) -> Result<ConsoleCommand, ConsoleError> {
    let mut words = line.split_whitespace();
    let name = words
        .next()
        .ok_or(ConsoleError::UnknownCommand(String::new()))?;
    if !CONSOLE_COMMANDS.contains(&name) {
        return Err(ConsoleError::UnknownCommand(name.to_owned()));
    }
    Ok(ConsoleCommand {
        name: name.to_owned(),
        args: words.map(str::to_owned).collect(),
    })
}

/// Toggle the console (SPEC.md 13.7: key `F1`, development builds only).
pub fn toggle_console(open: &mut ConsoleOpen) {
    if CONSOLE_ENABLED {
        open.0 = !open.0;
    }
}

/// F1 opens and closes the development console (SPEC.md 13.7).
fn console_f1(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<ConsoleOpen>) {
    if keys.just_pressed(KeyCode::F1) {
        toggle_console(&mut open);
    }
}

/// Tab holds the scoreboard open while in a match (SPEC.md 13.5: "Tab
/// (hold)"); the overlay exists only while `InMatch` and the simulation
/// never pauses. If another overlay is open, Tab does nothing.
fn toggle_scoreboard(
    keys: Res<ButtonInput<KeyCode>>,
    current: Res<State<OverlayState>>,
    mut next: ResMut<NextState<OverlayState>>,
) {
    if keys.just_pressed(KeyCode::Tab) && matches!(current.get(), OverlayState::None) {
        next.set(OverlayState::Scoreboard);
    }
    if keys.just_released(KeyCode::Tab) && matches!(current.get(), OverlayState::Scoreboard) {
        next.set(OverlayState::None);
    }
}

/// SPEC.md 1.8: main window until settings exist (UI-03).
pub fn main_window() -> Window {
    Window {
        title: ufg_ui::text("game.title").to_owned(),
        resolution: (1280, 720).into(),
        resize_constraints: WindowResizeConstraints {
            min_width: 960.0,
            min_height: 540.0,
            ..default()
        },
        ..default()
    }
}

/// SPEC.md 1.8: clear colour `#0B0D0C`.
pub const CLEAR_COLOR: Color = Color::srgb(11.0 / 255.0, 13.0 / 255.0, 12.0 / 255.0);

/// `MainMenu` before UI-04 shows the clear colour only (SPEC.md 1.8). The
/// two-camera structure (SPEC.md 6.1, REN-01) renders the world image and
/// shows it full-screen; the test scene proves both cameras see the world.
fn spawn_test_scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    ufg_render::testscene::spawn_test_scene(
        &mut commands,
        &mut images,
        &mut meshes,
        &mut materials,
    );
}

/// The parts of the client that need a window and a GPU.
pub fn install_window_parts(app: &mut App) -> &mut App {
    app.insert_resource(ClearColor(CLEAR_COLOR))
        .add_plugins(ufg_render::RenderPlugin)
        .add_systems(Startup, spawn_test_scene.run_if(no_sandbox))
        .add_systems(Startup, crash_file_gpu)
}

/// Bug #48 (6.1): the test cube is for the image tests, not for the offline
/// match and not for the bench. The offline match inserts `RoomsGlb` at install.
fn no_sandbox(rooms: Option<Res<offline::RoomsGlb>>) -> bool {
    rooms.is_none()
}

/// SPEC.md 1.11: crash files name the GPU.
fn crash_file_gpu(gpu: Option<Res<RenderAdapterInfo>>) {
    if let Some(gpu) = gpu {
        ufg_core::crash::set_info(ufg_core::crash::CrashInfo {
            gpu: format!("{} ({}, {:?})", gpu.name, gpu.driver_info, gpu.backend),
            settings: String::new(),
        });
    }
}

/// SPEC.md 1.13 `--smoke-test`: `Boot` must end within this time.
pub const SMOKE_BOOT_LIMIT: Duration = Duration::from_secs(60);

/// SPEC.md 1.13 `--smoke-test <seconds>`.
#[derive(Resource)]
pub struct SmokeTest {
    /// Time to stay in the first state after `Boot`.
    pub stay: Duration,
    started: Instant,
    boot_ended: Option<Instant>,
}

impl SmokeTest {
    /// A test that starts now.
    pub fn new(stay: Duration) -> Self {
        Self {
            stay,
            started: Instant::now(),
            boot_ended: None,
        }
    }
}

/// Ends the App with 0 after `stay`, or with 5 when `Boot` does not end or a
/// message with level `error` was logged.
pub fn run_smoke_test(
    mut test: ResMut<SmokeTest>,
    state: Res<State<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    if test.boot_ended.is_none() && *state.get() != AppState::Boot {
        test.boot_ended = Some(Instant::now());
    }
    let done = match test.boot_ended {
        Some(at) => at.elapsed() >= test.stay,
        None => test.started.elapsed() >= SMOKE_BOOT_LIMIT,
    };
    if done {
        let errors = ufg_core::log::error_count();
        info!("smoke test: state {:?}, {errors} errors", state.get());
        exit.write(if test.boot_ended.is_some() && errors == 0 {
            AppExit::Success
        } else {
            AppExit::from_code(ufg_core::exit::EXIT_SMOKE_TEST as u8)
        });
    }
}

/// `Boot` leaves as soon as the shell starts (SPEC.md 1.8: it leaves when
/// core assets are loaded — none exist yet, so it leaves immediately).
pub(crate) fn enter_main_menu(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::MainMenu);
}

/// Install the app shell: states, the `Boot` → `MainMenu` transition,
/// overlays and the development console. Works with any plugin set, including
/// [`ufg_testkit`]'s headless app.
pub fn install_shell(app: &mut App) -> &mut App {
    // `DefaultPlugins` already contains `StatesPlugin`; adding it twice panics.
    if !app.is_plugin_added::<StatesPlugin>() {
        app.add_plugins(StatesPlugin);
    }
    app.init_resource::<ConsoleOpen>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_state::<OverlayState>()
        .insert_state(AppState::Boot)
        .add_systems(Startup, enter_main_menu)
        .add_systems(Update, console_f1)
        .add_systems(
            Update,
            toggle_scoreboard.run_if(in_state(AppState::InMatch)),
        );
    console::install_console(app);
    input::install_input(app);
    app.add_systems(Update, pointer_follows_state);
    app
}

/// The mouse pointer of SPEC.md 13.5 (bug #47): in a match it is locked
/// and hidden while the window has focus and neither the console nor an
/// overlay is up; everywhere else it is free and visible. On X11 a locked
/// pointer falls back to confined when the grab fails (the platform does
/// this; bevy_window 0.20 has no fallback field).
pub fn pointer_follows_state(
    state: Res<State<AppState>>,
    overlay: Res<State<OverlayState>>,
    open: Res<ConsoleOpen>,
    mut windows: Query<(&mut Window, &mut CursorOptions)>,
) {
    let locked = state.get() == &AppState::InMatch
        && matches!(overlay.get(), OverlayState::None)
        && !open.0
        && windows.iter().any(|(window, _)| window.focused);
    for (_, mut options) in windows.iter_mut() {
        options.visible = !locked;
        options.grab_mode = if locked {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
    }
}
