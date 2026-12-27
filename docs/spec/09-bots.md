# 09 — Bots

Crate: `ufg_ai`, server only. Data: `bots.ron`. Tasks: `BOT-*`. Zombie behaviour: chapter 11.

## 9.1 Rules

- A bot fills a slot exactly like a human: same Body, same loadout, same damage, same movement.
- A bot's only output is a `PlayerInput` per tick. It never writes positions, health or weapon state.
- A bot knows only what its perception reports. Reading enemy components outside `perception` is forbidden.
- Bots have no Private replication and no lag compensation.

## 9.2 Update rates

| Part | Every | Distribution |
|---|---|---|
| Perception (sight) | 6 ticks | Bot runs when `tick % 6 == slot % 6` |
| Hearing | Event driven | Processed with the next perception step |
| Decision | 12 ticks | `tick % 12 == slot % 12`, and at once after damage, a new contact, or a lost target |
| Path request | At most 4 per tick over all bots | Queue, oldest first |
| Steering, aim, trigger | Every tick | — |
| Budget | 15 bots: 1.5 ms average per tick on a Ryzen 5 2600 core; at most 240 rays per tick | Rays beyond the limit wait for the next tick |

## 9.3 Navigation data (cooked)

| Setting | Value |
|---|---|
| Generator | `bevy_rerecast`, converted with `landmass_rerecast` |
| Agent radius / height | 0.35 m / 1.80 m |
| Maximum climb / slope | 0.35 m / 45° |
| Cell size / cell height | 0.10 m / 0.05 m |
| Input geometry | World colliders without doors |
| Vault links | For every cover box 0.45 to 1.25 m high and up to 0.70 m deep: one link per side pair, animation link kind 1, cost 3 m |
| Closed doors | Do not block paths; cost +2 m. The bot opens a leaf door with `USE` when it is within 1.0 m on its path. In `ward`, doors with a price block the paths of bots and zombies until they are bought |
| Runtime | `bevy_landmass`, one archipelago per map; local avoidance on, neighbourhood 3 m |

`MapBin::navmesh` is `postcard` of `NavMeshBin`. The server builds landmass's `NavigationMesh` and animation links from it when the map loads.

```rust
pub struct NavMeshBin { pub vertices: Vec<[f32; 3]>, pub polygons: Vec<Vec<u16>>, pub links: Vec<NavLink> }
pub struct NavLink { pub from: [f32; 3], pub to: [f32; 3], pub collider: u16 }   // vault links, one entry per direction
```

### Tactical points (cooked)

Candidates: navmesh samples on a 0.75 m grid. For each candidate cast rays of 1.2 m length in 16 directions at 1.0 m height (low) and 1.5 m height (high).

| Kind | Condition | Stored data |
|---|---|---|
| `CoverHigh` | High ray blocked | Bit mask of covered directions |
| `CoverLow` | Low ray blocked, high ray free | Bit mask of covered directions; the bot crouches here |
| `Corner` | Within 0.6 m of a door edge or cover corner, `CoverHigh` in one direction, and a lean of 0.32 m opens a view of 6 m or more | Lean side, view direction |
| `Hold` | Sees at least 2 portals of its room at 4 m or more | Directions of the portals |

Direction `n` of the 16 is yaw `n · 22.5°`; bit `n` of the mask is set if it is covered. Rays test `World` without doors. Points are visited in the order of rooms, X, Z; a point closer than 0.75 m to an accepted point of the same kind is dropped. If more than 400 remain, the rooms take turns: each room gives its next point until 400 are reached. A point used as a goal is reserved for that bot. Teammates' reserved points are excluded.

## 9.4 Sight

For each living enemy, stop at the first failed check:

1. Distance at most 70 m.
2. Enemy room is in the PVS of the bot's room.
3. Inside the view cone 110° × 80°, or closer than 2.5 m.
4. Rays to head, chest and pelvis; `f` = clear rays / 3. A ray is blocked by `World`, closed doors, or more than 1.0 m of path inside smoke.

Detection meter per enemy, 0 to 1.5:

`D += Δt · 2.86 · f · clamp(1.4 − distance/50, 0.25, 1.4) · (1 + speed/5) · lerp(1, 0.35, angle/55°) · fired · detect`

- `fired` = 3 if the enemy fired in the last 0.5 s, otherwise 1. `detect` from 9.8.
- Not visible: `D −= Δt · 0.7`.
- `D ≥ 1`: the enemy is seen. A new sighting starts the reaction timer.
- While blinded by a flash: no sight. The bot turns away, crouches and fires blindly with probability 0.2.

## 9.5 Hearing and memory

| Rule | Value |
|---|---|
| Heard if | Sound path length (8.3) ≤ radius (8.6) × `hearing` |
| Position error | Random offset up to 15 % of the path length |
| Friendly sounds | Ignored |
| Contact record | Enemy slot, last position, last velocity, time seen, time heard, seen or heard |
| Forget | 20 s after the last update |
| Sharing | A seen contact is given to teammates within 25 m after 0.8 s, as "heard" |
| Being hit | Creates a contact in the shot direction at 15 m with 5 m error |

## 9.6 Decisions

Each decision step scores every action; the highest wins. The current action gets +0.10. An action runs at least 0.75 s, except when `EvadeGrenade` or `Engage` wins.

| Symbol | Meaning |
|---|---|
| `H` | Health / 100 |
| `M` | Rounds in the weapon / capacity |
| `S` | Stress (5.3) |
| `V` | 1 if an enemy is seen now, else 0 |
| `age` | Seconds since the newest contact update |
| `[x]` | 1 if x is true, else 0 |

| Action | Score |
|---|---|
| `EvadeGrenade` | `1.5 · [live frag seen or heard within 9 m]` |
| `Engage` | `V · (0.55 + 0.25·H + 0.20·[M > 0])` |
| `TakeCover` | `[age < 5] · (0.30 + 0.40·(1 − H) + 0.30·S + 0.30·[M = 0])` |
| `Reload` | `[V = 0] · max(0.9·(1 − M)², 0.95·[M = 0])` |
| `ThrowGrenade` | `[V = 0] · [contact seen less than 4 s ago, 8 to 22 m away] · [no teammate within 8 m of it] · grenade` |
| `Investigate` | `[V = 0] · [age < 12] · (0.55 − 0.03·age)` |
| `Objective` | Mode weight from 9.9 |
| `Patrol` | `0.20` |

| Action | Behaviour |
|---|---|
| `EvadeGrenade` | Run to the nearest navmesh point without line of sight to the grenade, at least 9 m away; sprint |
| `Engage` | Aim and fire (9.7). Beyond 12 m: stop, or step sideways 1 m every 1.5 s. Below 12 m: strafe, change direction every 0.6 to 1.2 s. At a `Corner` point: lean out. |
| `TakeCover` | Choose the point with the lowest `path length + 6·[not covered from the contact direction] + 3·[seen by another contact]` within 15 m; crouch at `CoverLow`; stay 2 to 4 s, then peek |
| `Reload` | Move to cover within 5 m if one exists, reload |
| `ThrowGrenade` | Solve the throw arc to the contact position with 14 m/s or 6 m/s, check it with 8 ray segments, throw. Frag 60 %, flash 40 %, by availability; smoke only in Bomb |
| `Investigate` | Walk to the last position; slow walk for the last 6 m; check it, then look at each portal of the room for 0.8 s |
| `Patrol` | Walk to a random `Hold` point in a room not visited for the longest time, wait 2 to 6 s |

### Movement output

- Follow the landmass velocity; convert it to `move_x`, `move_y` in view space.
- Sprint only if no contact is younger than 8 s and the path ahead is longer than 10 m.
- Before a portal: aim at the far side of the opening from 3 m on; slow walk if a contact is younger than 6 s.
- Stuck (less than 0.3 m in 1.0 s while moving): jump or vault; after 2 s new path; after 4 s new goal.

### View output without a target

Priority: newest contact direction, next portal on the path, reserved point's direction, movement direction. Turn speed: 40 % of the maximum in 9.8.

## 9.7 Aiming and firing

The bot steers the barrel direction (4.6) by `look_dx/dy`.

1. Aim zone: head with probability `head`, otherwise chest; if neither is visible, any visible zone. Chosen again for each burst.
2. Target point = zone position + target velocity × (distance / muzzle speed) + drop compensation + error.
3. Error: two independent Ornstein-Uhlenbeck processes (yaw, pitch) with correlation time 0.35 s and standard deviation
   `σ = (σ_min + (σ_start − σ_min) · exp(−t_seen / settle)) · (1 + 0.012 · target angular speed in °/s) · (1 + 0.8·S) · (1.6 if not aiming, else 1)`.
4. Barrel control: critically damped spring towards the target point with `ω = 9 rad/s`, limited to the maximum turn speed.
5. Aim down sights when the distance is above 6 m.
6. Fire when all are true: reaction time has passed, angle to the target point below `max(atan(0.22 m / distance), 0.35°)`, zone ray clear, no teammate within 0.6 m of the line of fire.
7. Burst length and pause by distance:

| Distance | Automatic burst | Pause s | Semi-automatic interval s |
|---|---|---|---|
| Below 8 m | 6 to 12 | 0.15 to 0.30 | 0.17 to 0.25 |
| 8 to 20 m | 3 to 5 | 0.25 to 0.45 | 0.22 to 0.35 |
| Above 20 m | 1 to 3 | 0.35 to 0.70 | 0.35 to 0.60 |

After losing sight: keep aiming at the last position for 1.5 s; with probability `prefire` fire one burst.

## 9.8 Difficulty

| Value | Recruit | Regular | Veteran | Elite |
|---|---|---|---|---|
| Reaction time, mean ms (standard deviation 25 %, minimum 60 % of mean) | 650 | 420 | 300 | 220 |
| `σ_start` ° | 6.0 | 4.0 | 2.6 | 1.6 |
| `σ_min` ° | 1.60 | 0.90 | 0.50 | 0.28 |
| `settle` s | 0.90 | 0.60 | 0.42 | 0.30 |
| Maximum turn speed °/s | 180 | 260 | 360 | 480 |
| `detect` | 0.6 | 1.0 | 1.4 | 1.8 |
| `hearing` | 0.7 | 1.0 | 1.2 | 1.4 |
| `head` | 0.05 | 0.10 | 0.20 | 0.35 |
| `grenade` | 0.15 | 0.40 | 0.60 | 0.70 |
| `prefire` | 0.0 | 0.1 | 0.3 | 0.5 |
| Uses lean and `Corner` points | no | yes | yes | yes |
| Uses `TakeCover` | below 30 HP only | yes | yes | yes |

Default: Regular. "Mixed" gives each bot a random level with weights 25, 40, 25, 10 %.

### Expected hit rates, used as acceptance values

Standing target of 1.80 m, open line of sight, `ar556`, first 3 s after detection, 200 runs.

| Distance | Recruit | Regular | Veteran | Elite |
|---|---|---|---|---|
| 10 m | 20–40 % | 35–55 % | 50–70 % | 65–90 % |
| 30 m | 4–14 % | 12–26 % | 25–45 % | 45–70 % |

If a run is outside its range, `σ_min` and `σ_start` of that level are changed until it fits; no other value changes.

## 9.9 Mode behaviour

| Mode | `Objective` weight | Goal |
|---|---|---|
| Team Deathmatch | 0.30 | Move to the room with the most enemy contacts of the team; otherwise the enemy spawn room |
| Free-for-all, Gun Game | 0.25 | Random `ffa` room, weighted by distance |
| Bomb, attack, bomb not planted | 0.60 | The coordinator picks one site per round (random 50/50) and an arrival time of 25 to 60 s. All bots gather one room before the site, enter together within 2 s. The carrier plants; the others take `Hold` points of the site |
| Bomb, attack, planted | 0.60 | Hold points with a view of the bomb |
| Bomb, defence, not planted | 0.55 | Split as evenly as possible over both sites, extra bot to site A; hold. If a site has a seen contact: half of the other group rotates |
| Bomb, defence, planted | 0.75; 1.2 if fewer than 15 s remain | All go to the bomb; one defuses when no enemy is seen, the others cover. If the remaining time is below path time + 7 s: leave the blast radius |
| Zombies | 0.50 | Stay within 8 m of the nearest human; revive downed players (weight 1.3) when fewer than 4 zombies are within 5 m; repair windows between rounds; bots buy nothing except ammunition when below 2 magazines |

Smoke in Bomb: the first attacking bot with smoke throws it at the site's most used portal before entering.

## 9.10 Loadouts and names

- Primary weapon by weight: `ar556` 25, `ak762` 25, `smg9` 15, `smg45` 15, `sg12` 10, `dmr762` 6, `bolt762` 4. Secondary by equal chance. Grenades: two different types at random.
- 64 names in `bots.ron`, one-word call signs. The roster marks bots with "BOT".

## 9.11 Filling slots

- `bot_fill = n`: the server keeps `humans + bots = n` by adding or removing bots.
- A joining human replaces the lowest-scoring bot of the team with fewer humans.
- Team sizes never differ by more than 1.
- Default values per mode: chapter 10. Range 0 to 16.

## 9.12 Debugging

Console command `ai_debug <slot>` draws in development builds: view cone, contacts, path, reserved point, scores of all actions, aim error.
