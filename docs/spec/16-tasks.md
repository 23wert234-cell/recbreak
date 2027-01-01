# 16 — Tasks

Each row is one pull request. "Needs" lists tasks that must be merged first. Milestones are ordered; tasks inside a milestone run in parallel where "Needs" allows it.

| Milestone | Result |
|---|---|
| M0 Foundation | Workspace, CI, data files, placeholders |
| M1 Move | Walk through a greybox map with the body camera, benchmark running |
| M2 Shoot | All weapons and grenades work offline against targets |
| M3 Network | Two clients fight on a dedicated server |
| M4 Bots and respawn modes | TDM, Free-for-all and Gun Game with bots |
| M5 Bomb | Round-based mode with bots |
| M6 Look | Baked lighting, all five quality levels, targets met on integrated graphics |
| M7 Bodies and sound | Animation, ragdolls, propagation |
| M8 Zombies | Co-op mode complete |
| M9 Release | Menus, master server, final art, 1.0 |

### How to read a row

- "Done when" is the minimum. All rules of the listed sections belong to the task, except those that another task names.
- "Spec" sections 1.10, 1.12 and 15.7 belong to every task.
- A table named in "Done when" is tested value by value.

### Tasks that need a person or special hardware

Do everything that a program can check, label the pull request `needs-human` and continue with another task.

| Tasks | A person is needed for |
|---|---|
| ART-01 to ART-06, ZOM-08, ANI-05 | Models, textures and movement: judge the look, or make them in Blender |
| AUD-06 | Recordings: record or choose, and listen |
| ASSET-04, ASSET-06, ASSET-07, ASSET-08, ANI-01 | Nothing, if Blender 5.2 LTS can be installed on the machine of the agent; otherwise run the scripts there |
| REN-08, REN-13, QA-03, QA-04, ANI-06, ANI-07 | Runs on the reference machines (0.3) |
| REN-10, REN-11, REN-15 | Look at the new stored images once |
| SRV-01 | A server with a public address |
| UI-06 | One player who does not know the game |
| QA-05, QA-07 | Play sessions with several people |
| End of every milestone | Play the result (issue "Milestone N ready to test") |

## M0 Foundation

<!-- table:tasks.m0 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| CORE-01 | Workspace with all crates and binaries as empty shells, toolchain, profiles, pinned dependencies | all | — | 1.1–1.4 | `cargo build --workspace` passes on both systems |
| CORE-02 | CI jobs `lint`, `test-linux`, `test-windows`, `server-size` | xtask | CORE-01 | 15.4 | All jobs pass on a pull request |
| CORE-03 | `xtask lint-deps` with the dependency table | xtask | CORE-01 | 1.2 | A forbidden dependency makes the job fail |
| CORE-04 | Data types, embedding, validation and `DATA_HASH` for all files in 2.3, filled with the values of this specification | ufg_core | CORE-01 | 2.3 | Data tests pass; a broken range gives file, line and rule |
| CORE-05 | IDs, quantised types, `libm` math, tick type, seeded random streams | ufg_core | CORE-01 | 1.6, 1.9, 3.3 | Round-trip error below one unit; same random sequence on both systems |
| CORE-06 | Logging, directories, panic hook, exit codes | ufg_core | CORE-01 | 1.11 | A forced panic writes a complete crash file |
| CORE-07 | Test tools: headless App builder, input player, state hash, counting allocator | ufg_testkit | CORE-05 | 15.1 | Example test uses each tool |
| CORE-08 | Client App shell: window, states, overlay state, development console | ufg | CORE-04, CORE-06 | 1.8, 13.7 | Boot reaches an empty main menu |
| ASSET-01 | `xtask placeholders` for every asset ID | xtask | CORE-04 | 2.2 | Every ID in `data/` has a file that loads |
| ASSET-02 | Cooker frame: steps, hashing, incremental cache, parallel run | ufg-cook | CORE-04 | 2.4 | Second run does nothing; outputs are byte-identical |
| ASSET-03 | Git LFS rules, `CREDITS.ron` and its check, `xtask lint-assets` | xtask | CORE-02 | 2.1, 13.6 | Missing entry fails CI |

## M1 Move

<!-- table:tasks.m1 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| MAP-01 | Layout format, transcription of all tables, validator (overlaps, doors on shared walls, cover clearance, reachability) | ufg_map | CORE-04 | 12.1–12.6 | Validator passes for all 5 maps |
| MAP-02 | `xtask greybox`: walls with door holes, slabs, stairs, platforms, cover | xtask | MAP-01, ASSET-01 | 2.2, 12.8 | All checks of 12.8 pass for all 5 maps |
| MAP-03 | `map.bin` writer and loader: rooms, portals, colliders, markers | ufg_map | MAP-02, ASSET-02 | 2.4, 12.8 | `ufg-cook map` writes a file for all 5 maps; the numbers in 12.8 are equal; the server loads `depot` below 200 ms |
| MAP-04 | PVS and spawn point generation | ufg-cook | MAP-03 | 12.1, 12.9 | Every pair of rooms with a free line between 100 000 random point pairs is in the PVS; numbers of spawn points equal the table in 12.9; no free line exists between the two team spawn rooms of a map (120 000 random pairs, 0.1 to 2.5 m high, `Cover` ignored) |
| MAP-05 | Doors: state, movement, collision | ufg_sim | MAP-03 | 12.1, 3.3 | Leaf opens away from the user in 29 ticks; both doors in `testbox`; a Body in the way keeps the leaf open; a ray through the opening is free after 29 ticks |
| PLR-01 | Input collection, bindings, toggles, remainder | ufg | CORE-08 | 3.2, 13.5 | Sum of ticks equals raw mouse counts |
| PLR-02 | `step_move` without vault | ufg_sim | MAP-03, CORE-07 | 4.1–4.3, 4.9 | All rows of the first table of 4.9 except Sprint, Jump and Fall pass, and "No clipping" |
| PLR-03 | Stamina, sprint, fall damage | ufg_sim | PLR-02 | 4.2, 4.3, 4.9 | Rows Sprint, Jump and Fall of 4.9 pass; table values within 1 % |
| PLR-04 | Lean with wall limit | ufg_sim | PLR-02 | 4.4, 4.9 | Test "Lean" of 4.9 passes |
| PLR-05 | Vault and climb | ufg_sim | PLR-02 | 4.5, 4.9 | Vault table of 4.9 passes |
| PLR-06 | `step_aim`, sway, wall retraction | ufg_sim | PLR-02 | 4.6, 4.9 | Aim tests of 4.9 pass |
| REN-01 | Two-camera structure, world image, render scale | ufg_render | CORE-08 | 6.1 | Scale 0.5 to 1.5 changes only sharpness; `ufg --smoke-test 10` shows a test cube with a checker texture through both cameras (image test) |
| REN-02 | Lens pass: projection, zoom, marker projection | ufg_render | REN-01 | 6.3 | Table in 6.3 and the round trip world → window → world below 0.5 px pass |
| REN-03 | Camera placement and body camera motion | ufg_render | REN-02, PLR-04, PLR-06 | 4.7, 4.8 | Mouse movement shows in the same frame; setting 0 % removes all motion |
| REN-04 | Portal traversal and shadow proxy | ufg_render | MAP-04, REN-01 | 6.7 | In 1 000 random views per map no visible surface is missing compared with drawing all rooms; traversal below 0.05 ms |
| CORE-09 | Sandbox: load `map.bin` and `rooms.glb`, one local Body, input to simulation to camera, `--sandbox`, asset directory, `show_rooms`, `timescale`, `map` | ufg | MAP-04, MAP-05, PLR-01, PLR-03, REN-03 | 1.13–1.15, 6.5, 12.8 | `ufg --sandbox depot --smoke-test 10` exits with 0 in the CI job `test-linux` after `ufg-cook map`; scripted input walks from D01 through d01 into D02 and `room_at` reports D02 |
| CORE-10 | Console window, history, answers | ufg | CORE-08 | 13.7 | Typed line plus Enter gives the answer of the table; no input reaches the game while it is open |
| QA-01 | `ufg bench` with all outputs and scenes that exist so far | ufg | REN-04, CORE-09 | 15.2 | JSON contains every field of 15.2 |

## M2 Shoot

<!-- table:tasks.m2 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| WPN-01 | Inventory, loadout, magazines | ufg_sim | CORE-04 | 5.2 | Reload order tests pass |
| WPN-02 | Weapon state machine for all 10 firearms | ufg_sim | WPN-01, PLR-06 | 5.3 | Fire rates and reload times exact to one tick |
| WPN-03 | Recoil and shot origin, direction, cone | ufg_sim | WPN-02 | 5.4 | Single shot peaks within 2 % of the kick value |
| WPN-04 | Projectiles with drag, drop, sub-steps | ufg_sim | WPN-03, MAP-03 | 5.5 | Table `ballistics` in 5.5 passes |
| WPN-05 | Penetration and surfaces | ufg_sim | WPN-04 | 5.5 | Table for 100 mm in 5.5 passes with the panels in `testbox` |
| WPN-06 | Grenades: throw, bounce, frag, flash, smoke | ufg_sim | WPN-02, MAP-05 | 5.8 | Same landing point ±1 cm in 100 runs; damage stops at closed doors |
| WPN-07 | Melee | ufg_sim | WPN-02 | 5.9 | Range and back stab tests pass |
| DMG-01 | Hitbox function and data | ufg_sim | PLR-04 | 5.6 | Capsules match the table in both poses |
| DMG-02 | Damage, death, regeneration, friendly fire rules | ufg_sim | DMG-01, WPN-04 | 5.5, 5.7 | Shots-to-kill table passes |
| DMG-03 | Stress | ufg_sim | DMG-02, WPN-06 | 5.3 | Event increases and decay exact |
| REN-05 | Weapon in first person, sights, scope mask | ufg_render | WPN-03, REN-03 | 6.3, 7.4 | Impact is within 0.1° of the sight picture at 25 m for every weapon |
| REN-06 | Particle pools, impacts, tracers, casings, bullet holes | ufg_render | WPN-05, REN-01 | 6.8 | No allocation or pipeline creation while firing |
| MAP-06 | `range` with targets, racks, grenade pit | ufg_modes | WPN-07, WPN-06, DMG-02, CORE-09 | 12.5 | In `ufg --sandbox range` every weapon can be picked up and fired; one test per element of 12.5 |

## M3 Network

<!-- table:tasks.m3 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| NET-01 | Protocol registration: input, components, messages, channels, protocol ID | ufg_net | CORE-05, WPN-01 | 3.1–3.3, 3.6 | Every type survives a round trip |
| NET-02 | Server App: schedule, fixed entities, loop, shutdown | ufg_server | NET-01, PLR-05 | 1.5–1.7 | Runs 10 min headless without a late tick |
| NET-03 | Embedded server thread and loopback connection | ufg | NET-02, CORE-09 | 1.5, 1.13, 1.14 | Offline start to `InMatch` below 3 s on `testbox`; `--map` and `--mode` work; the sandbox code is gone and `--sandbox` uses the server |
| NET-04 | Connection sequence, rejects, timeouts, names, slots | ufg_net | NET-02 | 3.7 | One test per reject reason and timeout |
| NET-05 | Prediction, quantised state, rollback, correction | ufg_net | NET-03, WPN-02 | 3.4 | Prediction tests pass for all profiles |
| NET-06 | Interpolation of bodies and thrown grenade poses | ufg_net | NET-04, WPN-06 | 3.4 | No visible jump with `average`; measured delay 62.5 ms plus jitter margin; discrete DoorState stays exact while the leaf uses 12.1 smoothstep |
| NET-07 | Hitbox history and lag compensation | ufg_net | NET-05, DMG-02 | 3.5 | Lag compensation test passes |
| NET-08 | Fire, hit, kill, explosion messages and remote effects | ufg_net | NET-06, REN-06 | 3.6 | Remote impacts within 5 cm of the server's |
| NET-09 | Validation and rate limits | ufg_net | NET-04 | 3.8 | Fuzzed messages for 10 min: no panic |
| NET-10 | Network profiles and bandwidth report | ufg_net | NET-08 | 3.9, 3.10 | Limits in 3.9 hold with 16 slots |
| SRV-01 | `ufg-server` binary, config, logs, signals, container | ufg-server | NET-04 | 14.1 | Two clients play over the Internet on the container |

## M4 Bots and respawn modes

<!-- table:tasks.m4 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| MODE-01 | `GameMode` trait, phases, roster, scoring, spawn choice | ufg_modes | NET-04, DMG-02, MAP-04 | 10.1, 10.2 | Phase and spawn tests pass |
| MODE-02 | Team Deathmatch | ufg_modes | MODE-01 | 10.1, 10.2 | Full match with scripted players |
| MODE-03 | Free-for-all | ufg_modes | MODE-01 | 10.1 | Same |
| MODE-04 | Gun Game | ufg_modes | MODE-01, WPN-07 | 10.3 | Level table and knife rule tests pass |
| MODE-05 | Death view, respawn, vote, rotation | ufg_modes | MODE-02 | 10.5–10.7 | Ten matches in a row change map and mode |
| BOT-01 | Navmesh cooking, vault links, landmass setup | ufg-cook, ufg_ai | MAP-05 | 9.3 | Every spawn point reaches every room |
| BOT-02 | Tactical points | ufg-cook | BOT-01 | 9.3 | Every room above 40 m² has 3 or more cover points |
| BOT-03 | Path following, doors, stuck handling, view without target | ufg_ai | BOT-01, NET-02 | 9.3, 9.6 | 100 random paths per map without being stuck |
| BOT-04 | Sight, hearing, memory, sharing | ufg_ai | BOT-03, WPN-06 | 9.4, 9.5 | Detection times within 10 % of the formula; smoke and doors block |
| BOT-05 | Aim, trigger, bursts | ufg_ai | BOT-04 | 9.7, 9.8 | Hit rate table passes |
| BOT-06 | Decisions and all actions | ufg_ai | BOT-05, BOT-02 | 9.6 | One scripted situation per action chooses it |
| BOT-07 | Loadouts, names, slot filling, team balance | ufg_ai | BOT-06, MODE-02 | 9.10, 9.11 | Humans joining and leaving keep the target number |
| BOT-08 | Goals for TDM, Free-for-all, Gun Game | ufg_ai | BOT-07, MODE-03, MODE-04 | 9.9 | Bot-only matches end before the time limit in 8 of 10 runs |
| BOT-09 | `ai_debug`, budget check | ufg_ai | BOT-06 | 9.2, 9.12 | 15 bots at 1.5 ms average or less |
| QA-02 | `bench_depot`, `bench_server`, schedule and allocation tests | ufg_server | BOT-08 | 15.1, 15.2 | Server limits in 3.9 hold |

## M5 Bomb

<!-- table:tasks.m5 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| MODE-06 | Bomb: rounds, sides, win rules, carrier | ufg_modes | MODE-05 | 10.4 | One test per way to win; 6:6 case |
| MODE-07 | Plant, defuse, explosion, beeps | ufg_modes | MODE-06, WPN-06 | 10.4 | Times exact to one tick; cancel cases |
| MODE-08 | Watching teammates after death | ufg_render | MODE-06, NET-06 | 10.4 | Switches only between living teammates |
| BOT-10 | Coordinator: site choice, grouping, plant, defuse, rotation | ufg_ai | MODE-07, BOT-08 | 9.9 | 100 bot-only rounds: attack wins 35 to 65 % on each map, plants in 40 % or more |

## M6 Look

<!-- table:tasks.m6 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| ASSET-04 | Blender export, checks, merging, LODs | ufg-cook | MAP-03 | 2.4, 2.6 | A test scene passes every rule and each violation is reported |
| ASSET-05 | Texture cooking in three sizes | ufg-cook | ASSET-02 | 2.7 | BC7, BC5 and BC6H files load on all backends |
| ASSET-06 | Lightmap UVs and bake script | tools/blender | ASSET-04 | 2.4, 2.5 | Seam difference below 2 % on a test room |
| ASSET-07 | Irradiance volumes and reflection probes | tools/blender, ufg-cook | ASSET-06 | 2.5 | A white sphere matches a Cycles render within 10 % |
| ASSET-08 | Sculta models: folder, check of all scripts in `xtask lint-assets`, Blender import script, first model `crate_small_120x120x100` | xtask, tools/blender | ASSET-04, ASSET-03 | 2.1 | The model is 1.2 × 1.2 × 1.0 m in the `.blend`, has its material name and 4 m per UV unit; a script with a lint finding fails CI |
| REN-07 | Lightmaps, probe volumes, reflection probes, light rules | ufg_render | ASSET-07, ASSET-05 | 6.5 | Sun and lamps are never counted twice (test views) |
| REN-08 | `WorldLite` material | ufg_render | REN-07 | 6.6 | World pass at VL 11.0 ms or less on UHD 620 |
| REN-09 | Muzzle, explosion and flashlight lights with limits; blob shadows | ufg_render | REN-07, REN-06 | 6.5 | Limits per level hold with 16 players firing |
| REN-10 | Sensor: exposure, bloom, tone mapping, motion blur, white balance | ufg_render | REN-07 | 6.4 | Dark to bright room adapts in 2 s ±0.3 s |
| REN-11 | Lens effects with all flags, damage and flash inputs | ufg_render | REN-02, DMG-03 | 6.3 | Image tests for each effect |
| REN-12 | `quality.ron`, all five levels, changes while running | ufg_render | REN-08, REN-09, REN-10, REN-11 | 6.2 | Every setting takes effect as described; image tests pass |
| REN-13 | Level detection and dynamic resolution | ufg_render | REN-12, QA-01 | 6.2 | Correct level on all five reference machines |
| REN-14 | Pipeline warm-up and driver cache | ufg_render | REN-12 | 6.9 | 0 pipelines created after `Boot` in all scenes |
| REN-15 | `FaceMosaic`, glass, ambient dust | ufg_render | REN-07 | 6.6, 6.8 | Image tests |
| QA-03 | Performance pass on integrated graphics | all | REN-13, REN-14, QA-02 | 6.10, 6.11, 15.2 | `bench_depot` meets the target on the VL, L and M reference machines |

## M7 Bodies and sound

<!-- table:tasks.m7 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| ANI-01 | `hum52` rig in Blender, export, character loading, LODs | ufg_anim | ASSET-04 | 7.1, 2.8 | Placeholder character moves with it |
| ANI-02 | Locomotion, upper body and additive layers | ufg_anim | ANI-01, NET-06 | 7.3 | Foot sliding below 5 cm per step |
| ANI-03 | Aim, lean, weapon placement, hand and foot IK | ufg_anim | ANI-02, REN-05 | 7.3 | Skeleton stays within the hitbox limits (5.6) |
| ANI-04 | First person poses and cosmetic motion | ufg_anim | ANI-03 | 7.4 | Barrel direction equals the simulation to 0.01° |
| ANI-05 | All weapon action clips incl. hurried and panicked | assets_src | ANI-01 | 7.2 | Events within 1 frame of chapter 05 |
| ANI-06 | Ragdolls and falling camera | ufg_anim | ANI-03 | 7.6, 4.8 | 16 ragdolls below 1.0 ms per frame on the M machine |
| ANI-07 | Update rate by distance | ufg_anim | ANI-03 | 7.5 | Characters budget in 6.10 holds at VL |
| AUD-01 | Buses, microphone chain, voices, priorities, settings | ufg_audio | CORE-08, ASSET-01 | 8.1, 8.2 | 200 simultaneous events stay within the voice limit without clicks |
| AUD-02 | Propagation through rooms and doors | ufg_audio | AUD-01, MAP-05 | 8.3 | Table of 20 source and listener pairs gives the expected portal and distance |
| AUD-03 | Reverb classes and cross-fade | ufg_audio | AUD-02 | 8.4 | Class of every room matches a stored list |
| AUD-04 | Weapon layers, passing bullets, distance delay | ufg_audio | AUD-02, NET-08 | 8.5 | Layer levels at 5, 30, 80 m as specified |
| AUD-05 | Movement, body, world, ambience and wind sounds | ufg_audio | AUD-03, ANI-02 | 8.7, 8.8 | Steps match foot events and surface |
| AUD-06 | Recording, editing and cooking of all sounds | assets_src | AUD-01 | 2.9, 8.6, 8.7 | Every event has its number of variations and loudness ±1 dB |

## M8 Zombies

<!-- table:tasks.m8 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| ZOM-01 | Mode, rounds, wave formulas, spawn entries | ufg_modes | MODE-05, MAP-04 | 11.1, 11.2 | Values for rounds 1 to 30 and 1 to 4 players match the formulas |
| ZOM-02 | Enemy movement, states, attacks, history | ufg_ai | ZOM-01, BOT-01, NET-07 | 11.3 | 24 enemies at 0.8 ms per tick or less |
| ZOM-03 | Windows, hatches, boards | ufg_ai | ZOM-02 | 11.3, 11.5 | Enemies enter through all 14 entries |
| ZOM-04 | Points, purchases, objects, power | ufg_modes | ZOM-01 | 11.4, 11.5, 11.7 | One test per object, also with too few points |
| ZOM-05 | Down, revive, bleed out, end of match | ufg_modes | ZOM-01 | 11.6, 11.8 | All end conditions tested, also single player |
| ZOM-06 | Brute | ufg_ai | ZOM-02 | 11.2, 11.3 | Charge and slam tests |
| ZOM-07 | Bot behaviour as teammates | ufg_ai | ZOM-04, ZOM-05, BOT-08 | 9.9 | 4 Regular bots reach round 5 or higher in 8 of 10 runs |
| ZOM-08 | Zombie models, clips, sounds | assets_src | ANI-01, AUD-01 | 7.2, 7.7, 8.7 | All IDs have final files |
| ZOM-09 | Two lighting sets and switching | ufg_render | REN-07, ZOM-04 | 11.7, 12.7 | Switch without a frame above 2 × budget |
| QA-04 | `bench_ward` on VL, L, M | ufg | ZOM-07, QA-03, ANI-07 | 15.2 | Targets met |

## M9 Release

<!-- table:tasks.m9 -->
| ID | Task | Crate | Needs | Spec | Done when |
|---|---|---|---|---|---|
| UI-01 | Style, fonts, widgets, string table, focus navigation | ufg_ui | CORE-08 | 13.1, 13.6 | Every widget works with mouse, keyboard, gamepad |
| UI-02 | On-screen elements | ufg_ui | UI-01, REN-02, MODE-07, ZOM-05 | 13.2 | Only the listed elements exist |
| UI-03 | Settings with saving and all tabs | ufg_ui | UI-01, REN-12, AUD-01 | 13.4 | Every setting survives a restart |
| UI-04 | Main menu, offline, host, loadout, loading, errors | ufg_ui | UI-01, NET-04, WPN-01 | 13.3 | All paths in 13.3 work |
| UI-05 | Scoreboard, pause, match end, vote | ufg_ui | UI-04, MODE-05 | 13.3 | Same |
| UI-06 | Tutorial | ufg_ui | UI-02, MAP-06 | 13.3 | A new player finishes it without help |
| UI-07 | Gamepad | ufg | PLR-01, UI-04 | 13.5 | Full match without keyboard |
| SRV-02 | Query protocol, LAN search | ufg_server | SRV-01 | 14.3 | LAN server appears within 3 s |
| SRV-03 | Admin commands and bans | ufg_server | SRV-01, MODE-05 | 14.2 | One test per command |
| SRV-04 | Master server | ufg-master | SRV-02 | 14.4 | Limits and expiry tests pass |
| SRV-05 | Registration, tokens, server list in the client | ufg_ui, ufg_server | SRV-04, UI-04 | 14.4, 14.5 | Join through the master with a token; an expired token is rejected |
| ART-01 | Final art `depot` | assets_src | ASSET-07, ASSET-08, MAP-02 | 12.2, 12.7, 2.8 | Cooker limits pass; collision equals layout |
| ART-02 | Final art `tower` | assets_src | ASSET-07, ASSET-08, MAP-02 | 12.3, 12.7, 2.8 | Same |
| ART-03 | Final art `ward`, both lighting sets | assets_src | ASSET-07, ASSET-08, MAP-02 | 12.4, 12.7, 2.8 | Same |
| ART-04 | Final art `range` | assets_src | ASSET-07, ASSET-08, MAP-06 | 12.5 | Same |
| ART-05 | Weapons, knife, grenades | assets_src | ASSET-05, ASSET-08, REN-05 | 2.1, 2.6, 2.8, 5.1 | All sockets present; lengths ±1 cm |
| ART-06 | Characters of both teams and survivors | assets_src | ANI-01, ASSET-05 | 7.7, 2.8 | Budgets pass |
| QA-05 | Balance pass with stored match statistics | data | BOT-10, ART-01, ART-02 | 5.1, 9.8 | Changed values are updated in chapters 05 and 09 |
| QA-06 | Release workflow | xtask | CORE-02, ART-04, ART-05, ART-06, ART-03, AUD-06, ANI-05, ZOM-08 | 15.5 | Archives start on clean Windows and Linux installations |
| QA-07 | Final checks for 1.0 | all | QA-03, QA-04, QA-05, QA-06, UI-03, UI-05, UI-06, UI-07, SRV-03, SRV-05, REN-15, ANI-04, ANI-06, AUD-04, AUD-05, NET-09, NET-10, ZOM-03, ZOM-06, ZOM-09, MODE-08, BOT-09, PLR-03, CORE-03, CORE-10, ASSET-03 | 15.6 | List in 15.6 is complete |
