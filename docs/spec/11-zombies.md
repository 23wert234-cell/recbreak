# 11 — Zombies

Crates: `ufg_modes` (rules), `ufg_ai` (enemy behaviour). Data: `zombies.ron`. Map: `ward`. Tasks: `ZOM-*`.

## 11.1 Match

| Rule | Value |
|---|---|
| Players | 1 to 4, all on Team A. `bot_fill` default 2, maximum 4 |
| Goal | Survive as many rounds as possible. There is no last round |
| End | All players are downed or dead. Bots do not keep a match alive: it ends when no human is standing and none can be revived by a standing bot |
| Break between rounds | 12 s; first round starts 15 s after the match start |
| Dead players | Return at the start of the next round with `p9` and 500 points if below that |
| Joining late | Spawns at the next round start |

## 11.2 Waves

`r` = round, `n` = number of players including bots at the start of the round.

| Value | Formula |
|---|---|
| Enemies per round | `floor((6 + 4r + 0.4r²) · (0.7 + 0.3n))` |
| Alive at once | `min(24, 8 + 2r + 2n)` |
| Time between spawns | `max(0.35, 2.0 · 0.92^(r−1))` s |
| Health, r ≤ 10 | `90 + 35·(r − 1)` |
| Health, r > 10 | `405 · 1.08^(r−10)`, at most 4000 |
| Brutes | Every 5th round: `ceil(n/2)` additional; health = 8 × normal health |

| Kind | Speed m/s | Share: r 1–3 | r 4–7 | r 8–12 | r ≥ 13 |
|---|---|---|---|---|---|
| Walker | 0.9 | 100 % | 55 % | 20 % | 5 % |
| Jogger | 2.4 | 0 % | 40 % | 45 % | 35 % |
| Sprinter | 4.2 | 0 % | 5 % | 35 % | 60 % |
| Brute | 1.4, charge 4.5 | — | — | — | — |

Spawn entry: among active entries (chapter 12) choose with weight `1 / (path distance to the nearest player)`, excluding entries within 6 m of a player's view cone and line of sight. An enemy farther than 40 m path distance from every player for 15 s is removed and spawned again.

## 11.3 Enemy behaviour

States: `Enter → Chase → Attack → Chase`, `Stagger`, `Dead`. Decisions every 16 ticks, distributed by ID.

| State | Behaviour |
|---|---|
| `Enter` | Window: tear one board every 1.5 s (`z_tear_board`), then climb in 1.8 s. Hatch: 2.2 s. Damage can be taken during both |
| `Chase` | Path to the nearest standing player by path length; change target only if another is 30 % closer. New path when the target moved 1.5 m |
| `Attack` | Within 1.3 m and 60° in front. Hit 0.45 s after the start if the target is still within 1.6 m. Next attack 1.1 s after the start. Joggers and Sprinters use `z_attack_run` without stopping |
| `Stagger` | 0.6 s, after a hit that takes 35 % or more of maximum health, at most every 2 s. Brutes only by explosions |
| `Dead` | Ragdoll or death clip; body removed after 8 s |

| Kind | Damage | Special |
|---|---|---|
| Walker, Jogger, Sprinter | 34 | — |
| Brute | 60 | Charge from 5 to 12 m with free line: 1.5 s, knocks players back 3 m. Slam within 2.2 m: 45 damage in 3 m |

- Movement: capsule 0.28 × 1.75 m, same `move_and_slide`, no jump or vault. Separation by landmass avoidance.
- Zombies do not collide with each other's capsules, only avoid each other.
- Hitboxes: head sphere 0.12 m (factor 3.0 for firearms), body capsule 0.24 m (factor 1.0). Knife damage 150, butt 60.
- Server cost for 24 zombies: at most 0.8 ms per tick on the Ryzen 5 2600.

## 11.4 Points

| Event | Points |
|---|---|
| Start | 500 |
| Hit that does not kill | 10 |
| Kill: body / head / melee / explosion | 60 / 100 / 130 / 50 |
| Brute kill | 500 for the killer, 250 for the others |
| Board placed | 10, at most 60 per round |
| Revive | 100 |
| Own down | −10 % |

Points are per player and cannot be transferred.

## 11.5 Purchases and objects

All use `USE`. The prompt shows name and price within 1.2 m and 40° of the view direction.

| Object | Price | Effect |
|---|---|---|
| Door | Chapter 12 | Opens for everyone |
| Wall weapon `r357` | 500 | Full weapon with full spare magazines |
| `smg9`, `smg45` | 1000 | Same |
| `sg12` | 1200 | Same |
| `ar556`, `ak762` | 1800 | Same |
| `dmr762` | 2200 | Same |
| Ammunition at the wall weapon already carried | Half the price | Full magazines |
| Ammo crate | 500; 1500 for an improved weapon | Full magazines for the weapon in hand |
| Medical station (needs power) | 1500 | Maximum health 160 and full health, until downed |
| Workbench (needs power) | 5000 | Weapon in hand: damage ×2, magazine +50 %; once per weapon |
| Power switch | Hold 2.0 s, free | Turns power on for the rest of the match |
| Window boards | Hold 0.8 s per board | Up to 6 boards |

| Inventory rule | Value |
|---|---|
| Firearms | 2; buying a third replaces the one in hand |
| Start | `p9` with 3 spare magazines, knife, 2 `frag` |
| Grenades | +1 `frag` per round, at most 3 |

## 11.6 Down and revive

| Rule | Value |
|---|---|
| Down | At 0 HP, if another player is standing or the self-revive below is available; otherwise the match ends. Can look, cannot move; keeps firing with the `p9` (12 rounds) |
| Bleed out | 30 s, then dead |
| Revive | Hold `USE` within 1.3 m for 4.0 s; progress resets on release |
| After revive | 50 HP, regeneration on; loses the medical station bonus |
| Zombies | Ignore downed players |
| Single player without bots | One self-revive per match: automatically after 10 s |

## 11.7 Power

Off: emergency lamps, medical station and workbench inactive. On: `ward` swaps to the `power_on` lighting (12.7), sound `power_on`, all objects active.

## 11.8 Results

End screen: rounds survived, and per player kills, headshots, downs, revives, points earned. The best round per player count is stored locally in `records.ron`.
