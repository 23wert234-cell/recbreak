//! CORE-08 — app shell (SPEC.md 1.8, 13.7). Every value copied from the spec
//! tables is compared against the code (AGENTS.md rule). The "Done when"
//! column is proven here: boot reaches an empty main menu.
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
fn scoreboard_overlay_only_while_in_match() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    app.update();

    // Not in a match: the overlay systems do not run.
    tap_key(&mut app, KeyCode::Tab);
    assert_eq!(
        app.world().resource::<State<OverlayState>>().get(),
        &OverlayState::None
    );

    use bevy::prelude::AppExtStates;
    app.insert_state(AppState::InMatch);
    // Headless apps have no keyboard system to clear `just_pressed`, so the
    // tap helper clears it itself; each tap toggles once and applies.
    tap_key(&mut app, KeyCode::Tab);
    assert_eq!(
        app.world().resource::<State<OverlayState>>().get(),
        &OverlayState::Scoreboard
    );
    tap_key(&mut app, KeyCode::Tab);
    assert_eq!(
        app.world().resource::<State<OverlayState>>().get(),
        &OverlayState::None
    );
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

/// One full tap: press, one update where the system sees `just_pressed`,
/// clear the flag so it does not refire, then apply the state transition.
fn tap_key(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear_just_pressed(key);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(key);
    app.update();
}
