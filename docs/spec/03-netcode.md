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
| Protocol ID | First 8 bytes of `blake3("ufg" ‖ crate version ‖ PROTOCOL_REV)`. `PROTOCOL_REV: u32` increases with every change in this chapter's types; it is hashed in little-endian. |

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

`PlayerInput` and `Buttons` live in `ufg_core::input`. `Buttons` is `pub struct Buttons(pub u16)` with one constant per bit and the methods `has`, `set`, `clear`.

`Buttons` bits in order, from bit 0: `FIRE, ADS, RELOAD, JUMP, CROUCH, SPRINT, WALK, LEAN_L, LEAN_R, USE, MELEE, FIRE_MODE, MAG_CHECK, LIGHT`.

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
| | `MoveMemory`, `VaultPath` | See below | owner | P |
| | `Stress` | value `u8`, blind_until tick `u32`, blind_strength `u8` | owner | R |
| Slot (16 fixed) | `RosterEntry` | name (24 bytes max), team `u8`, is_bot, kills, deaths, score, ping_ms `u16` | all | R |
| Match | `MatchState` | Chapter 10 | all | R |
| Grenade | `GrenadeState` | kind `u8`, position, rotation (smallest three, 32 bit), fuse_end tick | all | I |
| Door | `DoorState` | open, dir | all | R |
| Bomb | `BombState` | Chapter 10 | all | R |
| Zombie | `ZombieState` | kind `u8`, position `[i32;3]` in 1/1024 m, yaw `u8`, anim `u8`, speed `u8`, flags `u8` | all | I |
| Ward object | `ObjectState` | state `u8`, progress `u8`, user slot `u8` | all | R |

Body and Private of a slot are linked by `PrivateOf(Entity)`. Body, Slot and Match entities exist for the whole match.

### Component types

These types live in `ufg_core::state`. `ufg_sim` works on them directly; `ufg_net` only registers them.

```rust
pub struct MotorState {
    pub pos: [i32; 3],     // 1/1024 m, bottom centre of the capsule
    pub vel: [i16; 3],     // 1/256 m/s
    pub stance: u8,        // wanted stance: 0 standing, 1 crouched
    pub stance_t: u8,      // 1/255, 0 standing, 255 crouched
    pub lean: i8,          // 1/127
    pub flags: u8,         // bit 0 grounded, 1 sprinting, 2 vaulting, 3 climbing
    pub vault_t: u8,       // 1/255
    pub vault_id: u16,     // index in MapBin::colliders, 65535 = none
}
pub struct AimState { pub view_yaw: u16, pub view_pitch: i16, pub off_yaw: i16, pub off_pitch: i16 } // 360/65536 degrees
pub struct BodyWeapon {
    pub weapon: u8,        // weapon index; 11 = grenade in hand
    pub action: u8,        // Action
    pub action_start: u32, // tick
    pub shot_seq: u8,      // +1 per shot, wraps
    pub ads_t: u8,         // 1/255
    pub flags: u8,         // bit 0 light on, 1 blocked
}
pub enum Life { Alive, Downed { until: u32 }, Dead { since: u32, killer: u8 } }
pub struct Vitals { pub hp: u8, pub stamina: u16, pub last_damage: u32, pub last_exertion: u32 } // stamina in 1/256
pub struct MoveMemory { pub fall_top_y: i32, pub sprint_released: bool, pub sprint_end: u32 }     // fall_top_y in 1/1024 m
pub struct VaultPath { pub start: [i32; 3], pub top_y: i32, pub target: [i32; 3] }                // 1/1024 m
pub struct PrevButtons(pub Buttons);
pub struct Stress { pub value: u8, pub blind_until: u32, pub blind_strength: u8 }                 // both values 1/255
pub struct RosterEntry { pub used: bool, pub name: ArrayString<24>, pub team: u8, pub is_bot: bool, pub kills: u16, pub deaths: u16, pub score: i32, pub ping_ms: u16 }
pub struct GrenadeState { pub kind: u8, pub thrower: u8, pub pos: [i32; 3], pub rot: u32, pub fuse_end: u32 } // rot: smallest three, 2 + 3·10 bits; omitted index in bits 31..30 (ties first), other signed ten-bit components in x/y/z/w order at bit offset 10 * stored slot (bits 0..29); quantize to nearest integer; before packing flip all components if the selected omitted component is negative (restoring it as positive must not change the rotation), then restore omitted magnitude sqrt(max(0, 1 - sum of stored squares)) and normalize
pub struct ZombieState {
    pub kind: u8,          // Walker 0, Jogger 1, Sprinter 2, Brute 3
    pub pos: [i32; 3],     // 1/1024 m
    pub yaw: u8,           // 360/256 degrees
    pub anim: u8,          // row in the zombie clip table of 7.2, clip by clip from 0
    pub speed: u8,         // 1/32 m/s
    pub flags: u8,         // bit 0 entering, 1 charging
}
pub struct ObjectState { pub state: u8, pub progress: u8, pub user: u8 } // state: 0 off, 1 usable, 2 used; windows: boards 0 to 6; progress 1/255; user slot, 255 = none
pub struct DoorState { pub open: bool, pub dir: i8, pub changed: u32 } // dir: +1 opens towards the positive axis, −1 the other way; changed = tick
```

`WeaponState`, `Inventory` and `RecoilState` are defined in 5.3 and 5.4, `MatchState` and `BombState` in chapter 10.

Values that move in small steps (`stance_t`, `ads_t`, `lean`, `vault_t`) advance by `round(255 · dt / duration)`, for `lean` `round(127 · dt / duration)`, at least 1, and are limited to their range.

**Quantised simulation:** at the end of every tick both client and server write the result back through the quantised types above, so both continue from identical values. Trigonometry and exponentials in `ufg_sim` use the `libm` crate, never the platform math library.

## 3.4 Prediction, rollback, interpolation

| Setting | Value |
|---|---|
| Rollback policy | State: `Check`. Input: `Disabled`. `max_rollback_ticks` 20 |
| Rollback condition | Position error > 0.02 m, velocity error > 0.1 m/s, any angle error > 0.02°, or any difference in a discrete field |
| Input delay | Minimum 0, maximum before prediction 0, `maximum_predicted_ticks` 16 |
| Visual correction | Position and angle error decays with a half-life of 50 ms; errors above 1.5 m snap |
| Interpolation | `min_delay` 0, `send_interval_ratio` 2.0 (62.5 ms at 64 Hz) |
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

```rust
pub struct JoinRequest { pub name: String, pub password_hash: Option<[u8; 32]>, pub data_hash: [u8; 32], pub team: u8 }
pub struct Welcome { pub slot: u8, pub match_seed: u64, pub map: String, pub mode: ModeId, pub tick_rate: u8, pub server_name: String }
pub enum Rejected { WrongPassword, Full, Banned, DataMismatch, BadName }
pub struct MapReady;
pub struct SelectLoadout(pub Loadout);
pub struct RequestTeam(pub u8);
pub struct Vote(pub u8);
pub struct Admin(pub String);
pub struct AdminReply(pub String);
pub struct ShotFx { pub slot: u8, pub shot_seq: u8, pub dir: u32, pub tick: u32 }
pub struct HitFx { pub victim: u8, pub zombie: u32, pub hitbox: u8, pub dir: u32 }          // victim 255 = zombie
pub struct DamageTaken { pub amount: u8, pub dir: u32, pub kind: u8 }                       // kind: bullet 0, explosion 1, melee 2, fall 3, zombie 4
pub struct Killed { pub killer: u8, pub victim: u8, pub weapon: u8, pub headshot: bool, pub dir: u32, pub force: u16 } // force in N·s (7.6)
pub struct Explosion { pub kind: u8, pub pos: [i32; 3] }                                    // frag 0, flash 1, smoke 2, bomb 3
```

`dir` is an octahedral direction with 2 × 16 bits, x in the low half. Text fields are cut to 256 bytes when received.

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
