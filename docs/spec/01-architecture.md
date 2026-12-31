# 01 — Architecture

Tasks: `CORE-*`.

## 1.1 Repository layout

```
Cargo.toml                 workspace, shared dependency versions
rust-toolchain.toml        channel = "1.100.0", components clippy, rustfmt
deny.toml                  cargo-deny configuration
SPEC.md, docs/spec/        this specification
crates/
  ufg_core/                constants, IDs, input struct, math, RNG, data-file types
  ufg_map/                 loading of map.bin, room graph, PVS, spawn points
  ufg_sim/                 movement, aim, weapons, ballistics, damage, grenades
  ufg_modes/               game mode rules, including Zombies rules
  ufg_ai/                  bots and zombie behaviour
  ufg_net/                 protocol registration, client and server network plugins, lag history
  ufg_server/              server App assembly (library)
  ufg_render/              camera, lens, quality levels, lighting, materials, effects
  ufg_anim/                skeletons, clips, procedural layers, ragdolls
  ufg_audio/               mixing, propagation, sound events
  ufg_ui/                  screens, on-screen elements, settings screen
  ufg_testkit/             headless App builder, input player, state hash, counting allocator
bins/
  ufg/                     client binary
  ufg-server/              dedicated server binary
  ufg-master/              master server binary
  ufg-cook/                asset cooker binary
  xtask/                   developer commands
data/                      RON tables (chapter 02)
assets_src/                source art and audio, Git LFS; sculta/ holds model scripts as plain text
cooked/                    cooker output, ignored by Git
tools/blender/             Python scripts for Blender 5.2 LTS
```

## 1.2 Crate dependency rules

An arrow means "may depend on". Everything not listed is forbidden. `xtask lint-deps` enforces this table.

| Crate | May depend on |
|---|---|
| `ufg_core` | — |
| `ufg_map` | core |
| `ufg_sim` | core, map |
| `ufg_modes` | core, map, sim |
| `ufg_ai` | core, map, sim, modes |
| `ufg_net` | core, map, sim, modes |
| `ufg_server` | core, map, sim, modes, ai, net |
| `ufg_render` | core, map, sim |
| `ufg_anim` | core, map, sim |
| `ufg_audio` | core, map, sim |
| `ufg_ui` | core, map, sim, modes, net |
| `ufg_testkit` | core, map, sim, modes, ai, net, server; used only as a dev-dependency |
| `ufg` | all except `ufg-master`; `ufg-cook` as a dev-dependency |
| `ufg-server` | `ufg_server` |
| `ufg-master` | core |
| `ufg-cook` | core, map |
| `xtask` | core, map |

`cargo tree -p ufg-server` must not contain `wgpu`, `winit`, `cpal` or `bevy_render`.

Shared items that keep these rules possible, all in `ufg_core`:

| Item | Used by |
|---|---|
| `Settings` struct and its change events | ui writes; render, audio, anim, client read |
| `lens` module: all formulas of 6.3 as pure functions | render, ui |
| `events` module: shot, impact, hit, kill, explosion, step, door, mode events as Bevy messages | sim and net write them; render, anim, audio, ui read them |
| `ServerInfo` | server, master, ui |

## 1.3 Dependencies

Versions are exact (`=`) in `[workspace.dependencies]`. `Cargo.lock` is committed. Every entry uses `default-features = false` except where "default" is listed.

| Crate | Version | Features | Used by |
|---|---|---|---|
| bevy (client) | 0.20.1 | std, multi_threaded, async_executor, bevy_state, bevy_asset, bevy_animation, gltf_animation, bevy_gltf, bevy_pbr, bevy_core_pipeline, bevy_anti_alias, bevy_post_process, bevy_light, bevy_ui, bevy_ui_render, bevy_ui_widgets, ui_picking, bevy_gizmos_render, default_font, bevy_text, bevy_window, bevy_winit, bevy_gilrs, bevy_log, bevy_scene, tonemapping_luts, ktx2, zstd_rust, x11, wayland, serialize; on Windows also statically-linked-dxc | client crates |
| bevy (shared) | 0.20.1 | std, multi_threaded, async_executor, bevy_state, bevy_log, serialize | shared crates, server |
| avian3d | 0.8.0 | 3d, parry-f32, parallel, serialize | sim, anim |
| lightyear | 0.31.0 | std, client, server, replication, prediction, interpolation, frame_interpolation, input_native, netcode, udp | net, server |
| lightyear_core | 0.31.0 | — | server |
| lightyear_netcode | 0.31.0 | std | master |
| bevy_landmass | 0.13.0 | — | ai |
| bevy_seedling | 0.9.0 | default, hrtf, effects | audio |
| bevy_hanabi | 0.20.0 | 3d | render |
| bevy_rerecast | 0.6.1 | — | cook |
| landmass_rerecast | 0.4.0 | — | cook |
| meshopt | 0.7.0 | — | cook |
| ctt | 0.7.1 | default | cook |
| gltf | 1.4.1 | default, extras, names | cook |
| exr | 1.74.3 | default | cook |
| rayon | 1.12.0 | — | cook |
| axum | 0.8.9 | default | master |
| tokio | 1.55.0 | rt-multi-thread, macros, net, signal, time | master |
| governor | 0.10.4 | default | master |
| ureq | 3.6.1 | default, json | client, server |
| serde / ron / postcard / serde_json | 1.0.230 / 0.12.3 / 1.2.0 / 1.0.157 | derive / default / use-std / default | all |
| zstd | 0.14.6 | — | map |
| blake3 | 1.8.9 | default | core, cook, net, xtask |
| rand / rand_pcg | 0.10.5 / 0.10.3 | default / — | core |
| arrayvec | 0.7.9 | serde | core |
| libm | 0.2.16 | — | core |
| base64 | 0.23.1 | default | master, client |
| tracing / tracing-subscriber | 0.1.45 / 0.3.24 | default / default, json | all |
| image | 0.25.10 | png | xtask, dev-dependencies |
| thiserror | 2.0.24 | default | all |
| clap | 4.6.10 | std, derive, help, usage, error-context | binaries |
| directories | 6.0.0 | — | client, server |
| sysinfo | 0.40.5 | default | client bench |
| mimalloc | 3.7.3 | default | client, server |
| divan / insta | 0.1.21 / 1.49.0 | default | dev-dependencies |

`bevy_audio` must not appear in the dependency tree. Adding a dependency requires adding a row here.

## 1.4 Build profiles

| Profile | Settings |
|---|---|
| dev | `opt-level = 1` for workspace crates, `opt-level = 3` for dependencies, `debug = "line-tables-only"` |
| release | `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, separate debug symbols uploaded as a CI artifact |
| profiling | inherits release, `debug = "line-tables-only"`, `strip = "none"`, Bevy feature `trace_tracy` |

`.cargo/config.toml` sets `target-cpu=x86-64-v2` for both targets. The global allocator is `mimalloc` in client and server.

## 1.5 Processes and Apps

```mermaid
flowchart LR
  subgraph client process
    C[Client App: window, render, audio, prediction]
    S1[Embedded server App on its own thread]
  end
  C <-- UDP 127.0.0.1 --> S1
  C <-- UDP --> S2[ufg-server process]
  C -- HTTPS --> M[ufg-master]
  S2 -- HTTPS --> M
```

| Situation | Decision |
|---|---|
| Offline play | The client starts `ufg_server::build_app(ServerConfig)` on a dedicated OS thread bound to `127.0.0.1:0` and connects to it over UDP loopback |
| Hosting from the client | Same thread, bound to `0.0.0.0:27500`; other players connect to it; the host still connects over loopback |
| Dedicated server | `ufg-server` runs the same `build_app` on its main thread |
| Shared state between client and embedded server | None, except a `shutdown: Arc<AtomicBool>` and a one-shot channel that reports the bound port or a startup error |
| Server loop | `ScheduleRunnerPlugin` with a 4 ms loop wait; the fixed timestep decides when ticks run |
| Server executor | Single-threaded executor for `FixedMain`; bots' line-of-sight batches use `ComputeTaskPool` |
| Client rendering | Pipelined rendering enabled |

## 1.6 Time

| Constant | Value |
|---|---|
| `TICK_HZ` | 64 |
| Tick duration | 15.625 ms, `Time<Fixed>` in both Apps |
| Maximum catch-up | 8 ticks per frame; remaining time is dropped and logged |
| Replication send rate | 32 Hz |
| Game time in rules | Counted in ticks (`u32`), never in floating-point seconds |

## 1.7 Schedule

All simulation runs in `FixedUpdate` in this chained order. The client runs only the sets marked P (predicted), and only for its own player.

| Order | `SimSet` | Content | Client |
|---|---|---|---|
| 1 | `Input` | Read `ActionState<PlayerInput>`; bots write theirs | P |
| 2 | `Gate` | Zero movement or fire while frozen, dead, planting or defusing | P |
| 3 | `Move` | Movement, stance, lean, vault, stamina | P |
| 4 | `Aim` | Free aim, sway, recoil spring | P |
| 5 | `Weapon` | Weapon state machine, shots, reloads, throws | P |
| 6 | `Projectiles` | Bullets, penetration, grenades | |
| 7 | `Damage` | Apply hits, deaths, suppression, health regeneration | |
| 8 | `Mode` | Mode rules, spawns, score, match state | |
| 9 | `Ai` | Perception, decisions, navigation; output is used in the next tick | |
| 10 | `History` | Store hitbox poses for lag compensation | |

`ufg_sim::SimPlugin { role: SimRole }` adds these sets. `SimRole::Server` adds all, `SimRole::Client` only the sets marked P and only for the own player, `SimRole::Sandbox` all sets inside the client App (1.14).

Presentation systems (render, anim, audio, UI) run in `Update` and `PostUpdate`, read simulation state, and never write it. Interpolated render transforms are produced in `PostUpdate` before transform propagation.

## 1.8 App states

| State | Enter when | Leave when |
|---|---|---|
| `Boot` | Process start | Core assets loaded, pipelines warmed, settings read |
| `MainMenu` | Boot finished or match left | User starts or joins a match |
| `Connecting` | Connection requested | `Welcome` received → `LoadingMap`; failure → `MainMenu` with the error text |
| `LoadingMap` | `Welcome` received | Map cooked files and lightmaps on the GPU → `InMatch` |
| `InMatch` | Map ready | Disconnect or leave → `MainMenu` |

`Overlay` is an independent state while in `InMatch`: `None`, `Scoreboard`, `Loadout`, `Pause`. The simulation never pauses.

| Window | Value |
|---|---|
| Title | String key `game.title` |
| Size before settings exist (UI-03) | 1280×720, windowed, resizable, minimum 960×540 |
| Clear colour | `#0B0D0C` |
| `MainMenu` before UI-04 | Clear colour only, no text |
| Closing the window | Leaves the match, saves settings, exit code 0 |
| Plugins | `DefaultPlugins` in the client. It already contains `StatesPlugin`; code that also runs headless adds `StatesPlugin` only when `is_plugin_added` is false |

## 1.9 Randomness

- Simulation randomness uses `Pcg32` seeded per use: `seed = blake3(match_seed, purpose_id, entity_net_id, counter)` truncated to 64 bits. No generator state is stored in components.
- `match_seed` is a random `u64` chosen by the server and sent in `Welcome`.
- Presentation randomness uses a separate thread-local generator.
- A `u32` becomes a number in 0..1 with `(x >> 8) as f32 / 16777216.0`. A number in a..b is `a + (b − a) · u`.
- A random point on a disc of radius `R` uses two draws: `r = R · sqrt(u0)`, `φ = 2π · u1`.
- Draws happen in the order in which this specification lists the random values.

| Purpose | ID | `entity_net_id` | `counter` |
|---|---|---|---|
| `SHOT` (cone, one point per pellet) | 1 | Slot | Shots fired by this slot in this match |
| `RECOIL` | 2 | Slot | Same as `SHOT` |
| `PENETRATION` | 3 | Projectile number of the match | Penetrations so far |
| `SWAY` (`p0..p3`, each · 2π) | 4 | Slot | 0 |
| `SPAWN` | 5 | Slot | Tick |
| `BOT_SIGHT` | 6 | Slot | Tick |
| `BOT_DECISION` | 7 | Slot | Tick |
| `BOT_AIM` | 8 | Slot | Tick |
| `BOT_SETUP` (level, loadout, name) | 9 | Slot | Lives of this slot in this match |
| `MODE` | 10 | 0 | Round number |
| `WAVE` | 11 | Zombie number of the match | 0 |
| `ZOMBIE` | 12 | Zombie number of the match | Tick |
| `COOK` (`match_seed` = 0) | 13 | First room index · 256 + second room index | Sample number |

## 1.10 Code rules

| Rule | Enforcement |
|---|---|
| `#![forbid(unsafe_code)]` in every crate except `ufg_testkit` | Compiler |
| Clippy with `-D warnings`; `unwrap`, `expect` and `panic` are denied outside tests | `[workspace.lints.clippy]` with `unwrap_used`, `expect_used`, `panic` = `deny`; every crate has `[lints] workspace = true`; `clippy.toml` allows them in tests |
| Indexing with a value that comes from a file, the network or a player uses `.get()` | Review |
| Errors returned by systems are logged with level `error` and the App continues; in tests they panic | `App::set_error_handler` with `bevy::ecs::error::error`, in tests `bevy::ecs::error::panic` |
| Real code only: no stub, no `todo!`, no value that exists only to satisfy a test | Section 15.7 |
| No heap allocation per tick in `SimSet` systems after warm-up | Allocation-counting test `CORE-07` |
| Simulation functions are pure where possible: `fn step_x(state, input, cfg, world_query) -> state` | Review |
| Systems return `Result`; errors use `thiserror` types per crate | Review |
| Public types and data fields carry their unit in the name when it is not SI (`_deg`, `_ms`, `_rpm`) | Review |
| Shaders are WESL files in `crates/ufg_render/shaders/`, embedded into the binary | `xtask lint-assets` |

## 1.11 Failure behaviour

| Failure | Behaviour |
|---|---|
| Panic | Panic hook writes `crash-<utc>.txt` (message, backtrace, version, GPU, settings) to the data directory, then the process aborts |
| No Vulkan 1.3 adapter | Windows: try DirectX 12. If none, show an OS message box naming the missing requirement and exit with code 2 |
| GPU device lost | Write the crash file, show an OS message box, exit with code 3 |
| Missing or invalid cooked file | Error naming the file; return to `MainMenu`. In `Boot`: message box and exit code 4 |
| Audio device missing or lost | Continue without sound; retry every 5 s |

| Directory | Windows | Linux |
|---|---|---|
| Settings | `%APPDATA%\ufg\` | `$XDG_CONFIG_HOME/ufg/` |
| Logs, crash files, pipeline cache | `%LOCALAPPDATA%\ufg\` | `$XDG_DATA_HOME/ufg/` |

Logs: `tracing`, level `info`, file `ufg.log`, rotated at start, 5 files kept. `wgpu` logs from level `error`, `naga` from level `warn`. Development builds also print to stderr. The client installs `ufg_core::log::init` and `ufg_core::crash::install_hook` before the App is built and disables Bevy's `LogPlugin`.

## 1.12 Conventions

These hold in every crate, file format and formula.

| Topic | Rule |
|---|---|
| World axes | +X east, +Y up, +Z south. Metres |
| Yaw | Degrees, clockwise seen from above. 0 = north (−Z), 90 = east (+X), 180 = south (+Z), 270 = west (−X). Rotation: `Quat::from_rotation_y(-yaw)` |
| Pitch | Degrees, up is positive. Rotation: `Quat::from_rotation_x(pitch)` |
| Roll | Degrees, clockwise seen by the player is positive: the right side goes down. Rotation: `Quat::from_rotation_z(-roll)` |
| Order | `yaw * pitch * roll` |
| Forward vector | `(sin yaw · cos pitch, sin pitch, −cos yaw · cos pitch)` |
| Mouse | Right increases yaw, up increases pitch |
| Lean | −1 is full left, +1 is full right. A lean to the right has positive roll |
| Numbers | Simulation uses `f32`. Layout files are read as `f64` and converted once, when geometry is built |
| Rounding | `round()`, half away from zero |
| Seconds to ticks | `round(seconds · 64)`, at least 1 |
| "No value" in a `u8` or `u16` index | 255 or 65535 |

| Index | Type | Order |
|---|---|---|
| Slot | `u8` | 0 to 15. Players see slot + 1 with two digits |
| Room, door, portal | `u8` | Row in the table of chapter 12, from 0. Portals: all doors, then stairs |
| Weapon | `u8` | Row in the first table of 5.1, from 0 (`ar556`) to 9 (`r357`); knife 10 |
| Grenade | `u8` | `frag` 0, `flash` 1, `smoke` 2 |
| Surface | `u8` | Row in the surface table of 5.5, from 0 (`concrete`) to 12 (`flesh`) |
| Hitbox | `u8` | head 0, neck 1, chest 2, abdomen 3, pelvis 4, upper arm R/L 5/6, forearm R/L 7/8, thigh R/L 9/10, calf R/L 11/12, foot R/L 13/14 |
| Team | `u8` | A 0, B 1, none 255 |
| Quality level | `u8` | VL 0, L 1, M 2, H 3, U 4 |

## 1.13 Client command line

| Argument | Effect |
|---|---|
| none | Normal start |
| `--connect <address:port>` | Goes from `Boot` to `Connecting` |
| `--map <id> --mode <id> [--bots <n>] [--bot-level <name>]` | Starts an offline match directly after `Boot` |
| `--sandbox <map>` | Section 1.14 |
| `--level <VL, L, M, H, U>` | Uses this quality level for this run, does not save it |
| `--net-sim <profile>` | Section 3.10 |
| `--smoke-test <seconds>` | Starts normally, stays in the first state after `Boot` for this time, exits. Exit code 0 only if that state was reached within 60 s and no message with level `error` was logged; otherwise 5 |
| `bench ...` | Section 15.2 |

An argument belongs to the task that builds its feature. `--smoke-test` exists from CORE-08 on.

## 1.14 Sandbox

The sandbox lets a person walk and shoot in a map before networking exists. `ufg --sandbox <map id>` goes from `Boot` directly to `LoadingMap` and `InMatch` without a server.

| Item | Decision |
|---|---|
| Simulation | `SimRole::Sandbox`: the same functions and `SimSet` systems as on the server, in the client App |
| Bodies | Slot 0 = the player, Team A. Slot 1 = a standing dummy without input, Team B, on spawn point 1. Damage and death work; both return after 2 s, the player at the start position. The dummy is drawn as its hitboxes (5.6) |
| Start position | `markers.player_spawn`, otherwise spawn point 0 |
| Loadout | Default loadout (5.2) |
| World | `map.bin` for the simulation, `rooms.glb` for drawing |
| Map files missing | Error that names the command `cargo run -p ufg-cook -- map --id <map>`, exit code 4 |
| End | NET-03 replaces the sandbox by the embedded server: `--sandbox <map>` then starts an offline TDM match with 0 bots. The sandbox code is deleted in NET-03 |

## 1.15 Asset directory

The client, the server and `ufg-cook` look for `cooked/` in this order; the first that exists is used: the environment variable `UFG_COOKED`, `cooked/` next to the executable, `cooked/` in the working directory. All asset paths in this specification that start with `cooked/` are relative to it.
