# 07 — Animation

Crate: `ufg_anim`. Data: `anims.ron`. Tasks: `ANI-*`.

## 7.1 Skeleton `hum52`

One skeleton for players, bots and zombies. 52 joints, 1.80 m tall, T-pose bind, +Y up, −Z forward.

| Group | Joints |
|---|---|
| Core (7) | root, pelvis, spine_01, spine_02, spine_03, neck, head |
| Arms (2 × 4) | clavicle, upperarm, forearm, hand |
| Fingers (2 × 14) | thumb_01–02, index_01–03, middle_01–03, ring_01–03, pinky_01–03 |
| Legs (2 × 4) | thigh, calf, foot, toe |
| Extra (1) | weapon |

Joint suffixes are `_l` and `_r`. Every vertex has at most 4 influences.

## 7.2 Clips

Clips are 30 fps, in place, without root motion. `Events` are fractions of the clip at which the named event fires.

### Third person and shared body

| ID | Length s | Loop | Events |
|---|---|---|---|
| `idle_rifle`, `idle_pistol`, `idle_knife` | 4.0 | yes | |
| `crouch_idle_rifle`, `crouch_idle_pistol` | 4.0 | yes | |
| `walk_{f,b,l,r}` | 1.00 | yes | foot_l 0.0, foot_r 0.5 |
| `crouch_walk_{f,b,l,r}` | 1.10 | yes | foot_l 0.0, foot_r 0.5 |
| `sprint_f` | 0.66 | yes | foot_l 0.0, foot_r 0.5 |
| `jump_up`, `fall`, `land` | 0.30, 0.60 loop, 0.35 | | land: foot 0.0 |
| `vault_l`, `vault_r`, `climb` | 0.55, 0.55, 0.65 | no | hand 0.2, foot 0.8 |
| `hit_{head,chest,leg_l,leg_r}` | 0.35 | no | additive |
| `downed_enter`, `downed_idle`, `revive` | 0.8, 3.0 loop, 4.0 | | |
| `plant`, `defuse` | 4.0, 7.0 | no | beep 0.25, 0.5, 0.75 |
| `death_{front,back,head}` | 1.2 | no | body 0.7. Used when no ragdoll is available |

### Weapon actions (per weapon, played on the upper body)

Lengths equal chapter 05. Every clip exists for all 10 firearms unless noted.

| ID | Events |
|---|---|
| `draw`, `holster` | ready 0.9 |
| `reload_calm`, `reload_empty_calm` | mag_out, mag_in, bolt (times from chapter 05) |
| `reload_hurried`, `reload_empty_hurried` | same |
| `reload_panicked`, `reload_empty_panicked` | same, plus fumble 0.45 |
| `mag_check` | look 0.3 |
| `fire_cycle` (`sg12`, `bolt762`) | open 0.35, close 0.75 |
| `shell_start`, `shell_insert`, `shell_end` (`sg12`) | insert 0.64 |
| `melee`, `knife_melee` | hit 0.33 |
| `throw_ready`, `throw`, `throw_under` | release 0.55 |
| `dry_fire`, `fire_mode` | click 0.2 |

Hurried and panicked clips are separate animations with the calm clip's event order; playback speed is adjusted so that the length matches the time factor in 5.3.

### Zombies

| ID | Length s | Loop |
|---|---|---|
| `z_idle`, `z_walk_a`, `z_walk_b`, `z_jog`, `z_sprint` | 4.0, 1.4, 1.6, 0.8, 0.6 | yes |
| `z_attack_a`, `z_attack_b`, `z_attack_run` | 1.0 | no |
| `z_window_enter`, `z_hatch_enter`, `z_tear_board` | 1.8, 2.2, 1.5 | no |
| `z_stagger`, `z_death_a`, `z_death_b` | 0.6, 1.2, 1.4 | no |
| `z_brute_walk`, `z_brute_charge`, `z_brute_slam` | 1.6, 0.7, 1.4 | first two |

## 7.3 Animation graph of a player

Evaluated in this order with Bevy's `AnimationGraph` (steps 1 to 3) and custom systems after it (steps 4 to 8).

| Step | Layer | Joints | Decision |
|---|---|---|---|
| 1 | Locomotion | All | Blend of the four directions by local velocity; walk and sprint blend by speed; play speed = velocity / clip speed (walk 1.6 m/s, crouch 1.1 m/s, sprint 5.0 m/s) |
| 2 | Upper body | spine_02 and above | Weapon action clip with mask; fade in 0.10 s, fade out 0.15 s |
| 3 | Additive | spine, head | Hit reactions |
| 4 | Aim | spine_01–03 | Body pitch: 20 % per spine joint of the view pitch, limited like the hitboxes (5.6) |
| 5 | Lean | spine_01–03 | 14° roll and the offsets of 5.6 |
| 6 | Weapon | weapon joint | Placed at the simulation's weapon pose: pivot, barrel direction, retraction |
| 7 | Hands | arms | Two-bone IK: right hand to `s_grip_r`, left hand to `s_grip_l`, or to `s_mag` between the events mag_out and mag_in |
| 8 | Feet | legs | Two-bone IK to the ground within 0.25 m; own character, and others closer than 10 m |

The legs turn towards the body yaw only when the difference exceeds 50° while standing still, with a 0.35 s step.

## 7.4 First person

- The same character, graph and clips as third person, without head and neck geometry. The camera position comes from the simulation (4.7), not from the skeleton.
- Weapon pose in view space: hip position `(0.11, −0.16, −0.34)` m; aiming position puts the chosen sight socket on the camera axis at 0.32 m for rifles and 0.45 m for pistols. Movement between them follows `ads_t` with smoothstep.
- The weapon points along the barrel direction (4.6) with the predicted aim of the frame, so the sight shows where the next shot goes. Until ART-05 the models are boxes built in `ufg_render::weapon_view`: origin = the bore under the rear sight, sight line 0.04 m above it. They already have hands.
- Until ART-05 a weapon is drawn with the dot where it fits, else the scope, else the iron sight; the racks of `range` give the same sight.
- Holster, draw, reload and magazine check lower the weapon until ANI-05.
- While the scope mask is drawn, the weapon is hidden.
- Cosmetic weapon motion (position and roll only, never direction): inertia offset up to 12 mm against look speed, step motion 6 mm, roll 2° against strafe, kick back 14 mm per shot returning in 0.09 s. Multiplied by 0.35 while aiming.

## 7.5 Update rate by distance

| Distance | VL | L | M | H, U |
|---|---|---|---|---|
| Below 8 m | every frame | every frame | every frame | every frame |
| 8 to 20 m | every 3rd | every 2nd | every frame | every frame |
| Above 20 m | every 4th | every 3rd | every 2nd | every frame |
| Room not visible (6.7) | no update | no update | no update | no update |

Fingers and toes are not animated beyond 8 m at any level. Skipped frames keep the previous pose.

## 7.6 Ragdolls

| Item | Decision |
|---|---|
| Where | Client only, avian rigid bodies in a separate collision layer that touches only `World` and `Door` |
| Bodies | 11: pelvis, chest, head, upper arms, forearms, thighs, calves |
| Joints | Spherical with swing and twist limits: neck 40°/30°, shoulder 90°/45°, hip 80°/30°; revolute: elbow 0–140°, knee 0–140° |
| Total mass | 80 kg |
| Start | Current pose and velocity, plus an impulse at the killing hitbox: 45 N·s for rifles, 20 N·s for pistols and SMGs, 90 N·s for shotgun and explosions |
| Sleep | Frozen after 4 s or when all bodies are below 0.1 m/s for 0.5 s |
| Removal | When the player respawns, at round end, or when over the level's limit (oldest first) |
| Over the limit | Play `death_*` instead |

## 7.7 Characters

| ID | Look | Use |
|---|---|---|
| `chr_team_a` | Dark blue uniform, black vest, helmet | Team A, Free-for-all and Gun Game variants |
| `chr_team_b` | Olive jacket, tan vest, cap | Team B |
| `chr_survivor` | Civilian clothes with vest, 4 colour variants | Zombies |
| `chr_zombie_a`, `chr_zombie_b` | Hospital clothing, 4 colour variants each | Walker, Jogger, Sprinter |
| `chr_brute` | Protective suit, scale 1.15 | Brute |

In Free-for-all and Gun Game every player uses `chr_team_a` or `chr_team_b` by slot parity. All faces of players are covered by the `FaceMosaic` shell; the setting "Face mosaic" turns it off and shows a balaclava.
