# 10 — PvP modes

Crate: `ufg_modes`, server only except `MatchState`. Data: `modes.ron`. Tasks: `MODE-*`.

## 10.1 Shared structure

```rust
pub struct MatchState {
    pub mode: ModeId,
    pub phase: Phase,           // Waiting, Freeze, Live, RoundEnd, MatchEnd
    pub phase_end: u32,         // tick
    pub round: u8,
    pub score: [u16; 2],        // teams; unused in FFA and Gun Game
    pub winner: Winner,         // None, Team(u8), Slot(u8), Draw
}
```

Each mode implements one trait. No mode-specific code exists outside its own module.

```rust
pub trait GameMode: Send + Sync {
    fn settings(&self) -> &ModeSettings;
    fn on_phase_end(&mut self, ctx: &mut ModeCtx);
    fn on_tick(&mut self, ctx: &mut ModeCtx);
    fn on_kill(&mut self, ctx: &mut ModeCtx, kill: &KillEvent);
    fn on_slot_change(&mut self, ctx: &mut ModeCtx, slot: Slot);
    fn respawn(&self, ctx: &ModeCtx, slot: Slot) -> RespawnRule;
}
```

```rust
pub struct ModeSettings {                       // one record per mode in modes.ron
    pub id: ModeId, pub teams: u8, pub fill: u8, pub max_players: u8, pub win_score: u16,
    pub time_limit: u32, pub respawn: u32, pub protection: u32,     // ticks
    pub free_loadout: bool, pub friendly_fire: bool, pub regeneration: bool,
}
pub enum RespawnRule { After(u32), NextRound, Never }               // ticks after death
pub struct ModeCtx<'a> {
    pub tick: u32, pub match_seed: u64, pub map: &'a MapBin,
    pub state: &'a mut MatchState,
    pub roster: &'a mut [RosterEntry; 16],
    pub bodies: &'a [BodyView; 16],                                 // read only
    pub out: &'a mut Vec<ModeCommand>,                              // executed after the call, in order
}
pub struct BodyView { pub used: bool, pub bot: bool, pub team: u8, pub alive: bool, pub pos: [f32; 3], pub input: Buttons, pub room: u8 }
pub struct KillEvent { pub killer: u8, pub victim: u8, pub weapon: u8, pub headshot: bool, pub tick: u32 } // killer 255 = none
pub enum ModeCommand {
    Spawn { slot: u8, point: u16 }, SetLoadout { slot: u8, loadout: Loadout }, Kill { slot: u8 },
    Explosion { kind: u8, pos: [f32; 3] }, Event(ModeEvent), ResetRound,
}
pub enum ModeEvent {
    PhaseChanged, RoundWon { team: u8 }, BombPickedUp { slot: u8 }, BombDropped, PlantStarted { slot: u8 }, Planted { site: u8 },
    DefuseStarted { slot: u8 }, Defused { slot: u8 }, Exploded, GunLevel { slot: u8, level: u8 },
    ZombieRound { round: u16 }, Points { slot: u8, change: i16 }, Purchased { slot: u8, object: u8 }, Denied { slot: u8 },
    PowerOn, PlayerDown { slot: u8 }, Revived { slot: u8 }, Board { entry: u8, boards: u8 },
}
```

A mode never touches the ECS world. It reads `ModeCtx` and writes `state`, `roster` and `out`. `MatchState::phase_end` is `u32::MAX` when a phase has no fixed end.

| Setting | TDM | FFA | Gun Game | Bomb |
|---|---|---|---|---|
| ID | `tdm` | `ffa` | `gun` | `bomb` |
| Teams | 2 | none | none | 2 |
| Default players incl. bots | 12 | 10 | 10 | 10 |
| Maximum | 16 | 16 | 16 | 16 |
| Win | 75 kills | 25 kills | Finish level 11 | 7 rounds |
| Time limit | 10 min | 10 min | 12 min | 120 s per round |
| Respawn | 4 s | 3 s | 2 s | none in a round |
| Spawn protection | 1.5 s | 1.5 s | 1.5 s | none |
| Loadout | free | free | fixed by level | free |
| Friendly fire | off | — | — | on |
| Health regeneration | on | on | on | off |

| Phase | Duration |
|---|---|
| `Waiting` | Until one human has sent `MapReady`, plus 5 s |
| `Freeze` | 5 s at match start; Bomb: 8 s per round, 15 s in rounds 1 and 7. Look, switch and change loadout; no movement, no firing |
| `Live` | Mode rule |
| `RoundEnd` | 6 s, players can move and shoot, no score |
| `MatchEnd` | 15 s: result screen and map vote, then the next match |

Spawn protection ends early when the player fires or throws.

### Scoring in the roster

Kill: +1 kill. Own death: +1 death. Suicide: −1 kill. Team kill: −1 kill. Order: kills, then fewer deaths, then lower slot number.

### Draws

Equal score at the time limit is a draw in TDM. In FFA and Gun Game the winner is the first by roster order.

## 10.2 Spawn choice

Score each candidate point, take the highest:

`min(d, 40)/40 − 1.0·[an enemy has line of sight] − 0.5·[an enemy is in the same or a neighbouring room] + 0.3·[TDM: a teammate is within 15 m] − 0.4·[used in the last 5 s] + random(0, 0.05)`

`d` is the distance to the nearest living enemy in metres, 40 if there is none. Two rooms are neighbours ("border") if a portal connects them. "Line of sight" is a free ray from the enemy's camera position to 1.6 m above the point, against `World` and closed doors. `random` uses the stream `SPAWN`, one draw per candidate in order. Equal scores: the lower index.

| Mode | Candidate points |
|---|---|
| TDM, match start | Own spawn room |
| TDM, respawn | Own spawn room and all `ffa` rooms that border it |
| FFA, Gun Game | All `ffa` rooms |
| Bomb | Own spawn room by role; the line-of-sight terms are not used |

TDM swap: when 3 or more living enemies are in a team's spawn room or its neighbours, both teams swap spawn rooms. At most one swap per 20 s.

## 10.3 Gun Game

| Level | Weapon | Kills needed |
|---|---|---|
| 1 | `ar556` | 2 |
| 2 | `ak762` | 2 |
| 3 | `smg9` | 2 |
| 4 | `smg45` | 2 |
| 5 | `sg12` | 2 |
| 6 | `dmr762` | 2 |
| 7 | `bolt762` | 2 |
| 8 | `r357` | 2 |
| 9 | `p45` | 2 |
| 10 | `p9` | 2 |
| 11 | Knife | 1 |

- The player holds only the level's weapon and the knife, no grenades. Spare magazines refill on every level change.
- A knife kill moves the attacker up one level and the victim down one level, not below 1.
- The new weapon is in hand 0.4 s after the kill, fully loaded.
- Sight: `dot` where available.

## 10.4 Bomb

| Rule | Value |
|---|---|
| Teams | Attack and defence. Team A attacks in rounds 1 to 6, Team B in rounds 7 to 12 |
| Win | First to 7 rounds. At 6:6 a 13th round decides; its sides are random |
| Round won by attack | Bomb explodes, or all defenders are dead |
| Round won by defence | Time runs out without a plant, bomb defused, or all attackers are dead with no bomb planted |
| All attackers dead after the plant | The round continues until defuse or explosion |
| Bomb carrier | Random attacker, humans first. Dies: bomb drops at the position; any attacker picks it up by walking within 0.8 m |
| Dropping the bomb | Hold `USE` 0.5 s outside a plant volume |
| Plant | Hold `USE` 4.0 s inside a plant volume, on the ground, without moving. Release cancels |
| Fuse | 40 s |
| Defuse | Hold `USE` 7.0 s within 1.2 m of the bomb. Release cancels and resets |
| Explosion | 500 damage up to 14 m, linear to 0 at 22 m, ignores walls |
| Beeps | Every 1.0 s; every 0.5 s in the last 15 s; every 0.2 s in the last 5 s |
| Dead players | Watch a living teammate's body camera; `FIRE` switches to the next one. No living teammate: static image until the round ends |

```rust
pub struct BombState {
    pub phase: BombPhase,   // Carried, Dropped, Planting, Planted, Defusing, Defused, Exploded
    pub carrier: u8,        // slot, 255 = none
    pub pos: [i32; 3],      // 1/1024 m
    pub site: u8,           // 0 = A, 1 = B, 255 = none
    pub end: u32,           // tick of explosion, plant end or defuse end
}
```

## 10.5 Death and respawn view (TDM, FFA, Gun Game)

0 to 1.0 s: the camera falls (4.8). Then 0.3 s fade to a static image with the text "SIGNAL LOST", the killer's name and weapon, and the respawn countdown. The loadout overlay can be opened. Respawn is automatic.

## 10.6 Vote and rotation

- The server config has a rotation list of `(mode, map)` pairs. At `MatchEnd` the next 3 different entries are offered.
- Every human has one vote and can change it. Most votes win; a tie or no vote takes the first entry.
- Offline and hosted games: the host can also choose directly from the pause menu.

## 10.7 Leaving and joining

- Joining during `Live`: spawn after the mode's respawn time. In Bomb: at the next round.
- No human left on a dedicated server: the match is reset to `Waiting` after 10 s and bots stop simulating.
