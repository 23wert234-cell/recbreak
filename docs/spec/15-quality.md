# 15 — Quality and performance

Crates: all, `xtask`. Tasks: `QA-*`.

## 15.1 Automated tests

| Group | Where | What it checks |
|---|---|---|
| Unit | Each crate | Pure functions against the values in this specification |
| Data | `ufg_core` | Every data file parses; ranges, references and unique IDs are valid |
| Movement | `ufg_sim`, map `testbox` | Speeds ±1 %, slopes, steps, vault heights, no clipping after 10 000 random inputs |
| Aim | `ufg_sim` | Barrel direction is unchanged by view follow; limits hold for random input |
| Ballistics | `ufg_sim` | Drop and speed at 25, 50, 100 m within 1 % of the formula; penetration of every surface at 100 mm |
| Shots to kill | `ufg_sim` | Table in 5.5 |
| Determinism | `ufg_sim` | 5 000 ticks of recorded input give the same state hash on Windows and Linux |
| Prediction | `ufg_net`, headless | Client and server for 60 s per network profile: rollbacks per minute at most 2 (`lan`, `good`), 10 (`average`), 40 (`bad`) |
| Lag compensation | `ufg_net` | A shot at an enemy moving sideways at 5 m/s, aimed at the drawn position, hits in at least 95 % of 200 tries with `average` |
| Bots | `ufg_ai` | Hit rates in 9.8; 100 random paths per map finish without being stuck |
| Modes | `ufg_modes` | Full match per mode with bots only at 20× speed ends with a valid result |
| Allocation | `ufg_server` | No heap allocation in `SimSet` systems during ticks 1000 to 2000. The counting allocator lives in `ufg_testkit`, the only crate that may use `unsafe` |
| Schedule order | `ufg_server` | Same state hash with 8 different `shuffle_seed` values |
| Images | `ufg_render` with Mesa lavapipe | 12 fixed views per level, mean difference to the stored image below 2 % |
| Lens | `ufg_render` | Values table in 6.3; world → window → world round trip below 0.5 px |

| Image tests | Decision |
|---|---|
| Stored images | `crates/ufg_render/tests/images/<level>_<view>.png`, 640 × 360, stored in Git without LFS (`.gitattributes` rule in the same pull request) |
| Difference | Mean over all pixels and channels of `abs(a − b) / 255` |
| Grain, dust and time | Fixed seed, time 0 |
| New image | `UFG_UPDATE_IMAGES=1 cargo nextest run -p ufg_render`. The pull request shows the new images and has the label `needs-human` |

Runner: `cargo nextest`. Snapshot tests: `insta`. Micro-benchmarks: `divan`.

## 15.2 Performance benchmark

`ufg bench <scene> [--level <name>] [--output 1280x720] --json <file>`

| Scene | Content | Length |
|---|---|---|
| `bench_short` | `depot`, camera turning in D05, 4 animated characters | 3 s |
| `bench_depot` | TDM on `depot`, 9 bots, fixed seed, camera of slot 0 played by a bot | 60 s |
| `bench_tower` | Bomb on `tower`, 9 bots, smoke and frag every 10 s | 60 s |
| `bench_ward` | Zombies on `ward`, round 12, 4 bots, 24 enemies alive | 60 s |
| `bench_server` | No window, 16 bots, `depot` | 60 s |

The benchmark runs without vertical sync and frame limit, with the dynamic resolution setting of the level. The first 5 s are not counted (`bench_short`: the first 0.5 s). Output per scene:

- Frame time: mean, 95 %, 99 %, maximum
- GPU time per pass from `RenderDiagnosticsPlugin`
- CPU time per schedule and `SimSet`
- Peak memory (process, GPU), draw calls, triangles
- Number of pipelines created after `Boot`
- Machine data: GPU, driver, CPU, RAM

The JSON file has exactly these fields. A value that cannot be measured is `null`.

```json
{
  "schema": 1, "scene": "bench_short", "level": "M", "output": [1280, 720], "render_scale": 1.0, "seconds": 2.5, "frames": 150,
  "frame_ms": { "mean": 0.0, "p95": 0.0, "p99": 0.0, "max": 0.0 },
  "gpu_ms": { "<pass name>": 0.0 },
  "cpu_ms": { "<schedule or SimSet>": 0.0 },
  "memory_mb": { "process_peak": 0, "gpu_peak": null },
  "draw_calls": 0, "triangles": 0, "pipelines_after_boot": 0,
  "machine": { "gpu": "", "driver": "", "backend": "", "cpu": "", "ram_mb": 0, "os": "" },
  "version": "", "commit": ""
}
```

`p95` and `p99` are the nearest-rank percentiles of all counted frames.

| Check | Limit |
|---|---|
| 99 % frame time | Frame budget of the level (0.3) on its reference machine |
| Longest frame | 3 × frame budget |
| Pipelines created after `Boot` | 0 |
| Memory | 6.2 and 0.3 |
| Regression against the previous release | 5 % in any mean value |

Results of every release are committed to `bench/results/<version>/<machine>.json`.

## 15.3 Input delay

From mouse movement to the finished frame, measured by the client from the event time stamp to the present call: at most 1.5 frames plus the display's vertical sync wait at levels M to U, 2.5 frames at VL and L.

## 15.4 Continuous integration

GitHub Actions, on every pull request and on `main`.

| Job | System | Steps |
|---|---|---|
| `lint` | ubuntu-24.04 | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `xtask lint-deps`, `xtask lint-assets`, `cargo deny check` |
| `test-linux` | ubuntu-24.04 | Install `pkg-config libasound2-dev libudev-dev libwayland-dev mesa-vulkan-drivers`; `xtask placeholders`; cook all maps; `cargo nextest run --workspace`; then the real game: `xvfb-run -a -s "-screen 0 1280x720x24" target/debug/ufg --smoke-test 10` must exit with code 0 |
| `test-windows` | windows-2025 | `xtask placeholders`; `cargo nextest run --workspace` without image tests |
| `server-size` | ubuntu-24.04 | `cargo tree -p ufg-server` check (1.2) |
| `bench-server` | ubuntu-24.04 | `bench_server`; fails above 2 × the limit in 3.9 |

- CI does not download Git LFS files. Tests run on placeholders.
- Bug #50, bug #58: the exit code of `ufg` does not prove the game shows anything. `test-linux` also takes a picture of the running game with `import -window root` and runs `xtask check-picture <file.png>`, which fails when more than 3 % of the pixels are empty (all three channels 16 or less: the clear colour `#0B0D0C` and the tone-mapped background `#030404` both count) or when fewer than 3 % of the pixels differ by more than 16 in one channel from the most common colour. The job runs this for `depot`, `testbox`, `tower`, `ward` and `range` (`ufg --sandbox <map> --smoke-test 20`) and uploads all the pictures as an artifact.
- The workflow `playtest` runs on every push to `main` and by hand. It builds the development profile (the console exists only there), cooks all five maps and uploads two artifacts for testers: `recbreak-windows` (`ufg.exe`, `cooked/`, `start-<map>.bat`) and `recbreak-linux` (a `.tar.gz` with `ufg`, `cooked/`, `start-<map>.sh`). It unpacks the Linux archive outside the repository and starts it with `--smoke-test 10`.
- A CI job runs only the commands that exist. The task that creates a command also adds it to CI: `xtask lint-deps` in CORE-03, `xtask placeholders` in ASSET-01, `xtask lint-assets` in ASSET-03, the `bench-server` job in QA-02.
- `cargo deny` allows the licences MIT, MIT-0, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, MPL-2.0, OFL-1.1, BSL-1.0, CDLA-Permissive-2.0. Any other licence needs a new row here.
- `main` is protected: all jobs must pass.

## 15.5 Release

1. Tag `v<major>.<minor>.<patch>`.
2. The workflow `release` downloads Git LFS files, runs `ufg-cook all --quality final` on a self-hosted runner labelled `cook`, and builds with profile `release`: Linux inside the container `ubuntu:22.04`, Windows on `windows-2025`.
3. Archives: `ufg-<version>-linux-x86_64.tar.zst`, `ufg-<version>-windows-x86_64.zip`, `ufg-server-<version>-linux-x86_64.tar.zst`, plus `SHA256SUMS`. `CREDITS` is generated from `CREDITS.ron` and `cargo about`.
4. The benchmark runs on the reference machines before the draft release is published.

| Size limit | Value |
|---|---|
| Client archive | 2.0 GB |
| Server archive | 60 MB |

## 15.6 Definition of done for 1.0

- All tasks in chapter 16 are done.
- All benchmark checks pass on the five reference machines.
- 2-hour match rotation with 16 bots: no crash, memory growth below 50 MB.
- 1-hour session with 8 humans on a dedicated server with at least one integrated-graphics client: no crash, no desynchronised match state.
- No open issue with the label `blocker`.

## 15.7 Rules for tests

| Rule | Reason |
|---|---|
| Expected values come from this specification, never from the output of the code | A test that repeats the code's own result cannot fail |
| Every "Done when" of chapter 16 has at least one test that fails when the feature is removed | Proves the task |
| A test uses the same functions and data as the game. No second implementation only for tests | Tests must not pass while the game is broken |
| Every data file is read by the code that uses it in the game, in at least one test | Finds files that cannot be parsed |
| A task that changes the client passes `ufg --smoke-test 10` with the feature active in the first state after `Boot`, or in `InMatch` once `--map` exists | Headless tests do not find missing plugins or features |
| A visual result that no test can judge is listed under "NOT VERIFIED" in the pull request | Honest status |
| A test never depends on the time a machine needs. Time limits are checked by the benchmark (15.2) only. Exception: a limit written in chapter 16, with 5 times the limit in CI | No random failures |
| A test of a player action starts with the real key or mouse message. A test of a file that is drawn reads the real bytes of the file | Bug #50: a test that calls a helper instead of the real input, or that trusts a generated file, passes while the game is broken |
