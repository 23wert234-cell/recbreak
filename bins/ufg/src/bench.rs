//! SPEC.md 15.2 — `ufg bench <scene>`: run one benchmark scene, measure
//! it, write the JSON report.
//!
//! Only `bench_short` exists: `depot`, camera turning in D05. The other
//! scenes need bots, bombs and zombies (M2 and M3), so they answer
//! "not available yet" like the console commands of 13.7.
#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use bevy::app::{App, AppExit, First, FixedUpdate, Last, PreUpdate, Update};
use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::Render;
use bevy::render::RenderApp;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::PipelineCache;
use bevy::render::renderer::RenderAdapterInfo;
use serde_json::{Map, Value, json};
use sysinfo::{
    Gpus, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System,
};
use ufg_render::RenderScale;
use ufg_sim::plugin::{ActiveInput, MatchSim, aim_set, input_set};

/// The benchmark scenes of 15.2: name, map, length, skipped first seconds.
pub const BENCH_SCENES: &[(&str, &str, f64, f64)] = &[
    ("bench_short", "depot", 3.0, 0.5),
    ("bench_depot", "depot", 60.0, 5.0),
    ("bench_tower", "tower", 60.0, 5.0),
    ("bench_ward", "ward", 60.0, 5.0),
    ("bench_server", "depot", 60.0, 5.0),
];

/// The camera turns at this speed during `bench_short` (15.2: "camera
/// turning in D05"). No speed is given in the spec; 90 degrees per second
/// is a comfortable turn rate.
pub const BENCH_TURN_DEG_PER_S: f32 = 90.0;

/// The unit of `look_dx` (3.2): 0.005 degrees.
const UNIT_DEG: f32 = 0.005;
/// The tick length in seconds (1.6: 64 Hz).
const TICK_S: f32 = 1.0 / 64.0;

/// The options of one benchmark run (15.2 command line).
#[derive(Debug, Clone)]
pub struct BenchOptions {
    pub scene: String,
    pub level: String,
    pub output: [u32; 2],
    pub json: std::path::PathBuf,
}

impl Default for BenchOptions {
    fn default() -> Self {
        BenchOptions {
            scene: "bench_short".to_owned(),
            level: "medium".to_owned(),
            output: [1280, 720],
            json: std::path::PathBuf::from("bench.json"),
        }
    }
}

/// Why a benchmark did not run.
#[derive(thiserror::Error, Debug)]
pub enum BenchError {
    #[error("scene `{0}` is not available yet")]
    NotAvailable(String),
    #[error("unknown scene `{0}`")]
    UnknownScene(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sysinfo(#[from] sysinfo::Error),
}

/// The number of pipelines at the end of the run, shared between the
/// main world and the render world (15.2: pipelines after `Boot`).
#[derive(Resource, Clone)]
pub struct PipelineCount(pub Arc<AtomicUsize>);

/// The measured state of one benchmark run.
#[derive(Resource)]
pub struct Bench {
    opts: BenchOptions,
    start: Instant,
    /// The `Instant` of the span that is still open, if any.
    open_start: Option<Instant>,
    last: Option<Instant>,
    /// The frame times in ms that are counted (after the skip).
    frames: Vec<f64>,
    /// `(label, start, end)` of one measurement span each.
    marks: Vec<(&'static str, Instant, Instant)>,
    mem_peak: u64,
    gpu_peak: Option<u64>,
    sys: System,
    frame: u32,
    /// Whether a render app exists, so pipeline counts are measurable.
    render_app: bool,
    done: bool,
}

/// Install the benchmark (15.2). The sandbox must already be installed:
/// `bench_short` runs on `depot` with the simulation of 1.14.
pub fn install_bench(app: &mut App, opts: BenchOptions) -> Result<(), BenchError> {
    let scene = BENCH_SCENES
        .iter()
        .find(|(name, _, _, _)| *name == opts.scene)
        .ok_or_else(|| BenchError::UnknownScene(opts.scene.clone()))?;
    // Only `bench_short` has its content today: the depot, the camera
    // turning in D05. Bots, bombs and zombies arrive with M2 and M3.
    if scene.0 != "bench_short" {
        return Err(BenchError::NotAvailable(opts.scene));
    }

    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::nothing().with_ram())
            .with_processes(ProcessRefreshKind::nothing().with_memory()),
    )?;
    let render_app = app.get_sub_app(RenderApp).is_some();
    let pipelines = PipelineCount(Arc::new(AtomicUsize::new(0)));

    app.init_resource::<RenderScale>();
    app.init_resource::<DiagnosticsStore>();
    app.add_plugins(RenderDiagnosticsPlugin);
    app.insert_resource(pipelines.clone());
    if let Some(sub_app) = app.get_sub_app_mut(RenderApp) {
        sub_app.insert_resource(pipelines);
        sub_app.add_systems(Render, count_pipelines);
    }

    app.insert_resource(Bench {
        opts,
        start: Instant::now(),
        open_start: None,
        last: None,
        frames: Vec::new(),
        marks: Vec::new(),
        mem_peak: 0,
        gpu_peak: None,
        sys,
        frame: 0,
        render_app,
        done: false,
    })
    .add_systems(
        Update,
        (bench_place, bench_frame_time, bench_memory, bench_finish),
    )
    .add_systems(
        First,
        (bench_first_begin.before(bench_first_end), bench_first_end),
    )
    .add_systems(
        PreUpdate,
        (
            bench_preupdate_begin.before(bench_preupdate_end),
            bench_preupdate_end,
        ),
    )
    .add_systems(
        Update,
        (
            bench_update_begin.before(bench_update_end),
            bench_update_end,
        ),
    )
    .add_systems(
        Last,
        (bench_last_begin.before(bench_last_end), bench_last_end),
    )
    .add_systems(
        FixedUpdate,
        (
            bench_sim_begin.before(input_set),
            bench_turn.after(input_set).before(aim_set),
            bench_sim_end.after(aim_set),
        ),
    );
    Ok(())
}

/// The number of pipelines at the end of the run (15.2). Runs in the
/// render world, where the `PipelineCache` lives.
fn count_pipelines(cache: Res<PipelineCache>, count: Res<PipelineCount>) {
    count.0.store(cache.pipelines().count(), Ordering::Relaxed);
}

/// 15.2 `bench_short`: the camera turns in D05. Put the player in the
/// centre of room D05 once, before the first tick.
fn bench_place(mut sim: ResMut<MatchSim>, mut once: Local<bool>) {
    if *once {
        return;
    }
    *once = true;
    if let Some(room) = sim.map.rooms.iter().find(|room| room.id == "D05") {
        let cx = (room.min[0] + room.max[0]) * 0.5;
        let cz = (room.min[2] + room.max[2]) * 0.5;
        sim.player.pos = [cx, room.min[1], cz];
    }
}

/// Frame time in ms: one entry per `Update` frame, the first `skip`
/// seconds are not counted (15.2).
fn bench_frame_time(mut bench: ResMut<Bench>) {
    let now = Instant::now();
    let elapsed = now.duration_since(bench.start).as_secs_f64();
    let skip = BENCH_SCENES
        .iter()
        .find(|(name, _, _, _)| *name == bench.opts.scene)
        .map_or(0.0, |(_, _, _, skip)| *skip);
    if let Some(last) = bench.last
        && elapsed >= skip
    {
        bench.frames.push(last.elapsed().as_secs_f64() * 1000.0);
    }
    bench.last = Some(now);
    bench.frame += 1;
}

/// Peak memory: the process every frame, the GPUs every 30 frames
/// (15.2: peak memory, process and GPU).
fn bench_memory(mut bench: ResMut<Bench>) {
    let pid = sysinfo::Pid::from_u32(std::process::id());
    bench.sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing().with_memory(),
    );
    if let Some(process) = bench.sys.process(pid) {
        bench.mem_peak = bench.mem_peak.max(process.memory());
    }
    if bench.frame.is_multiple_of(30)
        && let Ok(gpus) = Gpus::new()
    {
        let used: u64 = gpus.iter().filter_map(|gpu| gpu.used_memory()).sum();
        let any = gpus.iter().any(|gpu| gpu.used_memory().is_some());
        if any {
            bench.gpu_peak = Some(bench.gpu_peak.map_or(used, |peak| peak.max(used)));
        }
    }
}

/// 15.2 `bench_short`: the camera turns. Write a constant `look_dx`
/// after the Input set and before the Aim set, so the turn is exact.
fn bench_turn(mut active: ResMut<ActiveInput>) {
    let per_tick = BENCH_TURN_DEG_PER_S * TICK_S / UNIT_DEG;
    active.0.look_dx = per_tick.round() as i16;
}

/// One measurement span per schedule and `SimSet` (15.2: CPU time per
/// schedule and `SimSet`). The begin sets the open `Instant`, the end
/// closes the span.
fn bench_first_begin(mut bench: ResMut<Bench>) {
    bench.open_start = Some(Instant::now());
}
fn bench_first_end(mut bench: ResMut<Bench>) {
    let start = bench.open_start.take().unwrap_or(bench.start);
    bench.marks.push(("First", start, Instant::now()));
}
fn bench_preupdate_begin(mut bench: ResMut<Bench>) {
    bench.open_start = Some(Instant::now());
}
fn bench_preupdate_end(mut bench: ResMut<Bench>) {
    let start = bench.open_start.take().unwrap_or(bench.start);
    bench.marks.push(("PreUpdate", start, Instant::now()));
}
fn bench_update_begin(mut bench: ResMut<Bench>) {
    bench.open_start = Some(Instant::now());
}
fn bench_update_end(mut bench: ResMut<Bench>) {
    let start = bench.open_start.take().unwrap_or(bench.start);
    bench.marks.push(("Update", start, Instant::now()));
}
fn bench_last_begin(mut bench: ResMut<Bench>) {
    bench.open_start = Some(Instant::now());
}
fn bench_last_end(mut bench: ResMut<Bench>) {
    let start = bench.open_start.take().unwrap_or(bench.start);
    bench.marks.push(("Last", start, Instant::now()));
}
fn bench_sim_begin(mut bench: ResMut<Bench>) {
    bench.open_start = Some(Instant::now());
}
fn bench_sim_end(mut bench: ResMut<Bench>) {
    let start = bench.open_start.take().unwrap_or(bench.start);
    bench.marks.push(("SimSet", start, Instant::now()));
}

/// The end of the benchmark: write the JSON (15.2) and exit.
fn bench_finish(
    mut bench: ResMut<Bench>,
    store: Res<DiagnosticsStore>,
    gpu: Option<Res<RenderAdapterInfo>>,
    scale: Res<RenderScale>,
    pipelines: Res<PipelineCount>,
    mut exit: MessageWriter<AppExit>,
) {
    if bench.done || bench.start.elapsed().as_secs_f64() < bench_length(&bench.opts.scene) {
        return;
    }
    bench.done = true;
    let report = build_report(
        &bench,
        &store,
        gpu.as_deref(),
        scale.0,
        pipelines.0.load(Ordering::Relaxed),
    );
    let written = std::fs::File::create(&bench.opts.json).and_then(|file| {
        serde_json::to_writer_pretty(file, &report).map_err(std::io::Error::other)
    });
    match written {
        Ok(()) => info!("bench written to {}", bench.opts.json.display()),
        Err(e) => error!("bench json: {e}"),
    }
    exit.write(AppExit::Success);
}

fn bench_length(scene: &str) -> f64 {
    BENCH_SCENES
        .iter()
        .find(|(name, _, _, _)| *name == scene)
        .map_or(0.0, |(_, _, len, _)| *len)
}

/// The report of 15.2: exactly the fields of the spec, `null` where a
/// value cannot be measured.
fn build_report(
    bench: &Bench,
    store: &DiagnosticsStore,
    gpu: Option<&RenderAdapterInfo>,
    render_scale: f32,
    pipelines: usize,
) -> Value {
    let counted = BENCH_SCENES
        .iter()
        .find(|(name, _, _, _)| *name == bench.opts.scene)
        .map_or(0.0, |(_, _, len, skip)| len - skip);

    let frame = frame_stats(&bench.frames);
    let gpu_ms = gpu_time(store);
    let cpu_ms = cpu_time(&bench.marks);

    let mut machine = Map::new();
    machine.insert(
        "gpu".to_owned(),
        gpu.map_or(Value::Null, |a| Value::String(a.name.clone())),
    );
    machine.insert(
        "driver".to_owned(),
        gpu.map_or(Value::Null, |a| Value::String(a.driver.clone())),
    );
    machine.insert(
        "backend".to_owned(),
        gpu.map_or(Value::Null, |a| Value::String(format!("{:?}", a.backend))),
    );
    let brand: String = bench
        .sys
        .cpus()
        .first()
        .map(|cpu| cpu.brand().to_owned())
        .unwrap_or_default();
    machine.insert(
        "cpu".to_owned(),
        if brand.is_empty() {
            Value::Null
        } else {
            Value::String(brand)
        },
    );
    machine.insert(
        "ram_mb".to_owned(),
        Value::from(bench.sys.total_memory() / 1_048_576),
    );
    machine.insert(
        "os".to_owned(),
        Value::String(std::env::consts::OS.to_owned()),
    );

    let mut memory = Map::new();
    memory.insert(
        "process_peak".to_owned(),
        Value::from(bench.mem_peak / 1_048_576),
    );
    memory.insert(
        "gpu_peak".to_owned(),
        bench
            .gpu_peak
            .map_or(Value::Null, |peak| Value::from(peak / 1_048_576)),
    );

    json!({
        "schema": 1,
        "scene": bench.opts.scene,
        "level": bench.opts.level,
        "output": bench.opts.output,
        "render_scale": render_scale as f64,
        "seconds": counted,
        "frames": bench.frames.len() as u64,
        "frame_ms": frame,
        "gpu_ms": gpu_ms,
        "cpu_ms": cpu_ms,
        "memory_mb": memory,
        // bevy 0.20 has no draw call or triangle counters.
        "draw_calls": Value::Null,
        "triangles": Value::Null,
        "pipelines_after_boot": if bench.render_app {
            Value::from(pipelines as u64)
        } else {
            Value::Null
        },
        "machine": machine,
        "version": env!("CARGO_PKG_VERSION"),
        "commit": commit(),
    })
}

/// Mean, 95 %, 99 % and maximum of the counted frames. `p95` and `p99`
/// are the nearest-rank percentiles (15.2).
fn frame_stats(frames: &[f64]) -> Value {
    if frames.is_empty() {
        return json!({"mean": 0.0, "p95": 0.0, "p99": 0.0, "max": 0.0});
    }
    let mut sorted = frames.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let rank = |p: f64| sorted[((p / 100.0) * n as f64).ceil() as usize - 1];
    json!({
        "mean": frames.iter().sum::<f64>() / n as f64,
        "p95": rank(95.0),
        "p99": rank(99.0),
        "max": sorted[n - 1],
    })
}

/// GPU time per pass from `RenderDiagnosticsPlugin` (15.2): every
/// `elapsed_gpu` diagnostic, keyed by its pass path.
fn gpu_time(store: &DiagnosticsStore) -> Value {
    let mut passes: Vec<(String, f64)> = Vec::new();
    for diagnostic in store.iter() {
        let path = diagnostic.path();
        let components: Vec<&str> = path.components().collect();
        if diagnostic.suffix.as_ref() != "ms" || components.last() != Some(&"elapsed_gpu") {
            continue;
        }
        // ["render", pass..., "elapsed_gpu"] → the pass name.
        let name = if components.len() > 2 {
            components[1..components.len() - 1].join("/")
        } else {
            components.join("/")
        };
        passes.push((name, diagnostic.average().unwrap_or(0.0)));
    }
    if passes.is_empty() {
        return Value::Null;
    }
    let map: Map<String, Value> = passes
        .into_iter()
        .map(|(name, ms)| (name, Value::from(ms)))
        .collect();
    Value::Object(map)
}

/// CPU time per schedule and `SimSet` (15.2): the mean of the measured
/// spans, keyed by label.
fn cpu_time(marks: &[(&'static str, Instant, Instant)]) -> Value {
    use std::collections::BTreeMap;
    let mut sums: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    for (label, start, end) in marks {
        let ms = end.saturating_duration_since(*start).as_secs_f64() * 1000.0;
        sums.entry((*label).to_owned())
            .and_modify(|(total, count)| {
                *total += ms;
                *count += 1;
            })
            .or_insert((ms, 1));
    }
    let map: Map<String, Value> = sums
        .into_iter()
        .map(|(label, (total, count))| (label, Value::from(total / f64::from(count))))
        .collect();
    Value::Object(map)
}

/// The commit of this run (15.2): `git rev-parse --short HEAD`, empty
/// when git is not available.
fn commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}
