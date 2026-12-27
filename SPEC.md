# untitled-fps-game — Specification

A first-person tactical shooter seen through a body-worn camera, written in Rust on Bevy 0.20. Online multiplayer with bots, five game modes, and graphics levels that start at integrated GPUs.

This specification contains design decisions and what to implement. Every number is a decision.

## Chapters

| # | Chapter | Content |
|---|---|---|
| 00 | [Product](docs/spec/00-product.md) | Scope, hardware targets, exclusions |
| 01 | [Architecture](docs/spec/01-architecture.md) | Crates, dependencies, processes, schedules, code rules |
| 02 | [Asset pipeline](docs/spec/02-assets.md) | Sources, cooking, formats, budgets, placeholders |
| 03 | [Netcode](docs/spec/03-netcode.md) | Protocol, prediction, lag compensation |
| 04 | [Player](docs/spec/04-player.md) | Input, movement, lean, vault, free aim, body camera |
| 05 | [Combat](docs/spec/05-combat.md) | Weapons, ballistics, damage, reloads, grenades |
| 06 | [Rendering](docs/spec/06-rendering.md) | Quality levels, lighting, lens pass, effects |
| 07 | [Animation](docs/spec/07-animation.md) | Skeleton, clips, procedural layers, ragdolls |
| 08 | [Audio](docs/spec/08-audio.md) | Mixing, propagation, sound list |
| 09 | [Bots](docs/spec/09-bots.md) | Perception, navigation, tactics, aim, difficulty |
| 10 | [PvP modes](docs/spec/10-modes.md) | Team Deathmatch, Free-for-all, Gun Game, Bomb |
| 11 | [Zombies](docs/spec/11-zombies.md) | Waves, economy, enemies, revive |
| 12 | [Maps](docs/spec/12-maps.md) | Complete layouts of every map |
| 13 | [UI and settings](docs/spec/13-ui.md) | Screens, on-screen elements, settings, bindings |
| 14 | [Servers](docs/spec/14-servers.md) | Dedicated server, master server, admin |
| 15 | [Quality and performance](docs/spec/15-quality.md) | Tests, benchmarks, CI, release |
| 16 | [Tasks](docs/spec/16-tasks.md) | Milestones and subtasks with dependencies and acceptance |

## Rules for implementers

1. Work through chapter 16 in dependency order. Each task names its crate, its spec section and its acceptance check.
2. A task is done when its acceptance check passes in CI, or on the named reference machine when the check says so.
3. If code and spec disagree, the spec wins. To change a decision, edit the spec in the same pull request as the code.
4. If two sections disagree, the chapter that owns the system wins: 03 for wire formats, 05 for weapon numbers, 06 for quality levels, 12 for map geometry.
5. Values in the tables live in data files under `data/`, never as literals in code. Chapter 02 lists the files.

## Notation

| Notation | Meaning |
|---|---|
| `lerp(a, b, t)` | `a + (b - a) * t` |
| `sat(x)` | Clamp to 0..1 |
| `dt` | One simulation tick, 1/64 s, unless a section says "per frame" |
| tick | One step of the 64 Hz simulation |
| VL, L, M, H, U | Quality levels Very Low, Low, Medium, High, Ultra |
| Client, Server | Roles. Offline play runs both in one process. |
