//! CORE-10 (SPEC.md 13.7): the console window — its values are compared
//! with the spec table, typed lines run and answer one line each, Up/Down
//! walk the last 32 lines, no input reaches the game while it is open, and
//! every command answers with its task's behaviour or `not available yet`.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::ecs::entity::Entity;
use bevy::ecs::message::Messages;
use bevy::gltf::Gltf;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::math::Vec3;
use bevy::prelude::{ButtonInput, KeyCode, Name, Text};
use bevy::time::{Time, Virtual};
use bevy::ui::{BackgroundColor, Node, PositionType, Val};
use ufg::console::{
    CONSOLE_BG, CONSOLE_HEIGHT_FRAC, CONSOLE_HISTORY_LEN, CONSOLE_MAX_LINES, CONSOLE_PROMPT,
    ConsoleBuffer,
};
use ufg::{APP_STATES, ConsoleLog, ConsoleOpen, OVERLAY_STATES, install_shell, run_console_line};
use ufg_sim::aim::AimState;
use ufg_sim::plugin::{MatchSim, NOCLIP_SPEED_MPS};
use ufg_testkit::headless::{build_headless_app, run_fixed_updates};

/// 1.6: one tick is `1 / TICK_HZ` seconds.
const TICK_S: f32 = 1.0 / ufg_core::tick::TICK_HZ as f32;

const UI: &str = include_str!("../../../docs/spec/13-ui.md");

/// The text of section 13.7, up to the next `## ` heading.
fn section_13_7() -> String {
    let after = UI.split("## 13.7 Console").nth(1).expect("spec has 13.7");
    after
        .split("\n## ")
        .next()
        .expect("13.7 has an end")
        .to_owned()
}

/// One cell of a spec table row, trimmed.
fn cells(line: &str) -> Vec<String> {
    line.trim_matches('|')
        .split('|')
        .map(str::trim)
        .map(str::to_owned)
        .collect()
}

/// The first word of a command cell, without backticks.
fn command_name(cell: &str) -> String {
    cell.trim_matches('`')
        .split_whitespace()
        .next()
        .expect("command cell has a name")
        .to_owned()
}

/// SPEC.md 13.7 table values compared with the code (AGENTS.md rule).
#[test]
fn spec_values_match_code() {
    let section = section_13_7();

    // Position: 40 % of the window height, `#0B0D0C` at 92 %.
    let position = section
        .lines()
        .find(|line| line.starts_with("| Position"))
        .map(cells)
        .expect("spec has the Position row");
    let height: f32 = position[1]
        .split_whitespace()
        .find_map(|word| word.trim_matches('%').parse::<f32>().ok())
        .expect("Position has a percent height");
    assert!((CONSOLE_HEIGHT_FRAC * 100.0 - height).abs() < 1e-6);
    assert!(position[1].contains("#0B0D0C"));
    let alpha: f32 = position[1]
        .split("at ")
        .nth(1)
        .expect("Position has an alpha")
        .split('%')
        .next()
        .expect("alpha is a percent")
        .trim()
        .parse()
        .expect("alpha is a number");
    let rgba = CONSOLE_BG.to_srgba();
    assert!((rgba.alpha - alpha / 100.0).abs() < 1e-6);
    assert_eq!(
        [
            (rgba.red * 255.0).round() as u32,
            (rgba.green * 255.0).round() as u32,
            (rgba.blue * 255.0).round() as u32
        ],
        [0x0b, 0x0d, 0x0c]
    );

    // Content: last 200 lines, input line starting with `> `.
    let content = section
        .lines()
        .find(|line| line.starts_with("| Content"))
        .map(cells)
        .expect("spec has the Content row");
    let max: usize = content[1]
        .split_whitespace()
        .find_map(|word| word.parse::<usize>().ok())
        .expect("Content has a line count");
    assert_eq!(CONSOLE_MAX_LINES, max);
    assert_eq!(CONSOLE_PROMPT, "`> `".trim_matches('`'));

    // Keys: `F1`, Enter runs, Up/Down through the last 32 lines, no input
    // reaches the game while open.
    let keys = section
        .lines()
        .find(|line| line.starts_with("| Keys"))
        .map(cells)
        .expect("spec has the Keys row");
    assert!(keys[1].contains("`F1`"));
    assert!(keys[1].contains("Enter runs the line"));
    assert!(keys[1].contains("no input reaches the game"));
    let history: usize = keys[1]
        .split("last ")
        .nth(1)
        .expect("Keys has a history length")
        .split_whitespace()
        .next()
        .expect("history length is a number")
        .parse()
        .expect("history length parses");
    assert_eq!(CONSOLE_HISTORY_LEN, history);

    // Answer: `unknown command: <name>`.
    let answer = section
        .lines()
        .find(|line| line.starts_with("| Answer"))
        .map(cells)
        .expect("spec has the Answer row");
    let unknown = answer[1]
        .split('`')
        .nth(1)
        .expect("Answer has the unknown-command text")
        .replace("<name>", "foo");
    assert_eq!(
        ufg::ConsoleError::UnknownCommand("foo".to_owned()).to_string(),
        unknown
    );

    // noclip flies at 6 m/s.
    let noclip = section
        .lines()
        .find(|line| line.starts_with("| `noclip`"))
        .map(cells)
        .expect("spec has the noclip row");
    let speed: f32 = noclip[1]
        .split_whitespace()
        .find_map(|word| word.parse::<f32>().ok())
        .expect("noclip has a speed");
    assert!((NOCLIP_SPEED_MPS - speed).abs() < 1e-6);
    // The states and commands the shell carries match the spec tables.
    assert_eq!(APP_STATES.len(), 5);
    assert_eq!(OVERLAY_STATES.len(), 4);
    assert_eq!(ufg::CONSOLE_COMMANDS.len(), 16);
}

/// SPEC.md 13.7: every command exists from its task row; before that task,
/// it answers `not available yet`. The merged tasks are CORE-09 (map,
/// timescale, show_rooms) and PLR-02 (noclip).
#[test]
fn command_table_matches_tasks() {
    let section = section_13_7();
    let mut merged = Vec::new();
    let mut unmerged = Vec::new();
    for line in section.lines() {
        if !line.starts_with("| `") {
            continue;
        }
        let row = cells(line);
        let task = row.last().expect("row has a task").to_owned();
        let name = command_name(&row[0]);
        match task.as_str() {
            "CORE-09" | "PLR-02" => merged.push(name),
            _ => unmerged.push(name),
        }
    }
    // The table has 13 rows: the three `bot_*` commands share one row, `fov` and
    // `sensitivity` another one.
    assert_eq!(merged.len() + unmerged.len(), 13);

    // CORE-09 and PLR-02 are merged: those commands do something.
    let mut app = headless_with_assets();
    // Bug #49: the console comes from the shell, not the sandbox.
    ufg::console::install_console(&mut app);
    ufg::offline::install_offline_in(
        &mut app,
        "depot",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    assert_ne!(run_console_line(&mut app, "map depot"), "not available yet");
    assert_ne!(
        run_console_line(&mut app, "timescale 2"),
        "not available yet"
    );
    assert_ne!(
        run_console_line(&mut app, "show_rooms"),
        "not available yet"
    );
    assert_ne!(run_console_line(&mut app, "noclip"), "not available yet");

    // The other tasks are open: those commands answer `not available yet`.
    for name in &unmerged {
        assert_eq!(
            run_console_line(&mut app, name),
            "not available yet",
            "command {name} should answer `not available yet`"
        );
    }
}

/// A typed line with Enter runs and answers one line (13.7).
#[test]
fn typed_line_with_enter_gives_the_answer() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    press_key(&mut app, KeyCode::F1);

    type_text(&mut app, "timescale 2");
    press_enter(&mut app);
    app.update();

    let log = app.world().resource::<ConsoleLog>();
    assert_eq!(log.0.last().map(String::as_str), Some("timescale 2"));
    let speed = app.world().resource::<Time<Virtual>>().relative_speed();
    assert!((speed - 2.0).abs() < 1e-6);

    type_text(&mut app, "bogus");
    press_enter(&mut app);
    app.update();
    let log = app.world().resource::<ConsoleLog>();
    assert_eq!(
        log.0.last().map(String::as_str),
        Some("unknown command: bogus")
    );
}

/// Up and Down walk the last [`CONSOLE_HISTORY_LEN`] typed lines (13.7).
#[test]
fn history_walks_typed_lines() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    press_key(&mut app, KeyCode::F1);

    for line in ["alpha", "beta"] {
        type_text(&mut app, line);
        press_enter(&mut app);
        app.update();
    }

    press_key_code(&mut app, KeyCode::ArrowUp);
    app.update();
    assert_eq!(app.world().resource::<ConsoleBuffer>().text, "beta");

    press_key_code(&mut app, KeyCode::ArrowUp);
    app.update();
    assert_eq!(app.world().resource::<ConsoleBuffer>().text, "alpha");

    press_key_code(&mut app, KeyCode::ArrowDown);
    app.update();
    assert_eq!(app.world().resource::<ConsoleBuffer>().text, "beta");

    // Past the newest line the fresh line returns (13.7).
    press_key_code(&mut app, KeyCode::ArrowDown);
    app.update();
    let buffer = app.world().resource::<ConsoleBuffer>();
    assert_eq!(buffer.text, "");
    assert_eq!(buffer.hist_idx, None);
}

/// While the console is open, no input reaches the game (13.7).
#[test]
fn no_input_reaches_game_while_open() {
    let mut app = build_headless_app();
    install_shell(&mut app);
    // Bug #47: input is collected per tick, so every frame must advance
    // time by exactly one tick (1/64 s).
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / f64::from(ufg_core::tick::TICK_HZ)),
    ));
    // The first frame warms the clock up (its delta is zero).
    app.update();

    // With the console closed, `W` reaches the game.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    app.update();
    let before = app.world().resource::<ufg::input::CurrentInput>().0.move_y;
    assert!(before > 0, "W did not reach the game: {before}");

    // F1 opens the console: the game sees no keys, W is still held.
    press_key(&mut app, KeyCode::F1);
    assert!(app.world().resource::<ConsoleOpen>().0);
    app.update();
    let during = app.world().resource::<ufg::input::CurrentInput>().0.move_y;
    assert_eq!(
        during, 0,
        "input reached the game while the console is open"
    );

    // F1 closes it; W, still held, reaches the game again.
    press_key(&mut app, KeyCode::F1);
    assert!(!app.world().resource::<ConsoleOpen>().0);
    app.update();
    let after = app.world().resource::<ufg::input::CurrentInput>().0.move_y;
    assert_eq!(after, before, "W did not reach the game after closing");
}

/// The console window: top, full width, 40 % of the height, `#0B0D0C` at
/// 92 % (13.7), with the answer lines and the `> ` input line below them.
#[test]
fn console_window_matches_spec() {
    let mut app = build_headless_app();
    install_shell(&mut app);

    press_key(&mut app, KeyCode::F1);
    app.update();

    let root = console_root(&mut app).expect("console root spawned");
    let node = app.world().get::<Node>(root).expect("root has a Node");
    assert!(matches!(node.position_type, PositionType::Absolute));
    assert!(matches!(node.left, Val::Px(v) if v == 0.0));
    assert!(matches!(node.top, Val::Px(v) if v == 0.0));
    assert!(matches!(node.width, Val::Percent(v) if v == 100.0));
    assert!(matches!(node.height, Val::Percent(v) if (v - 40.0).abs() < 1e-6));
    let bg = app
        .world()
        .get::<BackgroundColor>(root)
        .copied()
        .expect("root has a BackgroundColor");
    let rgba = bg.0.to_srgba();
    assert!((rgba.alpha - 0.92).abs() < 1e-6);

    // The input line starts with `> ` (13.7).
    let mut query = app.world_mut().query::<&Text>();
    let input = query
        .iter(app.world())
        .map(|text| text.0.clone())
        .find(|text| text.starts_with(CONSOLE_PROMPT))
        .expect("an input line starting with `> ` exists");
    assert_eq!(input, CONSOLE_PROMPT);

    // F1 again closes the console and despawns it (13.7).
    press_key(&mut app, KeyCode::F1);
    app.update();
    assert!(
        console_root(&mut app).is_none(),
        "console was not despawned"
    );
}

/// PLR-02 `noclip`: the own Body flies at 6 m/s in the view direction.
#[test]
fn noclip_flies_at_six_metres_per_second() {
    let mut app = headless_with_assets();
    // Bug #49: the console comes from the shell, not the sandbox.
    ufg::console::install_console(&mut app);
    ufg::offline::install_offline_in(
        &mut app,
        "depot",
        &cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    assert_eq!(run_console_line(&mut app, "noclip"), "noclip on");

    let start = {
        let mut sim = app.world_mut().resource_mut::<MatchSim>();
        sim.aim = AimState {
            view_yaw_deg: 90.0,
            view_pitch_deg: 0.0,
            ..AimState::default()
        };
        sim.player.pos
    };

    let ticks = 10u32;
    run_fixed_updates(&mut app, ticks);

    let sim = app.world().resource::<MatchSim>();
    let expected = NOCLIP_SPEED_MPS * TICK_S * ticks as f32;
    let delta = Vec3::from_array(sim.player.pos) - Vec3::from_array(start);
    assert!(
        (delta - Vec3::new(expected, 0.0, 0.0)).length() < 1e-3,
        "noclip flight {delta:?}, expected +x {expected}"
    );
    assert!(!sim.player.grounded, "noclip is not flight");
    assert_eq!(sim.player.vel, [0.0; 3]);

    // Again: off, and the normal movement path resumes.
    assert_eq!(run_console_line(&mut app, "noclip"), "noclip off");
    assert!(!app.world().resource::<MatchSim>().noclip);
}

/// The cooked directory of this repository; the cooker must have run.
fn cooked_dir() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked");
    assert!(
        dir.join("maps/depot/map.bin").is_file(),
        "run `cargo run -p ufg-cook -- map --id depot` first"
    );
    dir
}

/// A headless App with the asset server (the sandbox loads a `Gltf` handle).
fn headless_with_assets() -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin::default());
    app.init_asset::<Gltf>();
    app
}

/// Type text into the console: one [`KeyboardInput`] per character.
fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        send_key(app, KeyCode::Space, Some(ch.to_string()));
    }
}

/// Enter runs the typed line (13.7).
fn press_enter(app: &mut App) {
    press_key_code(app, KeyCode::Enter);
}

fn press_key_code(app: &mut App, key: KeyCode) {
    send_key(app, key, None);
}

fn send_key(app: &mut App, key_code: KeyCode, text: Option<String>) {
    app.world_mut()
        .resource_mut::<Messages<KeyboardInput>>()
        .write(KeyboardInput {
            key_code,
            logical_key: Key::Character(String::new().into()),
            state: ButtonState::Pressed,
            text: text.map(|t| t.into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
}

/// Press a key and run one frame, so `just_pressed` systems see it. The key
/// is released first so a second press of the same key also registers.
fn press_key(app: &mut App, key: KeyCode) {
    {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release(key);
        input.press(key);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear_just_pressed(key);
}

/// The entity named `console`, if the console is open.
fn console_root(app: &mut App) -> Option<Entity> {
    let mut query = app.world_mut().query::<(Entity, &Name)>();
    for (entity, name) in query.iter(app.world()) {
        if name.as_str() == "console" {
            return Some(entity);
        }
    }
    None
}
