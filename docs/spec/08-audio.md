# 08 — Audio

Crate: `ufg_audio`. Library: `bevy_seedling`. Data: `sounds.ron`. Tasks: `AUD-*`.

## 8.1 Output

| Item | Value |
|---|---|
| Sample rate | Device rate, 48 kHz preferred |
| Buffer | 512 frames |
| Channels | Stereo |
| Spatialisation | HRTF (`HrtfNode`) for the 12 most important voices, `SpatialBasicNode` for the rest. Setting "Headphones" off or level VL: `SpatialBasicNode` for all |
| Voices | 64; 32 at VL. Lowest priority is stopped first |
| Listener | Camera position and rotation |

## 8.2 Buses

```
weapons ─┐
foley ───┤
voices ──┼─ world ─ microphone ─┐
ambience ┘                      ├─ master ─ limiter (−1 dBFS)
music ──────────────────────────┤
ui ─────────────────────────────┘
```

| Bus | Processing |
|---|---|
| `microphone` | The body camera's microphone: high-pass 90 Hz, low-pass 11 kHz, soft clipping above −6 dBFS, compressor: threshold −18 dBFS, ratio 4, attack 2 ms, release 250 ms |
| `world` during a flash effect | −30 dB and low-pass 700 Hz, returning over the effect's duration |
| Volume settings | master, effects (`world`), music, ui; 0 to 100 %, squared to amplitude |
| "Microphone effect" setting | 0 to 100 %, blends the bus with its unprocessed input |

## 8.3 Propagation

The world is a graph of rooms and portals (chapter 12). Updated for each voice every 100 ms, smoothed over 80 ms.

1. Same room, or direct ray free: play from the real position, distance = straight line, no filter.
2. Otherwise run Dijkstra from the listener's room through portals, once per listener update, at most 6 portals deep. Portal cost = distance between portal centres; closed doors add 8 m.
3. Voice position = the first portal of the path as seen from the listener, distance = path length.
4. Loss per portal: −2 dB and low-pass ×0.75 (start 20 kHz). Closed door: additional −9 dB and low-pass 1.2 kHz.
5. No path within 6 portals: straight-line distance, −24 dB, low-pass 500 Hz.
6. Through a wall next to the listener (straight distance below 8 m): a second copy is not played; step 3 decides.

| Attenuation | Value |
|---|---|
| Law | Inverse distance, reference 1 m |
| Air absorption | Low-pass = `20 kHz · exp(−distance / 90 m)` |
| Speed of sound | Explosions and shots farther than 30 m start with a delay of `distance / 343 m/s` |

## 8.4 Reverb

| Item | Decision |
|---|---|
| Room class from volume and mean absorption | `small_hard`, `small_soft`, `medium_hard`, `medium_soft`, `large_hard`, `large_soft`, `outdoor` |
| Volume limits | small < 120 m³ ≤ medium < 600 m³ ≤ large |
| Fixed class | Room T12 of `tower` is `outdoor`. No other room uses this class. |
| Hard / soft | Mean absorption below / from 0.25. Absorption: concrete 0.03, brick 0.04, tile 0.02, drywall 0.10, wood 0.12, carpet 0.40, metal 0.05, glass 0.04 |
| Implementation | Two reverb buses (current and previous listener room), cross-faded over 0.4 s |
| M, H, U | `ConvolutionNode` with one impulse response per class |
| VL, L | `FreeverbNode` with room size and damping per class |
| Values | Table below. `width` 1.0 |
| Impulse responses | `ufg-cook sounds` generates them, no recordings: two independent channels of Gaussian noise (`Pcg32`, seed = row number), multiplied by `10^(−3·t / RT60)`, low-pass falling linearly from "Low-pass start" to "Low-pass end" over RT60, silence of the pre-delay in front, length RT60 + pre-delay, normalised to −20 dBFS RMS over the first 50 ms. `cooked/sounds/ir_<class>.wav` |
| Send level | −12 dB; for sounds from another room the send uses that room's class at −18 dB |

| Class | RT60 s | Pre-delay ms | Low-pass start Hz | Low-pass end Hz | Freeverb `room_size` | Freeverb `damping` |
|---|---|---|---|---|---|---|
| `small_hard` | 0.60 | 4 | 12000 | 4000 | 0.45 | 0.30 |
| `small_soft` | 0.25 | 3 | 7000 | 1500 | 0.25 | 0.75 |
| `medium_hard` | 1.30 | 12 | 11000 | 3000 | 0.65 | 0.30 |
| `medium_soft` | 0.50 | 10 | 6000 | 1200 | 0.40 | 0.70 |
| `large_hard` | 2.60 | 25 | 10000 | 2000 | 0.85 | 0.25 |
| `large_soft` | 1.00 | 20 | 6000 | 1000 | 0.60 | 0.65 |
| `outdoor` | 0.80 | 45 | 5000 | 800 | 0.35 | 0.60 |

Mean absorption of a room = area-weighted mean of floor (`Material`), ceiling and walls (`Wall`) of the room box, without doors and cover.

## 8.5 Weapon sounds

A shot is up to four layers played together.

| Layer | Content | Rule |
|---|---|---|
| `body` | Close shot | Full level at 0 m, fades out from 25 m to 60 m |
| `mech` | Action noise | Own weapon and within 6 m |
| `tail_<class>` | Decay in the shooter's room, 7 variants | Always |
| `distant` | Shot from far away | Fades in from 25 m to 60 m |

Three variations per layer, never the same twice in a row, random pitch ±2 %.

Bullets passing within 3 m of the listener play `crack` (speed above 343 m/s) or `whizz`.

## 8.6 Loudness

Peak level at 1 m on the `world` bus, and the sound path length (8.3) up to which bots hear the event.

| Event | Level dBFS | Bot hearing radius m |
|---|---|---|
| Shot: rifles, DMR, bolt, shotgun, revolver | −3 | 80 |
| Shot: SMG, pistols | −6 | 55 |
| Explosion | 0 | 100 |
| Bullet impact | −20 | 10 |
| Step: sprint | −18 | 22 |
| Step: walk | −26 | 12 |
| Step: slow walk, crouch | −38 | 4 |
| Landing, vault | −20 | 16 |
| Reload, magazine check, draw | −26 | 10 |
| Dry click, fire mode | −34 | 5 |
| Grenade pin / bounce | −26 / −22 | 9 / 14 |
| Door | −20 | 16 |
| Plant, defuse beeps | −18 | 20 |
| Bomb beep | −14 | 30 |
| Body falls | −22 | 12 |
| Zombie voices | −16 | — |

Step values are multiplied by the surface loudness factor (5.5) for the bots' radius; the level changes by `20·log10(factor)`.

## 8.7 Sound events

Every event has 3 variations unless a number is given.

| Group | Events |
|---|---|
| Weapons (per firearm) | `body`, `mech`, `distant`, `mag_out`, `mag_in`, `bolt`, `draw`, `dry`(1), `mode`(1), `aim_in`, `aim_out`; shared: `tail_*` per calibre group (rifle, pistol, shotgun), `shell_insert`, `fumble`, `casing_<concrete, tile, wood, metal, carpet>` |
| Melee | `knife_swing`, `knife_hit`, `butt_hit` |
| Impacts | `impact_<concrete, brick, drywall, tile, wood, metal, glass, plastic, carpet, dirt, flesh>`(5), `crack`(5), `whizz`(5) |
| Grenades | `pin`, `spoon`, `bounce_<hard, soft>`, `frag_body`, `frag_distant`, `flash_body`, `smoke_hiss`(1 loop) |
| Movement | `step_<concrete, tile, wood, metal, carpet, dirt, glass>_<walk, sprint, soft>`(6), `cloth`(6), `jump`, `land`, `vault` |
| Body | `breath_calm`(1 loop), `breath_tired`(1 loop), `heartbeat`(1 loop), `pain`(5), `death`(5), `ear_ring`(1) |
| World | `door_open`, `door_close`, `bomb_plant`(1), `bomb_beep`(1), `bomb_defuse`(1), `bomb_explode`(1), `ambience_<map>_<room class>`(1 loop, stereo) |
| Zombies | `z_idle`(8), `z_alert`(5), `z_attack`(5), `z_sprint`(5), `z_death`(5), `brute_roar`, `board_break`, `board_place`, `purchase`(1), `denied`(1), `power_on`(1), `round_start`(1), `round_end`(1), `revive`(1) |
| Interface | `hover`, `click`, `back`, `error`, `match_start`, `match_win`, `match_lose`, `round_win`, `round_lose` (1 each) |
| Music | `menu`(1 loop), `zombies_low`(1 loop), `zombies_high`(1 loop). No music in PvP matches |

Wind: `wind_mic` loop, level from camera rotation speed: silent below 250°/s, −20 dBFS at 700°/s.

## 8.8 Ambience

Each room class of a map has one stereo loop. The current room plays at full level; changing rooms cross-fades over 1.5 s. In `tower`, the 4 facade openings nearest to the listener also act as point sources of the `outdoor` loop at −12 dB.
