//! ufg — client binary (SPEC.md 1.1): window plus the app shell.
#![forbid(unsafe_code)]

use std::time::Duration;

use bevy::app::{App, AppExit, PluginGroup, Startup, Update};
use bevy::ecs::query::With;
use bevy::ecs::system::Query;
use bevy::log::LogPlugin;
use bevy::prelude::DefaultPlugins;
use bevy::window::{PresentMode, PrimaryWindow, Window, WindowPlugin};
use clap::{Parser, Subcommand};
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
    /// Start one cooked map offline through the embedded server (SPEC.md 1.13).
    #[arg(long, value_name = "MAP")]
    map: Option<String>,
    /// The offline match mode (SPEC.md 1.13).
    #[arg(long, default_value = "tdm", value_name = "MODE")]
    mode: String,
    /// The number of bots (SPEC.md 1.13).
    #[arg(long, default_value_t = 0u8, value_name = "N")]
    bots: u8,
    /// The bot level (SPEC.md 1.13, 14-servers).
    #[arg(long, default_value = "regular", value_name = "NAME")]
    bot_level: String,
    /// The 3.10 network profile: lan, good, average, bad.
    #[arg(long, value_name = "PROFILE")]
    net_sim: Option<String>,
    /// SPEC.md 15.2 — run one benchmark scene.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run one benchmark scene and write the JSON report (SPEC.md 15.2).
    Bench {
        /// The scene to run, e.g. `bench_short`.
        scene: String,
        /// The quality level name.
        #[arg(long, value_name = "NAME")]
        level: Option<String>,
        /// The output resolution `WxH`.
        #[arg(long, default_value = "1280x720", value_name = "WxH")]
        output: String,
        /// The JSON report file.
        #[arg(long, value_name = "FILE")]
        json: Option<std::path::PathBuf>,
    },
}

/// SPEC.md 15.2: `--output 1280x720`.
fn parse_output(s: &str) -> Option<[u32; 2]> {
    let (w, h) = s.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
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
    // 1.15: with an offline match or a bench, the asset root is the cooked
    // directory. 15.2: `bench_short` runs on the cooked `depot`.
    let offline_dir = if args.map.is_some() || args.sandbox.is_some() || args.command.is_some() {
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
                file_path: offline_dir
                    .as_ref()
                    .map(|dir| dir.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "assets".to_owned()),
                ..Default::default()
            }),
    );
    ufg::install_shell(&mut app);
    ufg::install_window_parts(&mut app);
    if let Some(map) = &args.map {
        match args.mode.parse::<ufg_modes::ModeId>() {
            Ok(mode) => {
                let net = match &args.net_sim {
                    Some(name) => match ufg_net::prediction::NetProfile::by_name(name) {
                        Some(profile) => Some(profile),
                        None => {
                            eprintln!("unknown net profile {name:?}: lan, good, average, bad");
                            return AppExit::error();
                        }
                    },
                    None => None,
                };
                let result = match net {
                    Some(profile) => ufg::offline::install_offline_net(
                        &mut app,
                        map,
                        mode,
                        args.bots,
                        &args.bot_level,
                        profile,
                    ),
                    None => ufg::offline::install_offline(
                        &mut app,
                        map,
                        mode,
                        args.bots,
                        &args.bot_level,
                    ),
                };
                if let Err(e) = result {
                    eprintln!("{e}");
                    return AppExit::from_code(ufg_core::exit::EXIT_BAD_COOKED_FILE as u8);
                }
            }
            Err(e) => {
                eprintln!("{e}");
                return AppExit::error();
            }
        }
    }
    if let Some(map) = &args.sandbox
        && let Err(e) =
            ufg::offline::install_offline(&mut app, map, ufg_modes::ModeId::Tdm, 0, "regular")
    {
        eprintln!("{e}");
        return AppExit::from_code(ufg_core::exit::EXIT_BAD_COOKED_FILE as u8);
    }
    if let Some(Command::Bench {
        scene,
        level,
        output,
        json,
    }) = args.command
    {
        if let Err(e) =
            ufg::offline::install_offline(&mut app, "depot", ufg_modes::ModeId::Tdm, 0, "regular")
        {
            eprintln!("{e}");
            return AppExit::from_code(ufg_core::exit::EXIT_BAD_COOKED_FILE as u8);
        }
        let output = parse_output(&output).unwrap_or([1280, 720]);
        let opts = ufg::bench::BenchOptions {
            scene,
            level: level.unwrap_or_else(|| "medium".to_owned()),
            output,
            json: json.unwrap_or_else(|| std::path::PathBuf::from("bench.json")),
        };
        match ufg::bench::install_bench(&mut app, opts) {
            Ok(()) => {
                app.add_systems(
                    Startup,
                    move |mut query: Query<&mut Window, With<PrimaryWindow>>| {
                        for mut window in query.iter_mut() {
                            window.present_mode = PresentMode::AutoNoVsync;
                            window.resolution =
                                bevy::window::WindowResolution::new(output[0], output[1]);
                        }
                    },
                );
            }
            Err(e) => {
                eprintln!("{e}");
                return AppExit::error();
            }
        }
    }
    if let Some(seconds) = args.smoke_test {
        app.insert_resource(ufg::SmokeTest::new(Duration::from_secs(seconds)))
            .add_systems(Update, ufg::run_smoke_test);
    }
    app.run()
}
