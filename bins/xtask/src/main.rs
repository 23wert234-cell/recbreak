//! xtask — developer commands (SPEC.md 1.1).
//!
//! `lint-deps` enforces the crate dependency table of SPEC.md 1.2.
//! `placeholders` writes a valid placeholder for every asset ID (2.2).
//! `lint-assets` checks the CREDITS.ron registry (2.1) and text keys (13.6).
//! `greybox` builds greybox geometry from a layout file (2.2, 12).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use xtask::greybox;
use xtask::lint_assets;
use xtask::placeholders;

/// Crates that may depend on each other (SPEC.md 1.2). Everything not listed
/// is forbidden. `ufg_testkit` may additionally be used as a dev-dependency
/// anywhere.
const TABLE: &[(&str, &[&str])] = &[
    ("ufg_core", &[]),
    ("ufg_map", &["ufg_core"]),
    ("ufg_sim", &["ufg_core", "ufg_map"]),
    ("ufg_modes", &["ufg_core", "ufg_map", "ufg_sim"]),
    ("ufg_ai", &["ufg_core", "ufg_map", "ufg_sim", "ufg_modes"]),
    ("ufg_net", &["ufg_core", "ufg_map", "ufg_sim", "ufg_modes"]),
    (
        "ufg_server",
        &[
            "ufg_core",
            "ufg_map",
            "ufg_sim",
            "ufg_modes",
            "ufg_ai",
            "ufg_net",
        ],
    ),
    ("ufg_render", &["ufg_core", "ufg_map", "ufg_sim"]),
    ("ufg_anim", &["ufg_core", "ufg_map", "ufg_sim"]),
    ("ufg_audio", &["ufg_core", "ufg_map", "ufg_sim"]),
    (
        "ufg_ui",
        &["ufg_core", "ufg_map", "ufg_sim", "ufg_modes", "ufg_net"],
    ),
    (
        "ufg_testkit",
        &[
            "ufg_core",
            "ufg_map",
            "ufg_sim",
            "ufg_modes",
            "ufg_ai",
            "ufg_net",
            "ufg_server",
        ],
    ),
    (
        "ufg",
        &[
            "ufg_core",
            "ufg_map",
            "ufg_sim",
            "ufg_modes",
            "ufg_ai",
            "ufg_net",
            "ufg_server",
            "ufg_render",
            "ufg_anim",
            "ufg_audio",
            "ufg_ui",
            "ufg_testkit",
        ],
    ),
    ("ufg-server", &["ufg_server"]),
    ("ufg-master", &["ufg_core"]),
    ("ufg-cook", &["ufg_core", "ufg_map"]),
];

#[derive(Parser)]
#[command(about = "Developer commands for recbreak")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Enforce the crate dependency table of SPEC.md 1.2.
    LintDeps,
    /// Write a placeholder for every asset ID in data/ (SPEC.md 2.2).
    Placeholders {
        /// Asset data directory.
        #[arg(long, default_value = "data")]
        data: PathBuf,
        /// Output directory for placeholders.
        #[arg(long, default_value = "cooked")]
        out: PathBuf,
    },
    /// Check the CREDITS.ron registry (SPEC.md 2.1) and text keys (13.6).
    LintAssets,
    /// Build greybox geometry from a layout file (SPEC.md 2.2, 12).
    Greybox {
        /// Map id (depot, tower, ward, range, testbox).
        map: String,
        /// Output directory for the greybox GLB.
        #[arg(long, default_value = "target/greybox")]
        out: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::LintDeps => lint_deps(),
        Command::Placeholders { data, out } => run_placeholders(data, out),
        Command::LintAssets => run_lint_assets(),
        Command::Greybox { map, out } => run_greybox(map, out),
    }
}

fn run_placeholders(data: PathBuf, out: PathBuf) -> ExitCode {
    match placeholders::generate(&data, &out) {
        Ok(count) => {
            println!("placeholders: wrote {count} file(s) into {}", out.display());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("placeholders: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run_lint_assets() -> ExitCode {
    match lint_assets::run(&std::path::PathBuf::from(".")) {
        Ok(()) => {
            println!("lint-assets: ok");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run_greybox(map: String, out: PathBuf) -> ExitCode {
    match greybox::build(&map) {
        Ok(boxes) => {
            let nodes: Vec<xtask::glb::MeshNode<'_>> = boxes
                .iter()
                .map(|b| xtask::glb::MeshNode {
                    name: &b.name,
                    geometry: xtask::glb::box_geometry(
                        [
                            ((b.lo[0] + b.hi[0]) / 2.0) as f32,
                            ((b.lo[1] + b.hi[1]) / 2.0) as f32,
                            ((b.lo[2] + b.hi[2]) / 2.0) as f32,
                        ],
                        [
                            ((b.hi[0] - b.lo[0]) / 2.0) as f32,
                            ((b.hi[1] - b.lo[1]) / 2.0) as f32,
                            ((b.hi[2] - b.lo[2]) / 2.0) as f32,
                        ],
                    ),
                    joints: &[],
                })
                .collect();
            let glb = xtask::glb::build_glb(&nodes);
            let path = out.join(format!("{map}.glb"));
            if let Err(e) = std::fs::create_dir_all(&out).and_then(|_| std::fs::write(&path, &glb))
            {
                eprintln!("greybox: {e}");
                return ExitCode::FAILURE;
            }
            match greybox::walkable(&map) {
                Ok(()) => println!(
                    "greybox: {} boxes, walked through, wrote {}",
                    boxes.len(),
                    path.display()
                ),
                Err(errors) => {
                    for e in &errors {
                        eprintln!("greybox: {e}");
                    }
                    return ExitCode::FAILURE;
                }
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("greybox: {message}");
            ExitCode::FAILURE
        }
    }
}

fn lint_deps() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let output = std::process::Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cargo metadata failed: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata parse: {e}"))?;

    let workspace_members: BTreeSet<String> = metadata["workspace_members"]
        .as_array()
        .map(|members| {
            members
                .iter()
                .filter_map(|m| m.as_str())
                .map(|m| {
                    let name = m.split('#').next().unwrap_or(m);
                    name.rsplit('/').next().unwrap_or(name).to_string()
                })
                .collect()
        })
        .ok_or_else(|| "cargo metadata: no workspace_members".to_string())?;

    let mut violations: Vec<String> = Vec::new();
    for package in metadata["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?
    {
        let name = package["name"].as_str().unwrap_or_default().to_string();
        if !workspace_members.contains(&name) {
            continue;
        }
        let allowed: Vec<&str> = TABLE
            .iter()
            .find(|(crate_name, _)| *crate_name == name)
            .map(|(_, deps)| deps.to_vec())
            .unwrap_or_default();

        for dep in package["dependencies"].as_array().into_iter().flatten() {
            let dep_name = dep["name"].as_str().unwrap_or_default();
            if !dep_name.starts_with("ufg") {
                continue;
            }
            let dev = dep["kind"].as_str() == Some("dev");
            let build = dep["kind"].as_str() == Some("build");
            if build {
                violations.push(format!(
                    "{name}: build-dependency on {dep_name} is not in the 1.2 table"
                ));
                continue;
            }
            if dev && dep_name == "ufg_testkit" {
                continue;
            }
            if !allowed.contains(&dep_name) {
                violations.push(format!(
                    "{name} may depend on {:?} — {dep_name} is not listed (SPEC.md 1.2)",
                    allowed
                ));
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "lint-deps: {} violation(s):\n{}",
            violations.len(),
            violations
                .iter()
                .map(|v| format!("  - {v}"))
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }
}
