# 03 — Netcode

Crate: `ufg_net`. Library: `lightyear` 0.31. Tasks: `NET-*`.

## 3.1 Model

| Topic | Decision |
|---|---|
| Authority | The server decides everything except look direction |
| Own player | Predicted on the client at 64 Hz with rollback |
| Everyone and everything else | Interpolated |
| Shooting | Server-side projectiles with lag compensation |
| Transport | UDP with netcode.io encryption, one transport for all situations |
| Default port | 27500 UDP |
| Protocol ID | First 8 bytes of `blake3("ufg" ‖ crate version ‖ PROTOCOL_REV)`. `PROTOCOL_REV: u32` increases with every change in this chapter's types. |

## 3.2 Input

One `PlayerInput` per tick through lightyear's native input plugin (`ActionState<PlayerInput>` on the Body entity).

```rust
pub struct PlayerInput {
    pub move_x: i8,        // -127..=127, right positive
    pub move_y: i8,        // -127..=127, forward positive
    pub look_dx: i16,      // units of 0.005 degrees, right positive
    pub look_dy: i16,      // units of 0.005 degrees, up positive
    pub buttons: Buttons,  // u16 bit flags, level state, not edges
    pub select: u8,        // 0 none, 1 primary, 2 secondary, 3 knife, 4 grenade A, 5 grenade B
}
```

`Buttons` bits in order: `FIRE, ADS, RELOAD, JUMP, CROUCH, SPRINT, WALK, LEAN_L, LEAN_R, USE, MELEE, FIRE_MODE, MAG_CHECK, LIGHT`.

| Rule | Decision |
|---|---|
| Edges | The simulation compares with `PrevButtons`, a predicted component |
| Toggle options (crouch, aim, lean) | Resolved on the client before the struct is built |
| Mouse remainder | The rounding error of `look_dx/dy` is carried into the next tick |
| Packet redundancy | 8 ticks |
| Missing input on the server | Repeat the last input for up to 8 ticks with `look_dx/dy = 0`, then use a neutral input |
| `InputConfig::lag_compensation` | `true` |

## 3.3 Entities and components

"Owner" is the controlling client. P = predicted, I = interpolated, R = replicated on change only.

| Entity | Component | Fields | To | Mode |
|---|---|---|---|---|
| Body (one per slot, reused on respawn) | `MotorState` | position `[i32;3]` in 1/1024 m, velocity `[i16;3]` in 1/256 m/s, stance `u8`, stance_t `u8`, lean `i8`, flags `u8` (grounded, sprinting, vaulting), vault_t `u8`, vault_id `u16` | all | owner P, others I |
| | `AimState` | view_yaw `u16`, view_pitch `i16`, off_yaw `i16`, off_pitch `i16`; unit 360/65536 degrees | all | owner P, others I |
| | `BodyWeapon` | weapon `u8`, action `u8`, action_start tick `u32`, shot_seq `u8`, ads_t `u8`, flags `u8` (light on) | all | owner P, others R |
| | `Life` | `Alive`, `Downed { until }`, `Dead { since, killer: u8 }` | all | R |
| Private (one per human slot) | `Vitals` | hp `u8`, stamina `u16`, last_damage tick `u32`, last_exertion tick `u32` | owner | P |
| | `WeaponState`, `Inventory`, `RecoilState`, `PrevButtons` | Chapter 05 | owner | P |
| | `Stress` | value `u8`, blind_until tick `u32`, blind_strength `u8` | owner | R |
| Slot (16 fixed) | `RosterEntry` | name (24 bytes max), team `u8`, is_bot, kills, deaths, score, ping_ms `u16` | all | R |
| Match | `MatchState` | Chapter 10 | all | R |
| Grenade | `GrenadeState` | kind `u8`, position, rotation (smallest three, 32 bit), fuse_end tick | all | I |
| Door | `DoorState` | open, dir | all | R |
| Bomb | `BombState` | Chapter 10 | all | R |
| Zombie | `ZombieState` | kind `u8`, position `[i32;3]` in 1/1024 m, yaw `u8`, anim `u8`, speed `u8`, flags `u8` | all | I |
| Ward object | `ObjectState` | state `u8`, progress `u8`, user slot `u8` | all | R |

Body and Private of a slot are linked by `PrivateOf(Entity)`. Body, Slot and Match entities exist for the whole match.

**Quantised simulation:** at the end of every tick both client and server write the result back through the quantised types above, so both continue from identical values. Trigonometry and exponentials in `ufg_sim` use the `libm` crate, never the platform math library.

## 3.4 Prediction, rollback, interpolation

| Setting | Value |
|---|---|
| Rollback policy | State: `Check`. Input: `Disabled`. `max_rollback_ticks` 20 |
| Rollback condition | Position error > 0.02 m, velocity error > 0.1 m/s, any angle error > 0.02°, or any difference in a discrete field |
| Input delay | Minimum 0, maximum before prediction 0, `maximum_predicted_ticks` 16 |
| Visual correction | Position and angle error decays with a half-life of 50 ms; errors above 1.5 m snap |
| Interpolation | `min_delay` 0, `send_interval_ratio` 2.0 (62.5 ms at 32 Hz) |
| Render between ticks | Own player: frame interpolation of the last two predicted ticks. View angles: section 4.7. |
| Extrapolation | None. Missing snapshots hold the last pose. |

## 3.5 Lag compensation

1. `History` stores for every living Body, each tick, the 15 hitbox capsules (chapter 05) and a bounding sphere, in a ring buffer of 32 ticks.
2. A shot from a human fired at tick `T` gets `delay = min(interpolation delay reported with the input, 16 ticks)`, including the sub-tick fraction. Bots get 0.
3. The projectile keeps this `delay` for its whole flight. In tick `N` its segment is tested against player hitboxes interpolated at time `N − delay`.
4. World geometry and doors are tested in the present.
5. The shooter's own Body is excluded. Dead bodies are excluded.
6. Zombies use the same history with 1 capsule for the body and 1 sphere for the head.

## 3.6 Channels and messages

| Channel | Mode | Priority |
|---|---|---|
| `Control` | Ordered reliable | 10 |
| `Events` | Unordered reliable | 5 |
| `Fx` | Unordered unreliable | 1 |

| Message | Direction | Channel | Fields |
|---|---|---|---|
| `JoinRequest` | C→S | Control | name, password hash (blake3, optional), data hash, preferred team |
| `Welcome` | S→C | Control | slot, match_seed, map ID, mode ID, tick rate, server name |
| `Rejected` | S→C | Control | `WrongPassword`, `Full`, `Banned`, `DataMismatch`, `BadName` |
| `MapReady` | C→S | Control | — |
| `SelectLoadout` | C→S | Control | Loadout (chapter 05) |
| `RequestTeam` | C→S | Control | team |
| `Vote` | C→S | Control | map choice index |
| `Admin` | C→S | Control | command text |
| `AdminReply` | S→C | Control | text |
| `ShotFx` | S→C, not to the shooter | Fx | shooter slot, shot_seq, direction (octahedral, 32 bit), delay-free tick |
| `HitFx` | S→C | Fx | victim slot or zombie ID, hitbox `u8`, direction |
| `DamageTaken` | S→C victim | Events | amount, direction, kind |
| `Killed` | S→C | Events | killer slot, victim slot, weapon, headshot, direction, force |
| `Explosion` | S→C | Events | kind, position |
| `ModeEvent` | S→C | Events | enum of chapters 10 and 11 |

Bullets from other players are drawn by each client from `ShotFx`: the client runs the same ballistic function without damage to place tracers and impacts. The shooter's own shots are drawn from prediction.

## 3.7 Connection sequence

| Step | Actor | Action | Timeout |
|---|---|---|---|
| 1 | Client | Obtain a connect token: from the master server, or built locally with the zero key for `open` servers (chapter 14) | 5 s |
| 2 | Client | netcode.io handshake | 5 s |
| 3 | Client | Send `JoinRequest` | |
| 4 | Server | Check ban list, password, data hash, name; assign the lowest free slot, replacing the lowest-scoring bot if none is free; reply `Welcome` or `Rejected` and disconnect | 5 s after connect, then disconnect |
| 5 | Client | Load the map, send `MapReady` | 60 s, then disconnect |
| 6 | Server | Start replication to this client, spawn by mode rules | |

Connection loss: a client that receives nothing for 3 s shows "Connection problem"; after 10 s it returns to the menu. The server drops a client after 10 s of silence and gives the slot to a bot in the same tick. The bot inherits team, score and position.

Names: 1 to 24 bytes UTF-8, control characters rejected, trimmed, duplicates get the suffix ` (2)`, ` (3)` and so on.

## 3.8 Server validation

| Input | Check |
|---|---|
| Move vector | Length clamped to 1 |
| Everything time-based (fire rate, reload, throw) | Runs only from server state; the client cannot request an outcome |
| Input tick | Ignored if older than the current tick or more than 32 ticks ahead |
| Messages | At most 20 `Control` messages per second per client, then disconnect |
| Malformed data | Disconnect, log the address |

All enemy positions are sent to every client. There is no visibility-based filtering.

## 3.9 Bandwidth and CPU limits

| Measure | Limit |
|---|---|
| Download per client, 16 players in combat | 256 kbit/s average, 400 kbit/s peak over 1 s |
| Download per client, Zombies with 24 enemies | 256 kbit/s average |
| Upload per client | 80 kbit/s |
| Server tick, 16 slots with 15 bots, Ryzen 5 2600, one core | 3.0 ms average, 8.0 ms 99th percentile |
| Server memory | 400 MB |

## 3.10 Network test conditions

Built into both Apps through lightyear's link conditioner, set with `--net-sim <profile>`.

| Profile | One-way delay | Jitter | Loss |
|---|---|---|---|
| `lan` | 1 ms | 0 | 0 % |
| `good` | 20 ms | 3 ms | 0.5 % |
| `average` | 45 ms | 10 ms | 1 % |
| `bad` | 100 ms | 25 ms | 4 % |
