//! ufg — client binary library (SPEC.md 1.1): the app shell.
//!
//! CORE-08 (SPEC.md 1.8, 13.7): app states, overlay state and the
//! development console. The shell is empty — no window content beyond
//! `DefaultPlugins`, no assets: `Boot` leaves immediately so a fresh start
//! reaches an empty main menu.
#![forbid(unsafe_code)]

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use thiserror::Error;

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
    #[error("unknown console command `{0}`")]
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

/// Tab opens the scoreboard overlay while in a match (SPEC.md 1.8: overlays
/// exist only while `InMatch`; the simulation never pauses).
fn toggle_scoreboard(
    keys: Res<ButtonInput<KeyCode>>,
    current: Res<State<OverlayState>>,
    mut next: ResMut<NextState<OverlayState>>,
) {
    if keys.just_pressed(KeyCode::Tab) {
        next.set(if matches!(current.get(), OverlayState::Scoreboard) {
            OverlayState::None
        } else {
            OverlayState::Scoreboard
        });
    }
}

/// `Boot` leaves as soon as the shell starts (SPEC.md 1.8: it leaves when
/// core assets are loaded — none exist yet, so it leaves immediately).
fn enter_main_menu(mut next: ResMut<NextState<AppState>>) {
    next.set(AppState::MainMenu);
}

/// Install the app shell: states, the `Boot` → `MainMenu` transition,
/// overlays and the development console. Works with any plugin set, including
/// [`ufg_testkit`]'s headless app.
pub fn install_shell(app: &mut App) -> &mut App {
    app.add_plugins(StatesPlugin)
        .init_resource::<ConsoleOpen>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_state::<OverlayState>()
        .insert_state(AppState::Boot)
        .add_systems(Startup, enter_main_menu)
        .add_systems(Update, console_f1)
        .add_systems(
            Update,
            toggle_scoreboard.run_if(in_state(AppState::InMatch)),
        );
    app
}
