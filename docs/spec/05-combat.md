# 05 — Combat

Crate: `ufg_sim`. Data: `weapons.ron`, `surfaces.ron`, `grenades.ron`, `hitboxes.ron`. Tasks: `WPN-*`, `DMG-*`.

## 5.1 Firearms

| ID | Name | Class | Mass kg | Length m | Rate rpm | Modes | Magazine | Spare mags |
|---|---|---|---|---|---|---|---|---|
| `ar556` | AR-556 | Rifle | 3.3 | 0.84 | 800 | auto, semi | 30 | 4 |
| `ak762` | AK-762 | Rifle | 3.8 | 0.88 | 600 | auto, semi | 30 | 4 |
| `smg9` | SMG-9 | SMG | 2.6 | 0.60 | 850 | auto, semi | 30 | 4 |
| `smg45` | SMG-45 | SMG | 2.9 | 0.64 | 650 | auto, semi | 25 | 4 |
| `sg12` | SG-12 | Pump shotgun | 3.4 | 0.95 | 70 | pump | 7 tube | 21 shells |
| `dmr762` | DMR-762 | Marksman | 4.6 | 1.02 | 360 | semi | 20 | 3 |
| `bolt762` | BR-762 | Bolt action | 5.4 | 1.12 | 45 | bolt | 5 | 5 |
| `p9` | P-9 | Pistol | 0.9 | 0.20 | 420 | semi | 17 | 3 |
| `p45` | P-45 | Pistol | 1.1 | 0.21 | 360 | semi | 12 | 3 |
| `r357` | R-357 | Revolver | 1.2 | 0.26 | 180 | semi | 6 cylinder | 3 loaders |

| ID | Muzzle speed m/s | Drag k 1/m | Damage | Penetration | Cone aiming ° | Cone hip ° |
|---|---|---|---|---|---|---|
| `ar556` | 880 | 0.0011 | 42 | 90 | 0.04 | 0.25 |
| `ak762` | 715 | 0.0013 | 50 | 120 | 0.07 | 0.30 |
| `smg9` | 400 | 0.0022 | 29 | 35 | 0.10 | 0.30 |
| `smg45` | 290 | 0.0016 | 35 | 30 | 0.10 | 0.30 |
| `sg12` | 400 | 0.0060 | 16 × 9 pellets | 20 | 2.20 | 2.60 |
| `dmr762` | 820 | 0.0008 | 68 | 170 | 0.03 | 0.40 |
| `bolt762` | 850 | 0.0007 | 100 | 190 | 0.01 | 0.60 |
| `p9` | 375 | 0.0022 | 31 | 35 | 0.15 | 0.35 |
| `p45` | 255 | 0.0016 | 37 | 30 | 0.15 | 0.35 |
| `r357` | 440 | 0.0024 | 56 | 50 | 0.12 | 0.45 |

| ID | Aim time s | Kick pitch ° | Kick yaw ° (±) | Climb share | Draw s | Holster s | Sight choices |
|---|---|---|---|---|---|---|---|
| `ar556` | 0.28 | 1.10 | 0.45 | 0.30 | 0.60 | 0.40 | iron, dot |
| `ak762` | 0.31 | 1.65 | 0.70 | 0.35 | 0.65 | 0.45 | iron, dot |
| `smg9` | 0.22 | 0.70 | 0.40 | 0.25 | 0.50 | 0.35 | iron, dot |
| `smg45` | 0.24 | 0.85 | 0.45 | 0.25 | 0.50 | 0.35 | iron, dot |
| `sg12` | 0.32 | 4.50 | 1.00 | 0.40 | 0.65 | 0.45 | iron, dot |
| `dmr762` | 0.38 | 2.40 | 0.70 | 0.40 | 0.75 | 0.50 | scope 4× |
| `bolt762` | 0.45 | 4.00 | 0.80 | 0.50 | 0.85 | 0.55 | scope 6× |
| `p9` | 0.18 | 1.40 | 0.50 | 0.20 | 0.35 | 0.25 | iron |
| `p45` | 0.19 | 1.90 | 0.60 | 0.25 | 0.35 | 0.25 | iron |
| `r357` | 0.21 | 3.60 | 0.90 | 0.35 | 0.40 | 0.30 | iron |

### Reload times in seconds

"Kept" = a round stays chambered. "Empty" = magazine and chamber empty.

| ID | Kept | Empty | Magazine out at | Magazine in at | Method |
|---|---|---|---|---|---|
| `ar556` | 2.10 | 2.70 | 0.55 | 1.50 | Magazine |
| `ak762` | 2.40 | 3.10 | 0.65 | 1.75 | Magazine |
| `smg9` | 2.00 | 2.60 | 0.50 | 1.40 | Magazine |
| `smg45` | 2.10 | 2.70 | 0.55 | 1.50 | Magazine |
| `sg12` | 0.50 start + 0.55 per shell + 0.40 end | +0.50 pump | — | 0.35 within each shell | Shell by shell, `FIRE` interrupts after the current shell |
| `dmr762` | 2.50 | 3.20 | 0.65 | 1.80 | Magazine |
| `bolt762` | 2.90 | 3.60 | 0.80 | 2.10 | Magazine |
| `p9` | 1.60 | 1.95 | 0.40 | 1.10 | Magazine |
| `p45` | 1.65 | 2.00 | 0.40 | 1.15 | Magazine |
| `r357` | 2.90 | 2.90 | 0.90 | 2.10 | Speed loader, drops all remaining rounds |

## 5.2 Inventory and loadout

```rust
pub struct Loadout { primary: WeaponId, primary_sight: Sight, secondary: WeaponId, grenade_a: GrenadeId, grenade_b: GrenadeId }
```

| Rule | Decision |
|---|---|
| Primary | Any rifle, SMG, shotgun, marksman or bolt weapon |
| Secondary | `p9`, `p45` or `r357` |
| Knife | Always carried |
| Default loadout | `ar556` with dot, `p9`, frag, flash |
| Availability | All weapons from the first start |
| Change | In the menu or the loadout overlay; applied at the next spawn |

Magazines are individual. `Inventory` stores the round count of every spare magazine (`[u8; 6]` per weapon). A reload takes the fullest spare magazine; the removed magazine returns to the spares if it holds at least one round. A weapon reloaded with a round in the chamber holds magazine + 1. For `sg12` the first entry holds the number of loose shells; for `r357` each entry is one speed loader.

There is no ammunition display. `MAG_CHECK` plays a 1.2 s look at the magazine and shows one word for 1.5 s:

| Rounds / capacity | Word |
|---|---|
| ≥ 0.95 | Full |
| ≥ 0.65 | More than half |
| ≥ 0.35 | About half |
| > 0 | Low |
| 0 | Empty |

## 5.3 Weapon state machine

| State | Enter | Duration | Allowed input | Leaves to |
|---|---|---|---|---|
| `Ready` | Default | — | All | Any |
| `Firing` | `FIRE`, round chambered, weapon not blocked | 60 / rpm | `ADS`, move | `Ready` |
| `Cycling` | `sg12`, `bolt762` after a shot | Rest of 60 / rpm | Move; `ADS` for `sg12` only | `Ready` |
| `Reloading` | `RELOAD`, spare magazine exists, magazine not full | Section 5.1 × stress factor | Move; cancelled by switching weapon, a new press of `SPRINT`, or melee | `Ready` |
| `MagCheck` | `MAG_CHECK` | 1.2 s | Move, cancel by `FIRE` | `Ready` |
| `Holster`, `Draw` | `select` changed | Table | Move | `Ready` |
| `Throw` | Grenade slot selected and `FIRE` released after a press | 0.45 s, release at 0.25 s | Move | Previous weapon |
| `Melee` | `MELEE`, or `FIRE` with knife | 0.60 s, hit at 0.20 s | Move | `Ready` |
| `Blocked` | Weapon near wall (4.6) | While blocked | Move, reload | `Ready` |

- State changes happen on tick boundaries. The fire timer keeps its remainder, so the average rate is exact: the interval is `3840 / rpm` ticks, the fraction is carried in `fire_remainder` while the trigger stays pressed and is reset to 0 otherwise.
- Semi-automatic, pump and bolt weapons need a new press of `FIRE` for each shot. A press during the last 6 ticks of `Firing` or `Cycling` is remembered and fires on the first tick of `Ready`.
- When several inputs arrive in the same tick, the first of this list wins: `select`, `MELEE`, `RELOAD`, `FIRE`, `MAG_CHECK`, `FIRE_MODE`.
- `Holster` runs with the old weapon's time, then `Draw` with the new weapon's time. A new `select` during `Holster` changes the target; during `Draw` it starts `Holster` again.
- An empty grenade slot cannot be selected.
- Knife: draw 0.35 s, holster 0.25 s. Grenade: draw 0.35 s, holster 0.25 s.
- `FIRE` on an empty chamber plays a dry click and does nothing else. There is no automatic reload.
- Cancelling a reload before "magazine out" changes nothing. Between out and in, the weapon has no magazine; the next reload starts at "in".
- `FIRE_MODE` toggles auto and semi for weapons that have both.
- Aiming: `ads_t` moves towards 1 or 0 by `dt / aim time`.

```rust
pub enum Action { Ready, Firing, Cycling, Reloading, MagCheck, Holster, Draw, Throw, Melee, Blocked } // u8 in this order
pub enum Held { Primary, Secondary, Knife, GrenadeA, GrenadeB }                                        // u8 in this order
pub struct WeaponState {
    pub held: Held,
    pub action: Action,
    pub action_start: u32,     // tick
    pub action_ticks: u16,     // length, fixed when the action starts
    pub next: Option<Held>,    // target while holstering
    pub reload_stage: u8,      // 0 nothing done, 1 magazine is out, 2 magazine is in
    pub reload_factor: u8,     // 0 calm, 1 hurried, 2 panicked
    pub fire_remainder: u16,   // 1/65536 tick
    pub fire_buffer_until: u32,
    pub shots: u32,            // shots fired by this slot in this match
}
pub struct Inventory { pub guns: [Gun; 2], pub grenades: [u8; 2] }   // grenade index per slot, 255 = used
pub struct Gun { pub weapon: u8, pub sight: u8, pub chambered: bool, pub magazine: u8, pub spare: [u8; 6], pub auto: bool }
```

`sight`: iron 0, dot 1, scope 2. Unused entries of `spare` are 0. Weapons with the mode `auto` start in `auto`.

### Stress

`Stress.value` 0..1 on the server, falls by 0.12 per second.

| Event | Increase |
|---|---|
| Enemy bullet passes within 1.5 m of the camera, once per bullet | 0.10 |
| Bullet impact within 1.0 m | 0.08 |
| Explosion | `0.6 · sat(1 − distance / 15 m)` |
| Taking damage | 0.30 |

| Stress at reload start | Reload variant | Time factor |
|---|---|---|
| < 0.35 | Calm | 1.00 |
| 0.35 to 0.70 | Hurried | 0.90 |
| > 0.70 | Panicked, fumbles the magazine | 1.20 |

## 5.4 Firing a shot

1. Consume the chambered round; chamber the next one if the action is automatic.
2. Origin = `s_muzzle` from the simulation pose: weapon pivot (4.6) rotated by the barrel direction. If the line from camera to muzzle is blocked, the origin is the camera position.
3. Direction = barrel direction plus a random point in the cone: uniform over the disc of radius `lerp(hip, aiming, ads_t)`, random stream `(match_seed, SHOT, slot, shot counter)`.
4. Spawn a projectile: position, velocity, damage, penetration, `delay` (3.5), shooter, weapon. `sg12` spawns 9.
5. Apply recoil.

**Zero:** every weapon is zeroed at 25 m. At start-up `ufg_sim` computes one angle per weapon, so that a projectile that leaves the muzzle in the aiming pose crosses the line of sight at 25 m distance, with drag and gravity. This angle is added to the barrel pitch of every shot, aimed or not. Pellets of `sg12` use it too.

**Blocked line to the muzzle:** a ray from the camera position to the muzzle against `World` and `Door`. If it hits, the shot starts at the camera position and keeps its direction.

### Recoil

```rust
pub struct RecoilState { pub x: [i16; 2], pub v: [i16; 2] } // pitch, yaw. x in 1/1024 degree, v in 1/16 degree per second
```

State: angle `x` and rate `v` for pitch and yaw. Per shot, with `ω = 18 rad/s` and `K` = kick:

- pitch `v += K_pitch · (1 − climb) · ω · e`; yaw `v += r · K_yaw · (1 − climb) · ω · e` with `r` uniform in −1..1
- view pitch += `K_pitch · climb`; view yaw += `r · K_yaw · climb`

The angle `x` turns the barrel (4.6), not the view: the view only keeps the climb share.

Per tick: `a = v + ω·x; E = exp(−ω·dt); x' = (x + a·dt)·E; v' = (v − a·ω·dt)·E`. A single shot peaks at `K · (1 − climb)` after 1/ω seconds and returns.

Crouched and still: kick ×0.8. Hip: kick ×1.25.

## 5.5 Projectiles

Per tick for each projectile, in 1 to 4 equal sub-steps so that no step is longer than 8 m:

1. `v0` = velocity, `v1 = v0 · exp(−k · |v0| · sub_dt)`, then `v1.y −= 9.81 · sub_dt`. The step goes from `p` to `p + (v0 + v1) / 2 · sub_dt`; the new velocity is `v1`.
2. Cast a ray along the step against `World` and `Door`, and test hitboxes (3.5). Handle hits in order of distance.
3. Remove the projectile when speed < 60 m/s, after 300 m, after 3 penetrations, or when stopped.

The maximum is 512 live projectiles; the oldest is removed first.

A new projectile makes its first step in the tick in which it was fired. After a hit the rest of the step continues with the new direction and speed. A projectile that is outside every room box by more than 2 m is removed.

Test values for a horizontal shot. The test compares at the end of the sub-step that passes the distance, with the formulas at the real distance `x`: speed `v0 · exp(−k·x)`, drop `9.81 · (exp(2kx) − 1 − 2kx) / (4 k² v0²)`. Tolerance 1 %, drop of `sg12` 3 %.

<!-- table:ballistics -->
| ID | Speed at 25 m | 50 m | 100 m | Drop mm at 25 m | 50 m | 100 m |
|---|---|---|---|---|---|---|
| `ar556` | 856 | 833 | 788 | 4.0 | 16.4 | 68.3 |
| `ak762` | 692 | 670 | 628 | 6.1 | 25.1 | 104.8 |
| `smg9` | 379 | 358 | 321 | 19.9 | 82.6 | 356.9 |
| `smg45` | 279 | 268 | 247 | 37.4 | 153.9 | 650.8 |
| `sg12` | 344 | 296 | 220 | 21.2 | 94.6 | 476.9 |
| `dmr762` | 804 | 788 | 757 | 4.6 | 18.7 | 77.0 |
| `bolt762` | 835 | 821 | 793 | 4.3 | 17.4 | 71.2 |
| `p9` | 355 | 336 | 301 | 22.6 | 94.0 | 406.1 |
| `p45` | 245 | 235 | 217 | 48.4 | 199.1 | 841.7 |
| `r357` | 414 | 390 | 346 | 16.5 | 68.7 | 299.3 |

### Damage

`damage = base · zone · max(0.35, (speed / muzzle speed)^1.5) · (0.7 if it passed through a surface or body)`, rounded up to the next integer.

| Zone | Factor | Hitboxes |
|---|---|---|
| Head | 4.0 | head |
| Neck | 2.5 | neck |
| Chest | 1.25 | chest |
| Abdomen | 1.0 | abdomen |
| Pelvis | 0.95 | pelvis |
| Arm | 0.7 | upper arm L/R, forearm L/R |
| Leg | 0.7 | thigh L/R, calf L/R |
| Foot | 0.5 | foot L/R |

One projectile damages a player at most once, at the hitbox with the highest factor along its path through the body.

### Required shots to kill (100 HP, unobstructed)

<!-- table:stk -->
| ID | Distance m | Head | Chest | Abdomen | Leg |
|---|---|---|---|---|---|
| ar556 | 25 | 1 | 2 | 3 | 4 |
| ar556 | 50 | 1 | 3 | 3 | 4 |
| ak762 | 25 | 1 | 2 | 3 | 3 |
| ak762 | 50 | 1 | 2 | 3 | 4 |
| smg9 | 25 | 1 | 3 | 4 | 6 |
| smg45 | 25 | 1 | 3 | 4 | 5 |
| dmr762 | 50 | 1 | 2 | 2 | 3 |
| bolt762 | 50 | 1 | 1 | 2 | 2 |
| p9 | 25 | 1 | 3 | 4 | 5 |
| p45 | 25 | 1 | 3 | 3 | 4 |
| r357 | 25 | 1 | 2 | 2 | 3 |

### Penetration

1. At a surface hit, collect all solids on the ray within 0.6 m behind the entry that touch or overlap the previous one (gap below 1 mm). They count as one wall. Exit = the last back face. If the wall is thicker than 0.6 m, the projectile stops.
2. `cost` = sum of `thickness in mm · resistance` over these solids; overlapping parts count once, for the solid that was entered first. If `cost ≥ remaining penetration`, the projectile stops.
3. Otherwise continue from the exit: remaining penetration −= cost; `speed ·= sqrt(1 − cost / initial penetration)`; direction changes by a random angle up to the surface's deviation.

| Surface | Resistance per mm | Deviation ° | Impact effect | Footstep set | Loudness factor of steps |
|---|---|---|---|---|---|
| `concrete` | 12 | 4 | dust_grey | concrete | 1.0 |
| `brick` | 8 | 4 | dust_red | concrete | 1.0 |
| `drywall` | 0.30 | 1 | dust_white | wood | 1.0 |
| `tile` | 8 | 4 | chips_white | tile | 1.15 |
| `wood` | 1.0 | 2 | splinters | wood | 1.1 |
| `metal_sheet` | 8 | 3 | sparks | metal | 1.4 |
| `metal` | 25 | 6 | sparks | metal | 1.4 |
| `glass` | 0.2 | 1 | glass | glass | 1.3 |
| `plastic` | 0.8 | 1 | chips_white | concrete | 0.9 |
| `carpet` | 0.2 | 0 | dust_grey | carpet | 0.6 |
| `fabric` | 0.1 | 0 | dust_white | carpet | 0.6 |
| `dirt` | 3 | 3 | dirt | dirt | 0.8 |
| `flesh` | 0.4 | 3 | blood | — | — |

A body counts as 250 mm of `flesh` for chest, abdomen and pelvis, and 120 mm for all other zones.

Direction after a wall: angle `= deviation · sqrt(u0)`, around the old direction by `2π · u1`, stream `PENETRATION`. A door leaf is a wall of 40 mm `wood`. A body that takes no damage because of the friendly fire rule stops or slows a projectile like any other.

Expected at a wall of 100 mm, entered at right angles at the muzzle speed:

| Surface | Passes for |
|---|---|
| `concrete`, `brick`, `tile`, `metal_sheet`, `metal`, `dirt` | None |
| `wood` (cost 100) | `ak762`, `dmr762`, `bolt762` |
| `plastic` (80) | the same and `ar556` |
| `flesh` (40) | the same and `r357` |
| `drywall` (30) | All except `sg12`, `smg45`, `p45` |
| `glass`, `carpet` (20) | All except `sg12` |
| `fabric` (10) | All |

## 5.6 Hitboxes

15 capsules per body, computed by a pure function from `MotorState` and `AimState`. No skeletal animation runs on the server.

Coordinates in body space at yaw 0: X right, Y up, Z back. `(ax, ay, az) – (bx, by, bz), radius`. Left-side capsules mirror X.

| Capsule | Standing | Crouched | Radius |
|---|---|---|---|
| head | (0, 1.62, −0.04) – (0, 1.70, −0.04) | (0, 1.05, −0.14) – (0, 1.13, −0.14) | 0.105 |
| neck | (0, 1.47, −0.01) – (0, 1.53, −0.02) | (0, 0.90, −0.10) – (0, 0.96, −0.11) | 0.065 |
| chest | (0, 1.18, 0) – (0, 1.36, 0) | (0, 0.62, −0.04) – (0, 0.79, −0.08) | 0.165 |
| abdomen | (0, 1.02, 0) – (0, 1.10, 0) | (0, 0.48, 0) – (0, 0.55, −0.02) | 0.150 |
| pelvis | (−0.06, 0.92, 0) – (0.06, 0.92, 0) | (−0.06, 0.38, 0.06) – (0.06, 0.38, 0.06) | 0.145 |
| upper arm R | (0.21, 1.40, 0) – (0.27, 1.16, −0.08) | (0.21, 0.83, −0.08) – (0.27, 0.60, −0.16) | 0.055 |
| forearm R | (0.27, 1.16, −0.08) – (0.14, 1.20, −0.32) | (0.27, 0.60, −0.16) – (0.14, 0.66, −0.40) | 0.045 |
| thigh R | (0.10, 0.88, 0) – (0.12, 0.50, −0.03) | (0.10, 0.36, 0.02) – (0.16, 0.42, −0.36) | 0.080 |
| calf R | (0.12, 0.46, −0.03) – (0.13, 0.12, 0.03) | (0.16, 0.38, −0.36) – (0.15, 0.11, −0.10) | 0.060 |
| foot R | (0.13, 0.05, 0.05) – (0.13, 0.05, −0.12) | (0.15, 0.05, −0.05) – (0.15, 0.05, −0.22) | 0.050 |

1. Interpolate standing and crouched values with `stance_t`.
2. Rotate neck, head, chest and arms around the pelvis centre: pitch by 0.6 × view pitch, limited to ±40°.
3. Shift by lean: chest and arms 0.16 m, neck 0.24 m, head 0.32 m at full lean.
4. Rotate by view yaw and add the body position.

The rendered skeleton must stay within 0.08 m of head, neck, chest, abdomen and pelvis capsules, and within 0.25 m of limb capsules, for every clip.

## 5.7 Health

| Rule | Value |
|---|---|
| Maximum | 100 |
| Regeneration | Starts 6 s after the last damage, 10 per second, to 100. With `n` = ticks since the start: health increases by 1 in every tick in which `floor(n · 10 / 64)` increases |
| Regeneration in Bomb | None |
| Friendly fire | Bomb: 100 %. Team Deathmatch: 0 %. Zombies: 0 %. |
| Own grenades | Always damage the thrower |
| Death | Body turns into a ragdoll; weapon drops as decoration; no loot |

Feedback on damage: camera impulse (4.8), a 0.25 s darkening at the screen edge on the side the shot came from, and sound. Below 40 HP the image loses saturation (down to 40 % at 1 HP) and a heartbeat plays.

## 5.8 Grenades

| ID | Fuse | Effect |
|---|---|---|
| `frag` | 3.5 s from release | 120 damage up to 2 m, linear to 0 at 8 m |
| `flash` | 1.5 s | Blindness up to 12 m |
| `smoke` | 1.5 s | Smoke sphere, radius 4.5 m |

| Rule | Value |
|---|---|
| Carried | One in each of the two grenade slots |
| Throw | `FIRE` pressed: ready. Released: throw at 14 m/s along the barrel direction +8° up. With `ADS` held: 6 m/s underhand. |
| Start | Camera position + 0.40 m along the barrel direction; a sphere cast from the camera position shortens this in front of walls |
| Physics | Sphere, radius 0.035 m; own integration at 64 Hz with sphere casts; restitution 0.35; tangential speed ×0.75 per bounce; stops below 0.3 m/s when it lies on a surface within 46° of up. Per tick: `v.y −= 9.81·dt`, then move by `v·dt` with at most 3 bounces. Collides with `World` and `Door`, not with Bodies and `PlayerClip` |
| Frag damage | Rays from the grenade to head, chest and pelvis of each body within 8 m; damage × fraction of clear rays |
| Frag and doors | Damage passes open doors only |
| Who is hit | `frag` and `flash`: every living Body including the thrower and teammates; frag damage follows the friendly fire rule (5.7) |
| Flash strength | `sat(1.2 − distance/12) · facing`, `facing` = 1.0 if the flash is within 60° of the view direction, 0.5 up to 100°, 0.2 beyond. 0 without line of sight. |
| Flash duration | `4.5 s · strength`; full white for the first 35 %, then fading |
| Flash sound | Ringing and −30 dB for the same duration |
| Smoke | Grows to full radius in 1.0 s, lasts 15 s, fades in 2.0 s. A sphere on the server blocks bot vision; bullets pass. |

## 5.9 Melee

Sphere cast, radius 0.15 m, from the camera position along the view direction, against `World`, `Door` and hitboxes (with the shooter's `delay`, 3.5). Range 1.6 m. The first hit counts; zones do not matter. Damage 55 with a firearm, 100 with the knife. From behind (within 60° of the target's back): 100 with both.
