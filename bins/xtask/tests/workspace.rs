//! CORE-01 acceptance test: the workspace shell, toolchain, profiles and
//! pinned dependencies match SPEC.md 1.1–1.4, and `cargo build --workspace`
//! passes. Done when: `cargo build --workspace` passes on both systems.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

const LIBS: &[&str] = &[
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
];
const BINS: &[&str] = &["ufg", "ufg-server", "ufg-master", "ufg-cook", "xtask"];

/// SPEC.md 1.3 — every pinned dependency and its exact version.
const PINNED: &[(&str, &str)] = &[
    ("bevy", "0.20.1"),
    ("avian3d", "0.8.0"),
    ("lightyear", "0.31.0"),
    ("lightyear_netcode", "0.31.0"),
    ("bevy_landmass", "0.13.0"),
    ("bevy_seedling", "0.9.0"),
    ("bevy_hanabi", "0.20.0"),
    ("bevy_rerecast", "0.6.1"),
    ("landmass_rerecast", "0.4.0"),
    ("meshopt", "0.7.0"),
    ("ctt", "0.7.1"),
    ("gltf", "1.4.1"),
    ("exr", "1.74.3"),
    ("rayon", "1.12.0"),
    ("axum", "0.8.9"),
    ("tokio", "1.55.0"),
    ("governor", "0.10.4"),
    ("ureq", "3.6.1"),
    ("serde", "1.0.230"),
    ("ron", "0.12.3"),
    ("postcard", "1.2.0"),
    ("serde_json", "1.0.157"),
    ("blake3", "1.8.9"),
    ("rand", "0.10.5"),
    ("rand_pcg", "0.10.3"),
    ("arrayvec", "0.7.9"),
    ("libm", "0.2.16"),
    ("base64", "0.23.1"),
    ("tracing", "0.1.45"),
    ("tracing-subscriber", "0.3.24"),
    ("image", "0.25.10"),
    ("thiserror", "2.0.24"),
    ("clap", "4.6.10"),
    ("directories", "6.0.0"),
    ("sysinfo", "0.40.5"),
    ("mimalloc", "3.7.3"),
    ("divan", "0.1.21"),
    ("insta", "1.49.0"),
];

#[test]
fn layout_has_every_crate_and_binary() {
    let root = workspace_root();
    for lib in LIBS {
        assert!(root.join("crates").join(lib).join("Cargo.toml").is_file());
        assert!(
            root.join("crates")
                .join(lib)
                .join("src")
                .join("lib.rs")
                .is_file()
        );
    }
    for bin in BINS {
        assert!(root.join("bins").join(bin).join("Cargo.toml").is_file());
        assert!(
            root.join("bins")
                .join(bin)
                .join("src")
                .join("main.rs")
                .is_file()
        );
    }
    for f in [
        "SPEC.md",
        "deny.toml",
        "rust-toolchain.toml",
        ".cargo/config.toml",
    ] {
        assert!(root.join(f).is_file(), "missing {f}");
    }
}

#[test]
fn toolchain_is_1_100_0_with_clippy_and_rustfmt() {
    let text = fs::read_to_string(workspace_root().join("rust-toolchain.toml")).expect("read");
    assert!(
        text.contains("channel = \"1.100.0\""),
        "toolchain channel: {text}"
    );
    assert!(text.contains("clippy"), "components: {text}");
    assert!(text.contains("rustfmt"), "components: {text}");
}

#[test]
fn cargo_config_sets_target_cpu() {
    let text =
        fs::read_to_string(workspace_root().join(".cargo").join("config.toml")).expect("read");
    assert!(text.contains("target-cpu=x86-64-v2"), "target-cpu: {text}");
}

#[test]
fn workspace_pins_and_profiles_match_spec() {
    let text = fs::read_to_string(workspace_root().join("Cargo.toml")).expect("read");
    assert!(text.contains("members = [\"crates/*\", \"bins/*\"]"));
    assert!(
        text.contains("bevy = { version = \"=0.20.1\", default-features = false"),
        "bevy pin: {text}"
    );
    // 1.4 — profiles, ignoring comments
    let code: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(code.contains("opt-level = 1"), "dev opt-level");
    assert!(code.contains("debug = \"line-tables-only\""), "dev debug");
    assert!(
        code.contains("[profile.dev.package.\"*\"]"),
        "dev deps opt-level"
    );
    assert!(code.contains("lto = \"fat\""), "release lto");
    assert!(code.contains("codegen-units = 1"), "release codegen-units");
    assert!(code.contains("panic = \"abort\""), "release panic");
    assert!(code.contains("strip = \"symbols\""), "release strip");
    assert!(code.contains("[profile.profiling]"), "profiling profile");
    assert!(
        code.contains("inherits = \"release\""),
        "profiling inherits"
    );
    assert!(code.contains("strip = \"none\""), "profiling strip");
}

#[test]
fn lockfile_pins_every_dependency_to_the_spec_version() {
    let lock_path = workspace_root().join("Cargo.lock");
    assert!(lock_path.is_file(), "Cargo.lock is committed (SPEC.md 1.3)");
    // Cargo.lock is TOML; parse [[package]] blocks with a minimal scanner.
    let lock = fs::read_to_string(lock_path).expect("read");
    let mut packages: Vec<(String, String)> = Vec::new();
    let mut name: Option<String> = None;
    for block in lock.split("[[package]]") {
        let mut version: Option<String> = None;
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("name = ") {
                name = Some(v.trim_matches('"').to_string());
            } else if let Some(v) = line.strip_prefix("version = ") {
                version = Some(v.trim_matches('"').to_string());
            }
        }
        if let (Some(n), Some(v)) = (name.take(), version) {
            packages.push((n, v));
        }
    }
    for (name, version) in PINNED {
        let found = packages.iter().any(|(n, v)| n == name && v == version);
        assert!(found, "{name} is not locked to ={version}");
    }
    // SPEC.md 1.3 — bevy_audio must not appear in the dependency tree.
    // (Cargo.lock may list it as an unactivated optional dep; cargo tree shows
    // only the activated graph.)
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let tree = std::process::Command::new(cargo)
        .args(["tree", "--workspace"])
        .current_dir(workspace_root())
        .output()
        .expect("run cargo tree");
    assert!(tree.status.success(), "cargo tree --workspace failed");
    let tree = String::from_utf8_lossy(&tree.stdout);
    assert!(
        !tree.contains("bevy_audio"),
        "bevy_audio must not appear in the dependency tree"
    );
}

#[test]
fn workspace_build_passes() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo)
        .args(["build", "--workspace"])
        .current_dir(workspace_root())
        .status()
        .expect("run cargo build --workspace");
    assert!(status.success(), "cargo build --workspace failed");
}

/// SPEC.md 1.3 — every dependency appears in the manifests of exactly the
/// crates listed in its "Used by" column, at the pinned version.
#[test]
fn used_by_column_matches_crate_manifests() {
    let root = workspace_root();
    let spec = fs::read_to_string(root.join("docs").join("spec").join("01-architecture.md"))
        .expect("read spec");
    let ws_deps = dependency_lines(
        &fs::read_to_string(root.join("Cargo.toml")).expect("read"),
        "workspace.dependencies",
    );

    let mut in_table = false;
    let mut checked = 0;
    for line in spec.lines() {
        if line.starts_with("## 1.3") {
            in_table = true;
            continue;
        }
        if line.starts_with("## 1.4") {
            break;
        }
        if !in_table || !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim().trim_matches('|').split('|').collect();
        if cells.len() < 4 || cells[0].trim() == "Crate" || cells[0].trim().starts_with("---") {
            continue;
        }
        let names: Vec<&str> = cells[0]
            .trim()
            .split('/')
            .map(|s| s.split(" (").next().unwrap().trim())
            .collect();
        let versions: Vec<&str> = cells[1].trim().split('/').map(|s| s.trim()).collect();
        for (i, name) in names.iter().enumerate() {
            let version = versions.get(i).copied().unwrap_or("");
            for user in cells[3].trim().split(',') {
                for member in users_of(user.trim()) {
                    let dir = if BINS.contains(&member) {
                        "bins"
                    } else {
                        "crates"
                    };
                    let manifest_path = root.join(dir).join(member).join("Cargo.toml");
                    let text = fs::read_to_string(&manifest_path)
                        .unwrap_or_else(|_| panic!("{member} manifest missing"));
                    let deps = dependency_lines(&text, "dependencies");
                    let dev_deps = dependency_lines(&text, "dev-dependencies");
                    let dep_line = deps
                        .get(*name)
                        .or_else(|| dev_deps.get(*name))
                        .unwrap_or_else(|| panic!("{name} (used by {member}) is missing"));
                    let resolved =
                        match version_of(dep_line) {
                            Some(v) => v,
                            None => version_of(ws_deps.get(*name).unwrap_or_else(|| {
                                panic!("{name} not in [workspace.dependencies]")
                            }))
                            .unwrap_or_default(),
                        };
                    assert_eq!(
                        resolved,
                        format!("={version}"),
                        "{name} in {member} is not ={version}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(
        checked > 100,
        "only {checked} used-by checks ran — table parse broke"
    );
}

/// Minimal TOML scanner: lines of `[section]` blocks keyed by `key`.
fn dependency_lines(text: &str, section: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let mut current = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            current = t.trim_matches(|c| c == '[' || c == ']').to_string();
        } else if current == section
            && let Some((k, v)) = t.split_once('=')
        {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// The `"=x.y.z"` version from a dependency line, if written locally.
fn version_of(dep_line: &str) -> Option<String> {
    let v = dep_line.split_once("version = ")?.1;
    let start = v.find('"')?;
    let end = v[start + 1..].find('"')? + start + 1;
    Some(v[start + 1..end].to_string())
}

/// Maps an "Used by" cell token to the crates it names (SPEC.md 1.2/1.3).
fn users_of(token: &str) -> Vec<&'static str> {
    match token {
        "all" => {
            let mut v: Vec<&'static str> = LIBS.to_vec();
            v.extend_from_slice(BINS);
            v
        }
        "client crates" => vec!["ufg", "ufg_render", "ufg_anim", "ufg_audio", "ufg_ui"],
        "shared crates" => vec!["ufg_map", "ufg_sim", "ufg_modes", "ufg_ai", "ufg_net"],
        "server" => vec!["ufg_server"],
        "client" => vec!["ufg"],
        "client bench" => vec!["ufg"],
        "binaries" => BINS.to_vec(),
        "dev-dependencies" => vec!["ufg_testkit"],
        "xtask" => vec!["xtask"],
        "core" => vec!["ufg_core"],
        "cook" => vec!["ufg-cook"],
        "net" => vec!["ufg_net"],
        "ai" => vec!["ufg_ai"],
        "audio" => vec!["ufg_audio"],
        "render" => vec!["ufg_render"],
        "master" => vec!["ufg-master"],
        "sim" => vec!["ufg_sim"],
        "map" => vec!["ufg_map"],
        "anim" => vec!["ufg_anim"],
        other => panic!("unknown Used-by token: {other}"),
    }
}
