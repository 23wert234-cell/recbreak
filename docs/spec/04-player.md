# 04 — Player

Crates: `ufg_sim` (4.1–4.6), `ufg_render` (4.7–4.8). Data: `player.ron`, `camera.ron`. Tasks: `PLR-*`.

## 4.1 Body

| Property | Value |
|---|---|
| Collision shape | Vertical capsule, radius 0.30 m |
| Height standing / crouched | 1.80 m / 1.20 m |
| Position | Bottom centre of the capsule |
| Camera height standing / crouched | 1.62 m / 1.05 m |
| Camera forward offset | 0.08 m |
| Collision layers | `World`, `Door`, `PlayerClip`, `Body`, `Zombie`, `Ragdoll`, `Debris` |
| Body against Body | Teammates and enemies block each other, except during the first 2 s after spawning |
| Player rigid body | None. Movement uses shape casts only (`MoveAndSlide` from avian). |

## 4.2 Movement values

| Value | Number |
|---|---|
| Walk (default) | 2.6 m/s |
| Slow walk (`WALK` held) | 1.3 m/s |
| Crouch | 1.2 m/s |
| Sprint | 5.0 m/s, only when `move_y > 0` and `abs(move_x) <= move_y` |
| Strafe / backward factor | 0.85 / 0.70 |
| Aiming factor | 0.60 |
| Weapon mass factor | `1 − 0.015 · max(0, mass_kg − 3)` |
| Ground acceleration / braking | 18 / 22 m/s² |
| Air acceleration | 2 m/s² |
| Gravity | 9.81 m/s² |
| Jump speed | 2.9 m/s (0.43 m) |
| Terminal fall speed | 30 m/s |
| Step height | 0.35 m |
| Maximum walkable slope | 46° |
| Ground snap distance | 0.20 m |
| Stand ↔ crouch time | 0.30 s |

| Speed rule | Decision |
|---|---|
| Which speed applies | The first that is true: crouched (`stance_t` ≥ 128), sprinting, `WALK` held, otherwise walk |
| Direction factor | With the input direction `d` of length 1: `length(d.x · 0.85, d.y · (0.70 if d.y < 0, else 1))` |
| Stick input | Speed × `min(1, length(move_x, move_y) / 127)` |
| Factors | Direction, aiming (`lerp(1, 0.60, ads_t)`) and weapon mass are multiplied |
| Sprinting | Direction factor and aiming factor are 1 |

| Stamina | Number |
|---|---|
| Range | 0 to 100 |
| Sprint cost | 8 per second |
| Jump / vault cost | 15 / 10 |
| Recovery | 12 per second, starting 1.5 s after the last exertion |
| Start sprinting | Needs 20 or more |
| Stop sprinting | At 0 |
| Jump or vault with too little stamina | Allowed; stamina goes to 0 |

| Fall height | Damage |
|---|---|
| Up to 3.0 m | 0 |
| Above 3.0 m | `(height − 3.0) · 25`, rounded up |

Fall height is the highest position since the player left the ground (`MoveMemory::fall_top_y`) minus the landing position. A vault or climb resets it.

## 4.3 Movement step

`step_move` runs once per tick in this order:

1. If a vault is active, advance it (section 4.5) and return.
2. Stance: move `stance_t` towards 1 (crouched) or 0 (standing) by `dt / 0.30`. Standing up requires a clear shape cast to full height; otherwise stay crouched. Capsule height is `lerp(1.80, 1.20, stance_t)`.
3. Ground check: shape cast 0.05 m down, plus 0.20 m if grounded in the previous tick. Grounded if the hit normal is within 46° of up and vertical speed is at most 0.5 m/s.
4. Wish direction from `move_x`, `move_y` and view yaw. Wish speed = table speed × all factors.
5. Horizontal velocity moves towards the wish velocity: by `18·dt` if speeding up, `22·dt` if slowing down or no input, `2·dt` in air.
6. On ground, project the velocity onto the ground plane. In air, add gravity.
7. `JUMP` edge: if a vault is possible, start it; else if grounded, not crouched and `stance_t = 0`, set vertical speed to 2.9 m/s.
8. `move_and_slide` with skin width 0.01 m and at most 4 iterations. While grounded, hit normals steeper than 46° are made horizontal (`y = 0`, normalised) before sliding, so nobody slides up a steep slope.
9. Step up: if blocked by a surface steeper than 46° while grounded, retry the move from 0.35 m higher and cast down; accept if it ends on walkable ground and moved further horizontally.
10. Ground snap: if grounded before and not jumping, cast 0.20 m down and move to the ground.
11. Update stamina, sprint state and fall damage, then quantise.

| Sprint rule | Decision |
|---|---|
| Starts when | `SPRINT` held, `move_y > 0`, `abs(move_x) <= move_y`, `stance_t = 0`, grounded, stamina 20 or more, weapon action `Ready` or `Reloading`, `ads_t = 0`, and `sprint_released` is true |
| Reload | Starting to sprint cancels a reload (5.3) |
| Stops when | One of the input conditions ends, stamina is 0, or the player fires, aims, reloads, throws, uses melee or crouches |
| Restart | Needs a new press: `sprint_released` becomes false when sprinting stops and true when `SPRINT` is up |
| In air | A running sprint continues |
| Weapon | Can fire and aim 0.20 s after sprinting ends (`sprint_end` + 13 ticks) |

**Slopes:** on the ground the wish speed is the speed along the surface. Walking up a 45° ramp is therefore 0.71 times as fast horizontally.

**Other Bodies:** all living Bodies of other slots are vertical capsules at their current position in the same shape casts. The client uses the last received positions.

## 4.4 Lean

| Value | Number |
|---|---|
| Input | `LEAN_L` / `LEAN_R`; both pressed = no lean |
| Range | −1 (left) to +1 (right), stored in `lean` |
| Speed | Full lean in 0.18 s |
| Camera offset at full lean | 0.32 m sideways, 0.06 m down |
| Camera roll at full lean | 14° |
| Not possible while | Sprinting, vaulting, in air |
| Wall limit | Sphere cast (radius 0.14 m) from the centre camera position to the leaned position; `lean` is limited to the free fraction |
| Hitboxes | Head, neck, chest and arms move with the lean |

## 4.5 Vault

| Value | Number |
|---|---|
| Detection | Steps below, on a press of `JUMP` with `move_y > 0` while grounded |
| Obstacle height | 0.45 m to 1.25 m above the player's feet |
| Obstacle depth to vault across | Up to 0.70 m; deeper obstacles are climbed onto instead |
| Landing check | Standing or crouched capsule fits at the target |
| Duration | 0.55 s for vault, 0.65 s for climb |
| Path | With `t` = `vault_t`: horizontal position `lerp(start, target, t)`; height `(1−t)²·start + 2t(1−t)·(top + 0.25) + t²·target`. No collision during the vault |
| Exit speed | 2.0 m/s forward |
| During a vault | No firing, aiming, reloading or leaning. Look input works. |
| Vault or climb | Depth is measured from the front face along the horizontal view direction. Vault target: 0.35 m behind the back face, at the ground there. Climb target: 0.35 m behind the front face, on top |
| Ground behind a vault | At most 1.5 m below the player's feet; otherwise neither vault nor climb is possible |
| Start and target | Stored in `VaultPath` when the vault starts. Nothing is searched again during the vault |

Detection, with `f` = horizontal view direction and heights above the player's feet. Casts test only layer `World`:

1. Box cast: box 0.50 m wide, 0.85 m high, 0.02 m deep, centre 0.825 m high, from the capsule axis along `f`, 0.85 m long. No hit: no vault. The hit gives the front face at distance `h` and `vault_id`.
2. Top: ray down at `h + 0.05 m` from 1.80 m to 0.40 m. If it starts inside a solid or hits nothing: no vault. The obstacle height must be 0.45 to 1.25 m.
3. Depth: rays down from 0.05 m above the top at `h + 0.05·k`, `k` = 1 to 15. The first `k` whose ray hits nothing within 0.15 m gives the depth `0.05·(k − 1)`, rounded to 0.05 m. No such `k`: deeper than 0.70 m, so climb.
4. Vault only: ray down at the target from the top height. The ground must be found at most 1.5 m below the feet.
5. A standing capsule raised by 0.02 m at the target must touch nothing in `World`, `Door` and `PlayerClip`. If it does, try a crouched one; the player then ends crouched and `stance` is 1.
6. A sphere cast of radius 0.20 m from the camera position to the point 0.90 m above the obstacle top, against `World` and `Door`, must be free.
7. `flags` vaulting or climbing is set, `vault_t` = 0, stamina is reduced.

## 4.6 Free aim

The view and the barrel are separate directions. The player's mouse moves the barrel first and the view follows. All angles in degrees.

`AimState { view_yaw, view_pitch, off_yaw, off_pitch }`; barrel direction = view + offset + sway + recoil.

| Value | Hip | Aiming |
|---|---|---|
| Offset limit (yaw, pitch) `L` | 9.0, 6.0 | 2.0, 1.5 |
| View follow rate `k` | 1.5 per second | 6.0 per second |
| Rotation pivot of the weapon | Shoulder point | Camera position |

No weapon in the hands (also in the sandbox until WPN-01): there is no barrel to move first, so `delta` is added to the view directly and `off` only runs out by step 3 (`step_look`). `MatchSim::armed` decides; WPN-01 sets it.

Limits and rate are interpolated with `ads_t`. `step_aim(state, delta, dt)`:

1. `off += delta`
2. `e = length(off.x / L.x, off.y / L.y)`. If `e > 1`: `clamped = off / e`; `view += off − clamped`; `off = clamped`.
3. `s = 1 − exp(−k · dt)`; `view += off · s`; `off −= off · s`. The barrel direction does not change in this step.
4. `view_pitch` is limited to −80..+80. Barrel pitch is limited to −85..+85.

| Sway | Formula |
|---|---|
| Pattern | `yaw = A · (sin(2π·0.31·t + p0) + 0.5·sin(2π·0.83·t + p1))`, `pitch = A · (sin(2π·0.27·t + p2) + 0.5·sin(2π·0.71·t + p3))`; `t` = tick time, `p0..p3` seeded by slot |
| Base amplitude `A` | 0.35° hip, 0.12° aiming |
| Multipliers | Crouch ×`lerp(1, 0.6, stance_t)`; speed ×(1 + speed/2.6); stamina below 30 ×(1 + (30 − stamina)/20); stress ×(1 + stress). `A` and the angles are computed in `f64`, `t = tick / 64` |

| Weapon near walls | Decision |
|---|---|
| Check | Sphere cast (radius 0.04 m) from the shoulder point along the barrel for the weapon's length |
| Retraction | Blocked length = `muzzle_m` − free distance. The weapon moves back by it, up to 0.25 m |
| Blocked more than 0.25 m | The weapon tilts up 60° over 0.15 s and cannot fire |

| Point | Position |
|---|---|
| Camera position (simulation) | Body position + camera height for `stance_t` + forward offset + lean offset. Without the motion of 4.8 |
| Shoulder point | Camera position + `(0.16, −0.18, 0.05)` m in a frame that has only the view yaw (right, up, back) |
| Weapon pivot | `lerp(shoulder point, camera position, smoothstep(ads_t))` |
| Muzzle | Pivot + barrel rotation · `(0, −0.04, −muzzle_m)` |
| Retraction | The muzzle moves back along the barrel by the retracted length |

| `muzzle_m` in `weapons.ron` | Value |
|---|---|
| Rifles, SMGs, shotgun, marksman, bolt | Equal to the length in 5.1 |
| `p9`, `p45`, `r357` | 0.62, 0.63, 0.68 |
| Knife, grenades | 0.45 |

The wall check uses `muzzle_m` as the weapon's length and tests `World` and `Door`.

**Quantised view follow:** in step 3 of `step_aim` the moved amount is rounded to whole units of 360/65536 degrees, added to the view and subtracted from the offset. The sum stays exact. An offset below 0.12° at the hip stays; that is accepted.

There is no crosshair, no hit marker and no aim assist.

## 4.7 Camera placement

The view camera is computed every rendered frame, after simulation interpolation.

1. Start from the interpolated `MotorState` and the latest predicted `AimState`.
2. Apply mouse input that has not been consumed by a tick yet by running `step_aim` with the pending delta. This removes tick latency from looking.
3. Position = body position + camera height + forward offset + lean offset + motion offset (4.8).
4. Rotation = view yaw, view pitch, then roll from lean, then motion rotation (4.8).
5. The weapon and arms are rendered in the same scene with the same lens as the world. No separate weapon camera.
6. The player's own body is rendered without head and neck geometry.

**Step smoothing:** when the player is grounded in two ticks in a row and the height changed by more than 0.05 m between them, the change is added with opposite sign to `step_offset`. `step_offset` is limited to ±0.35 m, decays with `exp(−dt / 0.08 s)` per rendered frame and is added to the camera height. Presentation only.

| Value | Number |
|---|---|
| Near plane | 0.03 m |
| Far plane | 250 m |

## 4.8 Body camera motion

Presentation only. Barrel direction and bullets are not affected. Every layer is multiplied by the setting `camera_motion` (0 to 1, default 1) and by `lerp(1, 0.25, ads_t)`.

| Layer | Motion |
|---|---|
| Steps | Phase advances by `distance / 1.45 m` per cycle. Vertical `−0.028·abs(sin φ)·v/2.6` m, sideways `0.016·sin φ·v/2.6` m, roll `0.6°·sin φ`, pitch `0.35°·sin 2φ`. `v` is limited to 5.0. |
| Sprint | Step values ×1.9, extra yaw `1.1°·sin φ` |
| Breathing | Pitch 0.18° at 0.25 Hz; at stamina 0: 0.6° at 0.6 Hz |
| Turn lag | Rotation passes through a critically damped spring, ω = 28 rad/s; maximum lag 2.5° |
| Mount wobble | Damped spring (ω = 46 rad/s, ζ = 0.35) driven by body acceleration; at most 1.2° and 8 mm |
| Shot | Wobble impulse of 14°/s pitch and ±8°/s roll, times weapon kick / 1.1° |
| Landing | Wobble impulse of 6 mm and 0.8° per m/s of impact speed |
| Explosion | Wobble impulse 40°/s · `sat(1 − distance / 20 m)` |
| Hit | Wobble impulse 25°/s away from the shot direction |
| Death | Camera detaches, becomes a rigid body (box 6×8×3 cm, 0.2 kg) and falls; it stays until respawn |

## 4.9 Tests in `testbox`

Every row is a test for `step_move` and `step_aim` through the input player of `ufg_testkit`, with 64 ticks per second, starting at rest with 100 stamina. "Forward" is `move_y = 127`.

<!-- table:player.tests -->
| Test | Start (x, y, z), yaw | Input, ticks | Expected |
|---|---|---|---|
| Walk | (2.5, 0, 16), 90° | Forward, 256 | Distance in the last 64 ticks 2.60 m ±1 % |
| Slow walk | same | Forward + `WALK`, 256 | 1.30 m ±1 % |
| Crouch | same | Forward + `CROUCH`, 256 | 1.20 m ±1 % |
| Sprint | same | Forward + `SPRINT`, 224 | 5.00 m ±1 %, stamina between 72 and 74 |
| Strafe | (2.5, 0, 18), 0° | `move_x = 127`, 256 | 2.21 m ±1 % |
| Backward | (23, 0, 16), 90° | `move_y = −127`, 256 | 1.82 m ±1 % |
| Diagonal | (2.5, 0, 16), 90° | `move_x = −90, move_y = 90`, 128 | Speed 2.41 m/s ±1 % |
| Jump | (10, 0, 18), 0° | `JUMP` for 1 tick, 64 | Highest point 0.45 m ±0.02, back on the ground, stamina 85 before recovery |
| Steps up | (2.5, 0, 12.5), (5.5, 0, 12.5), (8.5, 0, 12.5), 0° | Forward, 128 | z below 9.5 behind `step_010`, `step_020`, `step_035` |
| Step too high | (11.5, 0, 12.5), 0° | Forward, 128 | z stays above 11.75, y = 0 |
| Slopes | (3, 0, 35), (9, 0, 35), (15, 0, 35), 0° | Forward, 224 | Highest y at least 1.05, 2.29, 3.95 on 15°, 30°, 45° |
| Slope too steep | (21, 0, 35), 0° | Forward, 224 | Highest y below 0.30 |
| Stair | (37, 0, 29), 180° | Forward, 208 | y = 3.00 ±0.02 |
| Low beam standing | (31, 0, 11), 180° | Forward, 192 | z below 11.75 |
| Low beam crouched | same | Forward + `CROUCH`, 160 ticks, then Forward only, 32 | Still crouched while z is between 11.7 and 15.3 |
| Fall | (10, 3.0, 18), (10, 3.5, 18), (10, 4.0, 18) | none, 128 | Damage 0, 13, 25 |
| Doors | (27.5, 0, 18.5), 180° | Forward, 96 | z above 21 |

| Vault block (approach from z = 1.2 or 5.2, x = centre of the block, yaw 180°, Forward + `JUMP` at tick 8) | `vault_*` (0.5 m deep) | `climb_*` (2.0 m deep) |
|---|---|---|
| 0.40 m | No vault, no climb | No vault, no climb |
| 0.50, 1.00, 1.25 m | z = 2.85 ±0.1 and y = 0 when `vault_t` reaches 255, 37 ticks after the start | y = block height ±0.02, 43 ticks after the start |
| 1.40 m | No vault, no climb | No vault, no climb |

| Random test | Rule |
|---|---|
| No clipping | 10 000 ticks of random input per seed, 10 seeds, on `testbox` and `depot`: the capsule never overlaps a `World` solid by more than 0.02 m, never leaves all rooms, and `y` never falls below the lowest floor |
| Lean | 10 000 random positions, yaws and lean inputs on `depot`: a sphere of 0.13 m at the camera position overlaps no `World` or `Door` solid |

Aim tests, for hip and aiming, with random look input for 1000 ticks and 10 seeds:

| Test | Expected |
|---|---|
| View follow | Without input the sum `view + offset` stays exactly equal in every tick |
| Limits | `(off_yaw / L.x)² + (off_pitch / L.y)²` ≤ 1.001 |
| Input is not lost | Sum of `view + offset` changes by exactly the sum of all input, while pitch is inside its limits |
| Follow rate | Offset 8° at the hip: 8° · exp(−1.5) = 1.785° ±0.05° left after 64 ticks |
