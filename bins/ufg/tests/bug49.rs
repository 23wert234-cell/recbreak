#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Bug #49: the console keys were handled twice, `show_rooms` reported the
//! wrong room, the input line sat next to the last answer and the room was
//! logged every frame.
//!
//! 13.7 one answer per command, the camera position decides the room (6.7),
//! the console window is a column and the room is logged on change only.

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::app::App;
use bevy::asset::AssetPlugin;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::FlexDirection;
use ufg::ConsoleLog;
use ufg::ConsoleOpen;
use ufg::install_shell;
use ufg::install_window_parts;
use ufg::offline::install_offline_in;
use ufg_testkit::headless::build_headless_app;

fn repo_cooked_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked")
}

/// A headless app with the full client and the depot sandbox, like
/// `main.rs --sandbox depot` minus the window.
fn headless_app() -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin {
        file_path: repo_cooked_dir().to_string_lossy().into_owned(),
        ..AssetPlugin::default()
    });
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins(bevy::gltf::GltfPlugin::default());
    app.add_plugins(bevy::scene::ScenePlugin);
    app.add_plugins(bevy::world_serialization::WorldSerializationPlugin);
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
    install_offline_in(
        &mut app,
        "depot",
        &repo_cooked_dir(),
        ufg_modes::ModeId::Tdm,
        0,
        "regular",
    )
    .expect("install offline");
    ufg_testkit::headless::no_timeline_wait(&mut app);
    app.finish();
    app
}

/// One `KeyboardInput` for one character, then a frame.
fn send_char(app: &mut App, ch: char) {
    app.world_mut()
        .resource_mut::<bevy::ecs::message::Messages<KeyboardInput>>()
        .write(KeyboardInput {
            key_code: KeyCode::Space,
            logical_key: Key::Character(ch.to_string().into()),
            state: ButtonState::Pressed,
            text: Some(ch.to_string().into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    app.update();
}

fn send_enter(app: &mut App) {
    app.world_mut()
        .resource_mut::<bevy::ecs::message::Messages<KeyboardInput>>()
        .write(KeyboardInput {
            key_code: KeyCode::Enter,
            logical_key: Key::Character(String::new().into()),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    app.update();
}

/// Bug #49 fix 1: one key press produces one character and Enter produces
/// exactly one answer naming the room the camera stands in.
#[test]
fn one_answer_per_command() {
    let mut app = headless_app();
    // Let the view settle so the camera sits where the player does.
    for _ in 0..8 {
        app.update();
    }
    app.world_mut().resource_mut::<ConsoleOpen>().0 = true;
    for ch in "show_rooms".chars() {
        send_char(&mut app, ch);
    }
    send_enter(&mut app);
    let log = app
        .world()
        .resource::<ConsoleLog>()
        .0
        .iter()
        .filter(|line| line.starts_with("show_rooms"))
        .cloned()
        .collect::<Vec<String>>();
    assert_eq!(
        log,
        vec!["show_rooms on, room D01".to_owned()],
        "exactly one answer, and the room comes from the camera position"
    );
}

/// Bug #49 fix 3: the console root is a column so the input line sits below
/// the answers, not next to them.
#[test]
fn console_root_is_a_column() {
    let mut app = headless_app();
    app.world_mut().resource_mut::<ConsoleOpen>().0 = true;
    app.update();
    let root = app
        .world()
        .iter_entities()
        .find(|e| e.get::<Name>().is_some_and(|n| n.as_str() == "console"))
        .map(|e| e.id())
        .expect("console root");
    let node = app.world().get::<Node>(root).expect("console root Node");
    assert_eq!(
        node.flex_direction,
        FlexDirection::Column,
        "answers above, input line below"
    );
}

/// Counts the `show_rooms:` log lines. The systems run on task-pool
/// threads, so a global subscriber counts every thread, not one.
#[derive(Clone)]
struct LineCounter(std::sync::Arc<AtomicUsize>);

impl Write for LineCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.fetch_add(
            text.lines()
                .filter(|line| line.contains("show_rooms:"))
                .count(),
            Ordering::SeqCst,
        );
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Bug #49 fix 4: 100 frames in the same room write one log line.
#[test]
fn room_logged_only_on_change() {
    let counter = std::sync::Arc::new(AtomicUsize::new(0));
    let counter_for_writer = std::sync::Arc::clone(&counter);
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || LineCounter(std::sync::Arc::clone(&counter_for_writer)))
        .with_max_level(tracing::Level::INFO)
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("no other global subscriber");
    let mut app = headless_app();
    for _ in 0..8 {
        app.update();
    }
    // Turn `show_rooms` on through the console; the per-frame room log is
    // what we count.
    let _answer = ufg::run_console_line(&mut app, "show_rooms");
    for _ in 0..100 {
        app.update();
    }
    assert_eq!(
        counter.load(Ordering::SeqCst),
        1,
        "the room is logged when it is turned on and when it changes, not every frame"
    );
}
