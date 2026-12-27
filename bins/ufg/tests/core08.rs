//! CORE-08 — app shell (SPEC.md 1.8, 13.7). Every value copied from the spec
//! tables is compared against the code (AGENTS.md rule). The "Done when"
//! column is proven here: boot reaches an empty main menu.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::App;
use bevy::prelude::{ButtonInput, KeyCode, State};
use ufg::{
    APP_STATES, AppState, CONSOLE_COMMANDS, CONSOLE_ENABLED, ConsoleError, ConsoleOpen,
    OVERLAY_STATES, OverlayState, install_shell, parse_console_line,
};
use ufg_testkit::headless::build_headless_app;

const ARCH: &str = include_str!("../../../docs/spec/01-architecture.md");
const UI: &str = include_str!("../../../docs/spec/13-ui.md");

/// All backtick-quoted tokens of `text`, in order.
fn backticks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        rest = &rest[start + 1..];
        match rest.find('`') {
            Some(end) => {
                out.push(rest[..end].to_owned());
                rest = &rest[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// The text between the `## 1.8` heading and the next `## ` heading.
fn section_1_8() -> String {
    let after = ARCH
        .split("## 1.8 App states")
        .nth(1)
        .expect("spec has section 1.8");
    after
        .split("\n## ")
        .next()
        .expect("section 1.8 has an end")
        .to_owned()
}

#[test]
fn spec_tables_match_code() {
    // 1.8 app-state table: first column, in order.
    let spec_states: Vec<String> = section_1_8()
        .lines()
        .filter(|line| line.starts_with('|'))
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .next()
                .expect("table row has a first cell")
                .trim()
                .trim_matches('`')
                .to_owned()
        })
        .filter(|name| APP_STATES.contains(&name.as_str()))
        .collect();
    assert_eq!(spec_states, APP_STATES);

    // 1.8 overlay sentence: `None`, `Scoreboard`, `Loadout`, `Pause`.
    let section = section_1_8();
    let overlay_line = section
        .lines()
        .find(|line| line.starts_with("`Overlay`"))
        .expect("spec has the overlay sentence");
    let overlay_tokens = backticks(overlay_line);
    let spec_overlays: Vec<String> = overlay_tokens[2..].to_vec();
    assert_eq!(spec_overlays, OVERLAY_STATES);

    // 13.7 commands, in order (the first backtick is the `F1` key).
    let console_line = UI
        .lines()
        .find(|line| line.contains("Development builds only"))
        .expect("spec has the console paragraph");
    let tokens = backticks(console_line);
    let spec_commands: Vec<String> = tokens[1..].to_vec();
    assert_eq!(spec_commands, CONSOLE_COMMANDS);
}

/// `DefaultPlugins` already contains `StatesPlugin`; a second one panics and
/// the real game did not start.
#[test]
fn shell_works_when_states_plugin_is_already_there() {
    let mut app = build_headless_app();
    app.add_plugins(bevy::state::app::StatesPlugin);
    install_shell(&mut app);
    app.update();
    assert_eq!(
        app.world().resource::<State<AppState>>().get(),
        &AppState::MainMenu
    );
}

/// 1.8 window table.
#[test]
fn window_matches_spec() {
    let section = section_1_8();
    assert!(section.contains("| Title | String key `game.title` |"));
    assert!(section.contains("1280×720, windowed, resizable, minimum 960×540"));
    assert!(section.contains("| Clear colour | `#0B0D0C` |"));
    let window = ufg::main_window();
    assert_eq!(window.title, "Recbreak");
    assert_eq!((window.width(), window.height()), (1280.0, 720.0));
    assert_eq!(window.resize_constraints.min_width, 960.0);
    assert_eq!(window.resize_constraints.min_height, 540.0);
    assert!(window.resizable);
    assert_eq!(ufg::CLEAR_COLOR.to_srgba().to_hex(), "#0B0D0C");
}

/// 1.13 `--smoke-test`: 0 after the time in the first state after `Boot`,
/// 5 when a message with level `error` was logged.
#[test]
fn smoke_test_reports_errors() {
    use bevy::app::{AppExit, Update};
    use std::time::Duration;

    assert!(ARCH.contains("| `--smoke-test <seconds>` |"));
    assert_eq!(ufg::SMOKE_BOOT_LIMIT, Duration::from_secs(60));

    let run = || {
        let mut app = build_headless_app();
        install_shell(&mut app);
        app.insert_resource(ufg::SmokeTest::new(Duration::ZERO))
            .add_systems(Update, ufg::run_smoke_test);
        for _ in 0..3 {
            app.update();
        }
        app.should_exit()
    };
    let dir = std::env::temp_dir().join("ufg-core08-smoke");
    ufg_core::log::init(&dir).unwrap();
    assert_eq!(run(), Some(AppExit::Success));
    tracing::error!("on purpose");
    assert_eq!(ufg_core::log::error_count(), 1);
    assert_eq!(run(), Some(AppExit::from_code(5)));
}

#[test]
fn boot_reaches_empty_main_menu() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    app.update();

    let world = app.world();
    assert_eq!(
        world.resource::<State<AppState>>().get(),
        &AppState::MainMenu
    );
    // The overlay starts empty and only exists while in a match.
    assert_eq!(
        world.resource::<State<OverlayState>>().get(),
        &OverlayState::None
    );
}

#[test]
fn f1_toggles_console_in_development_builds() {
    assert_eq!(CONSOLE_ENABLED, cfg!(debug_assertions));

    let mut app = build_headless_app();
    install_shell(&mut app);
    app.update();
    assert!(!app.world().resource::<ConsoleOpen>().0);

    press_key(&mut app, KeyCode::F1);
    assert!(app.world().resource::<ConsoleOpen>().0);
    press_key(&mut app, KeyCode::F1);
    assert!(!app.world().resource::<ConsoleOpen>().0);
}

#[test]
fn scoreboard_is_a_hold_and_other_overlays_block_tab() {
    assert!(
        UI.contains("| Scoreboard | Tab (hold) |"),
        "spec 13.5 hold row"
    );

    let mut app = build_headless_app();
    install_shell(&mut app);
    app.update();

    // Not in a match: the overlay systems do not run.
    press_key(&mut app, KeyCode::Tab);
    release_key(&mut app, KeyCode::Tab);
    assert_eq!(overlay(&app), OverlayState::None);

    use bevy::prelude::AppExtStates;
    app.insert_state(AppState::InMatch);

    // 13.5: Tab holds the scoreboard open while the key is down.
    press_key(&mut app, KeyCode::Tab);
    // The state transition applies on the next frame while the key is down.
    app.update();
    assert_eq!(overlay(&app), OverlayState::Scoreboard);
    // Still open on later frames with the key down — not a toggle.
    app.update();
    assert_eq!(overlay(&app), OverlayState::Scoreboard);
    // Releasing closes it.
    release_key(&mut app, KeyCode::Tab);
    assert_eq!(overlay(&app), OverlayState::None);

    // With another overlay open, Tab does nothing.
    app.insert_state(OverlayState::Pause);
    press_key(&mut app, KeyCode::Tab);
    app.update();
    assert_eq!(overlay(&app), OverlayState::Pause);
    release_key(&mut app, KeyCode::Tab);
    assert_eq!(overlay(&app), OverlayState::Pause);
}

fn overlay(app: &App) -> OverlayState {
    *app.world().resource::<State<OverlayState>>().get()
}

#[test]
fn console_parses_every_spec_command() {
    for name in CONSOLE_COMMANDS {
        let cmd = parse_console_line(&format!("{name} arg1 arg2")).expect("spec command");
        assert_eq!(cmd.name, *name);
        assert_eq!(cmd.args, ["arg1", "arg2"]);
        assert_eq!(
            parse_console_line(name).expect("spec command").args,
            Vec::<String>::new()
        );
    }
    assert_eq!(
        parse_console_line(""),
        Err(ConsoleError::UnknownCommand(String::new()))
    );
    assert_eq!(
        parse_console_line("fly me to the moon"),
        Err(ConsoleError::UnknownCommand("fly".to_owned()))
    );
}

fn press_key(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
}

/// Release the key; the transition applies on the following frame.
fn release_key(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear_just_pressed(key);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(key);
    app.update();
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear_just_released(key);
}
