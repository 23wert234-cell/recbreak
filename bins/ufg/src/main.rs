//! ufg — client binary (SPEC.md 1.1): window plus the app shell.
#![forbid(unsafe_code)]

use std::time::Duration;

use bevy::app::{App, AppExit, PluginGroup, Update};
use bevy::log::LogPlugin;
use bevy::prelude::DefaultPlugins;
use bevy::window::WindowPlugin;
use clap::Parser;
use ufg_core::{crash, dirs, log};

/// SPEC.md 1.13 — client command line.
#[derive(Parser)]
struct Args {
    /// Start normally, stay for this many seconds, exit. Exit code 5 on failure.
    #[arg(long, value_name = "SECONDS")]
    smoke_test: Option<u64>,
    /// Start the sandbox of one cooked map without a server (SPEC.md 1.13).
    #[arg(long, value_name = "MAP")]
    sandbox: Option<String>,
}

fn main() -> AppExit {
    let args = Args::parse();
    let data_dir = dirs::data_dir();
    if let Err(e) = log::init(&data_dir) {
        eprintln!("no log file: {e}");
    }
    crash::install_hook(&data_dir, crash::CrashInfo::default());

    let mut app = App::new();
    // SPEC.md 1.10: a failing system is logged, the App continues.
    app.set_error_handler(bevy::ecs::error::error);
    // 1.15: with a sandbox, the asset root is the cooked directory.
    let sandbox_dir = if args.sandbox.is_some() {
        // The asset IO joins `file_path` onto the executable directory, so
        // an absolute cooked directory is required (1.15).
        dirs::cooked_dir().map(|dir| dir.canonicalize().unwrap_or(dir))
    } else {
        None
    };
    app.add_plugins(
        DefaultPlugins
            .build()
            // `log::init` has already installed the subscriber.
            .disable::<LogPlugin>()
            .set(WindowPlugin {
                primary_window: Some(ufg::main_window()),
                ..WindowPlugin::default()
            })
            .set(bevy::asset::AssetPlugin {
                file_path: sandbox_dir
                    .as_ref()
                    .map(|dir| dir.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "assets".to_owned()),
                ..Default::default()
            }),
    );
    ufg::install_shell(&mut app);
    ufg::install_window_parts(&mut app);
    if let Some(map) = &args.sandbox
        && let Err(e) = ufg::sandbox::install_sandbox(&mut app, map)
    {
        eprintln!("{e}");
        return AppExit::from_code(ufg_core::exit::EXIT_BAD_COOKED_FILE as u8);
    }
    if let Some(seconds) = args.smoke_test {
        app.insert_resource(ufg::SmokeTest::new(Duration::from_secs(seconds)))
            .add_systems(Update, ufg::run_smoke_test);
    }
    app.run()
}
