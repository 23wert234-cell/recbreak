# 02 — Asset pipeline

Crates: `ufg-cook`, `xtask`, `ufg_map`. Tasks: `ASSET-*`.

## 2.1 Sources and licences

| Item | Decision |
|---|---|
| Allowed licences | CC0, or created for this project; for fonts also OFL 1.1 |
| Forbidden | CC-BY, CC-BY-NC, store licences, Mixamo files, assets extracted from other games |
| Texture sources | Poly Haven, ambientCG, own photographs |
| Animation sources | Hand-keyed in Blender; Quaternius Universal Animation Library (CC0) as base for locomotion |
| Sound sources | Own recordings; Freesound entries marked CC0 |
| Registry | `assets_src/CREDITS.ron`: one entry per source file with `path`, `source_url`, `author`, `license`, `blake3`. CI fails if a file in `assets_src/` has no entry. |
| Storage | Git LFS for `*.blend *.png *.exr *.wav *.glb *.ttf`. Total size of `assets_src/` at most 8 GiB. |
| Tool versions | Blender 5.2 LTS, headless for all exports and bakes; Sculta 0.5.1 for the models below |

### Models built with Sculta

Sculta is a command line modeller. Its result is imported into Blender; the cooker reads only Blender files.

| Item | Decision |
|---|---|
| Used for | Props, doors, and the base meshes of firearms, the knife and grenades |
| Not used for | Characters, zombies, room shells, animation, textures, light baking. These are made in Blender |
| Command | `npx -y -p sculta-3d@0.5.1 sculta eval --strict --critique --profile visual --out <name>.glb <name>.sculta`, with Node.js 18 or newer |
| Source file | `assets_src/sculta/<name>.sculta`, one per model, stored as plain text in Git. `<name>` is the prop name of chapter 12 or the mesh name of section 2.6 |
| Several sizes | A prop that chapter 12 uses in more than one size has one script per size, named `<prop>_<long>x<short>x<height>` in centimetres, for example `crate_small_120x120x100` |
| Direction | The long side of a prop is along X. The map cook turns it by 90° where chapter 12 has D larger than W |
| Units and axes | `units("m")`. Z is up; +Y becomes −Z in the GLB, so barrels point to +Y |
| Origin | Props: centre of the base, `pivot("base")`. Doors: hinge line at floor height. Weapons: weapon pivot (4.6) |
| Size | One `assert size_x/size_y/size_z(...) == value` per axis with the size from chapter 05 or 12 |
| Material | `mat("<material>")` with an ID from `materials.ron` |
| Accepted when | Exit code 0, no line starting with `lint[`, triangles within LOD0 of section 2.8 |
| UV0 | Script ends with `unwrap(angle=45, margin=0.01)`. Weapons keep this UV set. For props and doors the import replaces it with a cube projection of 4 m per UV unit |
| Import | `tools/blender/import_sculta.py` writes `<name>.blend`: mesh, material name, UV0. Sockets (2.6) and `col_*` meshes are added in Blender |
| Licence | GPL-3.0. Sculta is run only as a separate program. No crate depends on it and no release archive contains it |

## 2.2 Placeholders

`xtask placeholders` generates a valid placeholder for every asset ID in `data/`, so every task can run before final art exists. Final files replace placeholders by having the same ID.

| Asset | Placeholder |
|---|---|
| Weapon | Boxes for receiver, barrel, stock, magazine with the lengths from chapter 05 and all sockets from section 2.6 |
| Character | 15 capsules skinned to the skeleton of chapter 07 |
| Animation clip | Two-pose clip with the exact duration and events of chapter 07 |
| Map | `xtask greybox <map>` writes the geometry of section 12.8 to a `.glb`, with a 1 m checker material per surface type |
| Texture | 64×64 checker of 8 × 8 pixel fields, `#FFFFFF` and `#A0A0A0`, for every ID in `materials.ron`: `cooked/tex/<id>_bc.png`; `n` is `#8080FF`, `orm` is `#FFFF00`, `e` is black |
| Sound | Synthesised noise burst with the loudness and length of chapter 08 |

## 2.3 Data files

RON files in `data/`, embedded into the binaries with `include_str!`, parsed and validated at start. A validation error stops the program with file name, line and rule.

| File | Content | Chapter |
|---|---|---|
| `player.ron` | Movement, stamina, lean, vault, free aim | 04 |
| `camera.ron` | Body camera motion | 04 |
| `weapons.ron` | One entry per weapon | 05 |
| `surfaces.ron` | Penetration, impact effect, footstep sound, reverb absorption | 05 |
| `grenades.ron` | Grenades | 05 |
| `hitboxes.ron` | 15 capsules in stand and crouch poses | 05 |
| `quality.ron` | Five quality levels | 06 |
| `lens.ron` | Lens pass constants | 06 |
| `materials.ron` | Material ID → textures, surface ID, flags | 06 |
| `anims.ron` | Clip list, events, blend settings | 07 |
| `sounds.ron` | Sound events, layers, loudness | 08 |
| `bots.ron` | Difficulty table, utility weights | 09 |
| `modes.ron` | Mode defaults and limits | 10 |
| `zombies.ron` | Waves, enemies, prices | 11 |
| `maps/<id>.layout.ron` | Layouts | 12 |
| `strings/en.ron` | Text by key | 13 |

If a section names a value that is not in its data file yet, the task that implements the section adds the field with the value of the section.

`ufg_core::data::DATA_HASH` is the blake3 hash of all gameplay data files (all except `quality`, `lens`, `materials`, `anims`, `sounds`, `strings`). Client and server must have equal hashes to connect.

## 2.4 Cooker

`ufg-cook <map|character|weapon|sounds|textures|all> [--id X] [--quality draft|final]`

- Input: `assets_src/`, `data/`. Output: `cooked/`. Incremental: a step runs again only if the blake3 hash of its inputs, its settings and `COOK_VERSION` changed. Hashes are stored in `cooked/.cache.ron`.
- Uses all CPU cores through `rayon`. Same inputs produce byte-identical outputs.
- `draft` bakes with 64 samples and half lightmap density. `final` uses the values below. Releases use `final`.

### Map cook steps

| Step | What it does |
|---|---|
| 1 Export | Blender script exports visual meshes, props, lights and empties to one `.glb` |
| 2 Validate | Every object belongs to a room collection named by room ID; every material exists in `materials.ron`; scale applied; no object leaves its room by more than 0.3 m |
| 3 Merge | Static meshes are merged per room and material. Meshes with the custom property `dynamic` stay separate. |
| 4 LODs | Rooms: none. Props with `dynamic`: LOD1 at 50 % and LOD2 at 20 % of triangles via `meshopt`, plus vertex cache and overdraw optimisation for all meshes |
| 5 Lightmap UVs | Second UV set by Blender Smart UV Project (66°) and Pack Islands, 8 texel margin, 32 texels per metre, pages of 2048×2048, at most 6 pages per lighting set |
| 6 Lightmap bake | Section 2.5 |
| 7 Probes | Section 2.5 |
| 8 Collision | All solids of 12.8 except `Cover`; instead of them the meshes named `col_*` as convex hulls (at most 32 vertices). Each `col_*` hull must lie within 0.10 m of the `Cover` box it replaces. Every collider has a surface ID. |
| 9 Navigation | Chapter 09 |
| 10 Room data | PVS, spawn points, portals, reverb class (chapters 08, 12) |
| 11 Write | Files below |

| File in `cooked/maps/<id>/` | Format |
|---|---|
| `map.bin` | `postcard`, zstd level 19: version, rooms, portals, PVS bitsets, colliders, spawns, navmesh, tactical points, markers, mesh list with material and lightmap placement |
| `rooms.glb` | Merged meshes, positions, normals, tangents, UV0, UV1, no materials; the mesh `shadow_proxy` (6.7) |
| `lm_<set>_<page>_full.ktx2`, `..._half.ktx2` | BC6H, no mips, 2048 and 1024 |
| `probes_<set>_full.ktx2`, `probes_<set>_indirect.ktx2` | Irradiance volume, RGB9E5 3D texture |
| `refl_<set>_<room>.ktx2` | 128×128 cubemap, prefiltered mips, BC6H |

The server loads only `map.bin`.

**Maps without final art:** while `assets_src/maps/<id>/<id>.blend` does not exist, `ufg-cook map` skips steps 1 to 7. Collision, room data and `rooms.glb` then come from the geometry of section 12.8 alone. The result is a complete, playable map.

### Types in `map.bin`

All types live in `ufg_map::mapbin`. Indexes follow section 1.12.

```rust
pub struct MapBin {
    pub version: u32,                 // 3. Increases with every change to these types
    pub id: String,
    pub data_hash: [u8; 32],          // DATA_HASH at cook time. Loading fails if it differs
    pub rooms: Vec<RoomBin>,
    pub portals: Vec<Portal>,         // doors in table order, then stairs
    pub doors: Vec<DoorBin>,
    pub pvs: Vec<u32>,                // one per room; bit n = room n is visible; the own bit is set
    pub colliders: Vec<Solid>,        // Geometry::solids of 12.8. With final art: see step 8
    pub spawns: Vec<SpawnPoint>,      // MAP-04
    pub navmesh: Vec<u8>,             // BOT-01, empty before
    pub tactical_points: Vec<TacticalPoint>, // BOT-02, empty before
    pub markers: Vec<Marker>,
    pub meshes: Vec<MeshEntry>,       // ASSET-04, empty before
}
pub struct RoomBin { pub id: String, pub min: [f32; 3], pub max: [f32; 3], pub floor: u8, pub wall: u8, pub tags: Vec<String>, pub reverb: u8 }
pub struct Portal { pub a: u8, pub b: u8, pub kind: PortalKind, pub min: [f32; 3], pub max: [f32; 3] } // a flat rectangle: min = max on one axis
pub enum PortalKind { Open, Leaf { door: u8 }, Stair }
pub struct DoorBin { pub id: String, pub portal: u8, pub leaf: bool, pub axis: Axis, pub hinge: [f32; 3], pub width: f32, pub height: f32, pub price: u16 } // hinge: (x, y, z) of the lower end of the opening, at floor height
pub enum Axis { X, Z }                // axis of the wall plane, as in chapter 12
pub struct Solid { pub shape: Shape, pub surface: u8, pub layer: Layer, pub part: Part, pub room: u8 }
pub enum Shape {
    Box { min: [f32; 3], max: [f32; 3] },
    Wedge { min: [f32; 3], max: [f32; 3], high: Side }, // ramp: top rises from min.y to max.y towards `high`
    Hull { points: Vec<[f32; 3]> },
}
pub enum Side { West, East, North, South }
pub enum Layer { World, PlayerClip }  // PlayerClip stops only Bodies; bullets, sight, sound and grenades pass
pub enum Part { Floor, Ceiling, Wall, Stair, Platform, Railing, Cover, Opening, Extra, Prop }
pub struct SpawnPoint { pub pos: [f32; 3], pub yaw_deg: f32, pub room: u8 }
pub struct TacticalPoint { pub pos: [f32; 3], pub room: u8, pub kind: u8, pub directions: u16, pub lean: i8 } // kind: CoverHigh 0, CoverLow 1, Corner 2, Hold 3
pub enum Marker {
    BombAttackSpawn { room: u8 }, BombDefenceSpawn { room: u8 },
    BombSite { site: u8, room: u8, min: [f32; 3], max: [f32; 3] }, // Y from the room floor to 2.0 m above it
    TeamSpawn { team: u8, room: u8 },
    ZombieEntry { id: String, room: u8, hatch: bool, pos: [f32; 3], yaw_deg: f32 }, // yaw points into the room
    Object { id: String, room: u8, kind: String, payload: String, pos: [f32; 3] },
}
pub struct MeshEntry { pub mesh: String, pub room: u8, pub material: String, pub lightmap_page: u8, pub lightmap_rect: [f32; 4] }
```

| Loading `map.bin` | Result |
|---|---|
| Wrong version, wrong `data_hash`, damaged file | Error that names the file and the reason; no panic |
| Decompressed size above 64 MiB | Error |
| Unknown index in any field | Error. The loader checks every index once |

## 2.5 Light baking

Engine: Cycles, 1024 samples, OpenImageDenoise, 8 diffuse bounces, clamp indirect 10.

| Output | Method |
|---|---|
| Lightmap | Bake type Diffuse with Direct and Indirect, without Color. Values stay in Cycles radiance units (W/sr/m²). The engine multiplies by `lightmap_exposure = 683.0`. |
| Irradiance volume | Exactly one volume per map, covering all rooms, probe spacing 1.5 m on all axes. The script creates a 2 cm cube at each probe, visible to camera rays only, each face mapped to its own 4×4 texels, and bakes Diffuse for these cubes. Face averages become the six directions. |
| Volume variants | `full` = Direct + Indirect. `indirect` = Indirect only plus direct light of all lamps except the sun. |
| Invalid probes | Probes outside every room or inside a collider take the value of the nearest valid probe in the same room |
| Volume layout | Bevy irradiance volume layout: texture size (Rx, 2·Ry, 3·Rz) |
| Reflection probe | One per room at the room centre, 1.6 m above the floor, rendered as a panorama and converted to a GGX-prefiltered cubemap |
| Lamps | All map lamps are baked. No map lamp is a real-time light. |

## 2.6 Naming and sockets

| Kind | Pattern | Example |
|---|---|---|
| Room collection | `<room id>` | `D05` |
| Collision mesh | `col_<name>` | `col_rail_wagon` |
| Material | `<surface>_<variant>` | `concrete_oily` |
| Weapon mesh | `wpn_<id>` | `wpn_ar556` |
| Character mesh | `chr_<id>` | `chr_team_a` |
| Texture | `<material>_{bc,n,orm,e}.png` | `concrete_oily_bc.png` |

| Weapon socket | Purpose |
|---|---|
| `s_muzzle` | Bullet origin and flash; −Z is the barrel direction |
| `s_sight_iron`, `s_sight_dot`, `s_sight_scope` | Eye position when aiming |
| `s_eject` | Casing spawn, +X is the ejection direction |
| `s_grip_r`, `s_grip_l` | Hand targets |
| `s_mag` | Magazine attachment |
| `s_light` | Flashlight |

## 2.7 Textures

| Map | Format | Content |
|---|---|---|
| `bc` | BC7 sRGB | Base colour; alpha for `cutout` materials |
| `n` | BC5 | Tangent normal, OpenGL convention |
| `orm` | BC7 linear | Occlusion, roughness, metallic |
| `e` | BC7 sRGB | Emission, only where flagged |

- Encoder: `ctt`. Container: KTX2 with zstd. Full mip chain, mips filtered in linear space.
- Each texture is written in three sizes: `cooked/tex/512/`, `cooked/tex/1024/`, `cooked/tex/2048/`. A quality level loads exactly one directory.
- Texture density in the 2048 set: 1024 texels per metre for weapons, 512 for world surfaces.

## 2.8 Budgets

| Asset | LOD0 triangles | LOD1 | LOD2 | Materials | Textures |
|---|---|---|---|---|---|
| Player character | 18 000 | 8 000 | 2 500 | 2 | 2 sets of 2048 |
| Zombie | 10 000 | 4 000 | 1 200 | 1 | 1 set of 2048 |
| Weapon | 14 000 | 4 000 | 1 000 | 1 | 1 set of 2048 |
| Prop | 3 000 | 1 500 | 600 | 1 | shared sets |
| Room (merged, all props) | 60 000 | — | — | 8 | shared sets |

| Per map | Limit |
|---|---|
| Triangles in any PVS | 250 000 |
| World draw calls in any PVS | 80 |
| Unique material sets | 32 |
| `map.bin` | 16 MB |
| Load time from SSD to `InMatch` on the Very Low machine | 12 s |

`ufg-cook` fails when a limit is exceeded.

## 2.9 Audio cooking

Source WAV 48 kHz 24-bit mono (stereo for ambience and music). Output: Ogg Vorbis quality 6 for clips longer than 2 s, WAV 16-bit for the rest, in `cooked/sounds/`. Loudness is normalised per category (chapter 08).
