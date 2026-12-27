# 00 — Product

## 0.1 Pillars

| Pillar | Implemented by |
|---|---|
| The screen is footage from a body camera | Wide lens, sensor effects, camera attached to a moving body (04, 06) |
| The gun is an object, not a crosshair | Weapon aims independently of the view, bullets leave the barrel (04, 05) |
| Few bullets kill | Damage table (05) |
| Sound is the minimap | Portal-based sound propagation (08), no HUD map |
| Always someone to fight | Bots use the same rules and inputs as players in every mode (09) |
| Runs on integrated graphics | Baked lighting, room visibility, five quality levels (06) |

## 0.2 Contents of version 1.0

| Item | Decision |
|---|---|
| Modes | Team Deathmatch, Free-for-all, Gun Game, Bomb, Zombies |
| Players | 16 slots per server in PvP, 4 in Zombies. Any slot can be a bot. |
| Ways to play | Offline with bots; host from the client; join a dedicated server; LAN |
| Maps | `depot`, `tower`, `ward`, `range` |
| Weapons | 10 firearms, 1 knife, 3 grenades |
| Platforms | Windows 10 22H2 and later x86-64; Linux x86-64 with glibc 2.35 or later |
| Input | Keyboard and mouse; gamepad without aim assist |
| Language | English. All text goes through a string table. |
| Distribution | GitHub Releases, one archive per platform |
| Source licence | None granted. The repository has no `LICENSE` file; only the owner adds one |
| Internal name | `ufg`. Crates use the prefix `ufg_`, the client binary is `ufg`. |
| Displayed title | "Untitled FPS Game", read from the string key `game.title` |

## 0.3 Hardware targets

Each quality level has one reference machine. "Output" is window resolution, "Scale" is internal render scale.

| Level | Reference GPU | Reference CPU | RAM | Output | Scale | Target |
|---|---|---|---|---|---|---|
| Very Low | Intel UHD Graphics 620/630 (integrated) | Core i5-8250U | 8 GB dual channel | 1280×720 | 0.60 | 30 fps |
| Low | Intel Iris Xe 96 EU or Radeon Vega 8 (integrated) | Core i5-1135G7 or Ryzen 5 3500U | 8 GB dual channel | 1280×720 | 0.80 | 60 fps |
| Medium | Radeon RX 580 8 GB | Ryzen 5 2600 | 16 GB | 1920×1080 | 1.00 | 60 fps |
| High | GeForce RTX 3060 12 GB | Ryzen 5 5600 | 16 GB | 1920×1080 | 1.00 | 120 fps |
| Ultra | GeForce RTX 4070 | Ryzen 7 7700 | 32 GB | 2560×1440 | 1.00 | 120 fps |

A target is met when the 99th percentile frame time of the benchmark in chapter 15 is at or below the frame budget (33.3, 16.6, 16.6, 8.3, 8.3 ms).

| Minimum requirement | Value |
|---|---|
| Graphics API | Vulkan 1.3; DirectX 12 as fallback on Windows |
| CPU instruction set | x86-64-v2 |
| Free RAM at Very Low | 3 GB including shared GPU memory |
| Disk | 6 GB |

Quality levels never change gameplay: field of view limits, visibility distance, smoke opacity, muzzle flash size and character silhouettes are identical at every level.

## 0.4 Originality

- All names, logos, maps, sounds and models are original or CC0. No assets, names or logos from "Bodycam", Reissad Studio, or any body-camera manufacturer.
- Weapons use calibre-based names from chapter 05 and carry no real manufacturer names or markings.

## 0.5 Not in 1.0

These are not implemented and no code prepares for them: accounts, progression, unlocks, cosmetics, purchases, skill-based matchmaking, party system, voice chat, text chat, replays, kill cam, spectator cam for non-players, Hardpoint, 2v2 mode, drones, vehicles, prone, swimming, ladders, weapon attachments other than the sight choice, destructible walls, ray tracing, upscalers from GPU vendors, kernel anti-cheat, macOS, consoles, VR, mod support, Steam integration.
