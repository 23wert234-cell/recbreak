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
| Above 3.0 m | `(height − 3.0) · 25` |

## 4.3 Movement step

`step_move` runs once per tick in this order:

1. If a vault is active, advance it (section 4.5) and return.
2. Stance: move `stance_t` towards 1 (crouched) or 0 (standing) by `dt / 0.30`. Standing up requires a clear shape cast to full height; otherwise stay crouched. Capsule height is `lerp(1.80, 1.20, stance_t)`.
3. Ground check: shape cast 0.05 m down, plus 0.20 m if grounded in the previous tick. Grounded if the hit normal is within 46° of up and vertical speed is at most 0.5 m/s.
4. Wish direction from `move_x`, `move_y` and view yaw. Wish speed = table speed × all factors.
5. Horizontal velocity moves towards the wish velocity: by `18·dt` if speeding up, `22·dt` if slowing down or no input, `2·dt` in air.
6. On ground, project the velocity onto the ground plane. In air, add gravity.
7. `JUMP` edge: if a vault is possible, start it; else if grounded, not crouched and `stance_t = 0`, set vertical speed to 2.9 m/s.
8. `move_and_slide` with skin width 0.01 m and at most 4 iterations.
9. Step up: if blocked by a surface steeper than 46° while grounded, retry the move from 0.35 m higher and cast down; accept if it ends on walkable ground and moved further horizontally.
10. Ground snap: if grounded before and not jumping, cast 0.20 m down and move to the ground.
11. Update stamina, sprint state and fall damage, then quantise.

Sprinting stops when the player fires, aims, reloads, throws or crouches, and restarts only on a new press of `SPRINT`. The weapon can fire 0.20 s after sprinting ends.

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
| Detection | Player moves forward; box cast 0.55 m ahead between 0.40 m and 1.25 m height hits; from above, the top is found by a downward cast |
| Obstacle height | 0.45 m to 1.25 m above the player's feet |
| Obstacle depth to vault across | Up to 0.70 m; deeper obstacles are climbed onto instead |
| Landing check | Standing or crouched capsule fits at the target |
| Duration | 0.55 s for vault, 0.65 s for climb |
| Path | Quadratic Bézier: start, point 0.25 m above the top edge, target. Horizontal progress linear in time |
| Exit speed | 2.0 m/s forward |
| During a vault | No firing, aiming, reloading or leaning. Look input works. |

## 4.6 Free aim

The view and the barrel are separate directions. The player's mouse moves the barrel first and the view follows. All angles in degrees.

`AimState { view_yaw, view_pitch, off_yaw, off_pitch }`; barrel direction = view + offset + sway + recoil.

| Value | Hip | Aiming |
|---|---|---|
| Offset limit (yaw, pitch) `L` | 9.0, 6.0 | 2.0, 1.5 |
| View follow rate `k` | 1.5 per second | 6.0 per second |
| Rotation pivot of the weapon | Shoulder point | Camera position |

Limits and rate are interpolated with `ads_t`. `step_aim(state, delta, dt)`:

1. `off += delta`
2. `e = length(off.x / L.x, off.y / L.y)`. If `e > 1`: `clamped = off / e`; `view += off − clamped`; `off = clamped`.
3. `s = 1 − exp(−k · dt)`; `view += off · s`; `off −= off · s`. The barrel direction does not change in this step.
4. `view_pitch` is limited to −80..+80. Barrel pitch is limited to −85..+85.

| Sway | Formula |
|---|---|
| Pattern | `yaw = A · (sin(2π·0.31·t + p0) + 0.5·sin(2π·0.83·t + p1))`, `pitch = A · (sin(2π·0.27·t + p2) + 0.5·sin(2π·0.71·t + p3))`; `t` = tick time, `p0..p3` seeded by slot |
| Base amplitude `A` | 0.35° hip, 0.12° aiming |
| Multipliers | Crouched and still ×0.6; moving ×(1 + speed/2.6); stamina below 30 ×(1 + (30 − stamina)/20); stress ×(1 + stress) |

| Weapon near walls | Decision |
|---|---|
| Check | Sphere cast (radius 0.04 m) from the shoulder point along the barrel for the weapon's length |
| Retraction | The weapon moves back by the blocked length, up to 0.25 m |
| Blocked more than 0.25 m | The weapon tilts up 60° over 0.15 s and cannot fire |

There is no crosshair, no hit marker and no aim assist.

## 4.7 Camera placement

The view camera is computed every rendered frame, after simulation interpolation.

1. Start from the interpolated `MotorState` and the latest predicted `AimState`.
2. Apply mouse input that has not been consumed by a tick yet by running `step_aim` with the pending delta. This removes tick latency from looking.
3. Position = body position + camera height + forward offset + lean offset + motion offset (4.8).
4. Rotation = view yaw, view pitch, then roll from lean, then motion rotation (4.8).
5. The weapon and arms are rendered in the same scene with the same lens as the world. No separate weapon camera.
6. The player's own body is rendered without head and neck geometry.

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
