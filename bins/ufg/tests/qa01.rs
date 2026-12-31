//! QA-01 (SPEC.md 15.2): `ufg bench <scene>` runs `bench_short` and
//! writes a JSON file with exactly the fields of the spec, unmeasurable
//! values `null`.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use bevy::app::App;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::gltf::Gltf;
use ufg_testkit::headless::{build_headless_app, run_fixed_updates};

fn spec_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/15-quality.md")
}

fn cooked_dir() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cooked");
    assert!(
        dir.join("maps/depot/map.bin").is_file(),
        "run `cargo run -p ufg-cook -- map --id depot` first"
    );
    dir
}

fn headless_with_assets() -> App {
    let mut app = build_headless_app();
    app.add_plugins(AssetPlugin::default());
    app.init_resource::<bevy::asset::Assets<bevy::image::Image>>();
    app.init_asset::<Gltf>();
    ufg::install_shell(&mut app);
    // Only the resources `sync_view` needs; the full RenderPlugin wants a
    // renderer and asset server this headless app does not have.
    app.init_resource::<ufg_render::ViewPlayer>();
    app
}

/// The scene table of 15.2: name, map, length in seconds.
fn spec_table() -> Vec<(String, String, f64)> {
    let spec = std::fs::read_to_string(spec_path()).expect("read spec");
    let section = spec.split("## 15.2").nth(1).expect("15.2 section");
    let section = section.split("\n## ").next().expect("section end");
    let mut rows = Vec::new();
    for line in section.lines() {
        if !line.starts_with("| `bench_") {
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(|c| c.trim()).collect();
        let name = cells[1].trim_matches('`').to_owned();
        let map = cells[2]
            .split('`')
            .nth(1)
            .expect("backticked map")
            .to_owned();
        let len: f64 = cells[3]
            .trim_end_matches('s')
            .trim()
            .parse()
            .expect("length");
        rows.push((name, map, len));
    }
    rows
}

/// The skip seconds of 15.2: the prose "The first 5 s are not counted
/// (`bench_short`: the first 0.5 s)".
fn spec_skips(section: &str) -> (f64, f64) {
    let line = section
        .lines()
        .find(|l| l.contains("first 5 s are not counted"))
        .expect("skip sentence");
    let default: f64 = line
        .split("first ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .expect("default skip");
    let short: f64 = line
        .split("the first ")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .expect("bench_short skip");
    (default, short)
}

/// The top-level keys of the JSON example of 15.2.
fn spec_json_keys(section: &str) -> Vec<String> {
    let block = section.split("```json").nth(1).expect("json block");
    let block = block.split("```").next().expect("json end");
    let bytes = block.as_bytes();
    let mut keys = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && bytes[j] != b'"' {
                    j += 1;
                }
                let mut k = j + 1;
                while k < bytes.len() && (bytes[k] as char).is_whitespace() {
                    k += 1;
                }
                if depth == 1 && k < bytes.len() && bytes[k] == b':' {
                    keys.push(block[start..j].to_owned());
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    keys
}

/// Every value of the scene table and the skips matches the spec.
#[test]
fn spec_values_match_code() {
    let spec = std::fs::read_to_string(spec_path()).expect("read spec");
    let section = spec.split("## 15.2").nth(1).expect("15.2 section");
    let section = section.split("\n## ").next().expect("section end");
    let table = spec_table();
    let (default_skip, short_skip) = spec_skips(section);

    assert_eq!(table.len(), ufg::bench::BENCH_SCENES.len());
    for (name, map, len) in &table {
        let row = ufg::bench::BENCH_SCENES
            .iter()
            .find(|(n, _, _, _)| n == name)
            .unwrap_or_else(|| panic!("scene {name} missing from code"));
        assert_eq!(&row.1, map, "map of {name}");
        assert_eq!(row.2, *len, "length of {name}");
        let skip = if name == "bench_short" {
            short_skip
        } else {
            default_skip
        };
        assert_eq!(row.3, skip, "skip of {name}");
    }
}

/// The report has exactly the top-level fields of the 15.2 example.
#[test]
fn report_has_exactly_the_spec_fields() {
    let spec = std::fs::read_to_string(spec_path()).expect("read spec");
    let section = spec.split("## 15.2").nth(1).expect("15.2 section");
    let section = section.split("\n## ").next().expect("section end");
    let expected = spec_json_keys(section);

    let mut app = headless_with_assets();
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
    let json = std::env::temp_dir().join("qa01-report.json");
    let _ = std::fs::remove_file(&json);
    ufg::bench::install_bench(
        &mut app,
        ufg::bench::BenchOptions {
            scene: "bench_short".to_owned(),
            level: "M".to_owned(),
            output: [1280, 720],
            json: json.clone(),
        },
    )
    .expect("install bench");
    app.finish();

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) && !json.is_file() {
        app.update();
        run_fixed_updates(&mut app, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    app.update();
    assert!(json.is_file(), "bench_short must write its JSON");

    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json).expect("read report")).expect("json");
    let got = report.as_object().expect("object").keys();
    let mut expected: Vec<String> = expected;
    expected.sort();
    let mut got: Vec<String> = got.cloned().collect();
    got.sort();
    assert_eq!(
        got, expected,
        "top-level fields must be exactly the spec fields"
    );

    assert_eq!(report["schema"], serde_json::json!(1));
    assert_eq!(report["scene"], serde_json::json!("bench_short"));
    assert_eq!(report["level"], serde_json::json!("M"));
    assert_eq!(report["output"], serde_json::json!([1280, 720]));
    assert_eq!(report["seconds"], serde_json::json!(2.5));
    assert!(report["frames"].as_u64().expect("frames") > 0);
    // Headless: no renderer, so GPU time, draw calls, triangles and
    // pipeline count are null (15.2: unmeasurable = null).
    assert!(report["gpu_ms"].is_null());
    assert!(report["draw_calls"].is_null());
    assert!(report["triangles"].is_null());
    assert!(report["pipelines_after_boot"].is_null());
    // CPU time per schedule and SimSet (15.2).
    let cpu = report["cpu_ms"].as_object().expect("cpu_ms");
    for key in ["First", "PreUpdate", "Update", "Last", "SimSet"] {
        assert!(cpu.contains_key(key), "cpu_ms must contain {key}");
    }
}

/// Scenes without their content answer "not available yet" (13.7 style),
/// unknown scenes are named.
#[test]
fn other_scenes_answer_not_available() {
    for name in ["bench_depot", "bench_tower", "bench_ward", "bench_server"] {
        let err = ufg::bench::install_bench(
            &mut App::new(),
            ufg::bench::BenchOptions {
                scene: name.to_owned(),
                ..Default::default()
            },
        )
        .expect_err(name);
        assert!(
            err.to_string().contains("not available yet"),
            "{name}: {err}"
        );
    }
    let err = ufg::bench::install_bench(
        &mut App::new(),
        ufg::bench::BenchOptions {
            scene: "nope".to_owned(),
            ..Default::default()
        },
    )
    .expect_err("unknown");
    assert!(err.to_string().contains("unknown scene"), "{err}");
}
