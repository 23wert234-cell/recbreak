//! map.bin — the cooked map file (SPEC.md 2.4).
//!
//! `postcard`, zstd level 19. The server loads only map.bin. The
//! colliders, portals and doors come from `crate::geometry::build`,
//! which is the only code path that turns a layout into collision
//! (SPEC.md 12.8). PVS, spawns, navmesh, tactical points and the mesh
//! list are filled in by later tasks; the remaining sections stay empty
//! so the file layout is stable.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use ufg_core::data::Layout;

/// File format version (SPEC.md 2.4).
pub const VERSION: u32 = 3;

/// zstd compression level for map.bin (SPEC.md 2.4).
const ZSTD_LEVEL: i32 = 19;

/// Decompressed size cap (SPEC.md 2.4).
const MAX_DECOMPRESSED_HINT: usize = 64 * 1024 * 1024;

/// "No value" u8 for index fields (SPEC.md 1.12).
const NO_VALUE: u8 = 255;

/// The wall plane axis of a door (SPEC.md 12).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub enum Axis {
    X,
    Z,
}

/// The four sides of a room (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub enum Side {
    West,
    East,
    North,
    South,
}

/// Physics layers (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub enum Layer {
    World,
    PlayerClip,
}

/// The part of the map a solid belongs to (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub enum Part {
    Floor,
    Ceiling,
    Wall,
    Stair,
    Platform,
    Railing,
    Cover,
    Opening,
    Extra,
    Prop,
}

/// A collider shape (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub enum Shape {
    Box {
        min: [f32; 3],
        max: [f32; 3],
    },
    Wedge {
        min: [f32; 3],
        max: [f32; 3],
        high: Side,
    },
    Hull {
        points: Vec<[f32; 3]>,
    },
}

/// One collider (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Solid {
    pub shape: Shape,
    pub surface: u8,
    pub layer: Layer,
    pub part: Part,
    pub room: u8,
}

/// A portal connects two rooms (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub enum PortalKind {
    Open,
    Leaf { door: u8 },
    Stair,
}

/// A flat rectangle: min equals max on one axis (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Portal {
    pub a: u8,
    pub b: u8,
    pub kind: PortalKind,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// A door as stored in map.bin (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct DoorBin {
    pub id: String,
    pub portal: u8,
    pub leaf: bool,
    pub axis: Axis,
    /// (x, y, z): lower end of the opening, at floor height.
    pub hinge: [f32; 3],
    pub width: f32,
    pub height: f32,
    pub price: u16,
}

/// A room as stored in map.bin (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct RoomBin {
    pub id: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub floor: u8,
    pub wall: u8,
    pub tags: Vec<String>,
    pub reverb: u8,
}

/// A spawn point (SPEC.md 2.4, MAP-04).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct SpawnPoint {
    pub pos: [f32; 3],
    pub yaw_deg: f32,
    pub room: u8,
}

/// A tactical point (SPEC.md 2.4, BOT-02).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct TacticalPoint {
    pub pos: [f32; 3],
    pub room: u8,
    pub kind: u8,
    pub directions: u16,
    pub lean: i8,
}

/// A mode marker (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub enum Marker {
    BombAttackSpawn {
        room: u8,
    },
    BombDefenceSpawn {
        room: u8,
    },
    BombSite {
        site: u8,
        room: u8,
        min: [f32; 3],
        max: [f32; 3],
    },
    TeamSpawn {
        team: u8,
        room: u8,
    },
    ZombieEntry {
        id: String,
        room: u8,
        hatch: bool,
        pos: [f32; 3],
        yaw_deg: f32,
    },
    Object {
        id: String,
        room: u8,
        kind: String,
        payload: String,
        pos: [f32; 3],
    },
}

/// One mesh of the map with its material and lightmap placement
/// (SPEC.md 2.4, ASSET-04).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct MeshEntry {
    pub mesh: String,
    pub room: u8,
    pub material: String,
    pub lightmap_page: u8,
    pub lightmap_rect: [f32; 4],
}

/// Everything the game loads for one map (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct MapBin {
    pub version: u32,
    pub id: String,
    pub data_hash: [u8; 32],
    pub rooms: Vec<RoomBin>,
    pub portals: Vec<Portal>,
    pub doors: Vec<DoorBin>,
    pub pvs: Vec<u32>,
    pub colliders: Vec<Solid>,
    pub spawns: Vec<SpawnPoint>,
    pub navmesh: Vec<u8>,
    pub tactical_points: Vec<TacticalPoint>,
    pub markers: Vec<Marker>,
    pub meshes: Vec<MeshEntry>,
}

/// Derive a MapBin from a validated layout (SPEC.md 2.4, 12.8).
pub fn from_layout(l: &Layout) -> Result<MapBin, Vec<String>> {
    let geometry = crate::geometry::build(l)?;
    let room_idx = |id: &str| -> u8 {
        l.rooms
            .iter()
            .position(|r| r.id == id)
            .map(|i| i as u8)
            .unwrap_or(NO_VALUE)
    };
    let rooms: Vec<RoomBin> = l
        .rooms
        .iter()
        .map(|r| RoomBin {
            id: r.id.clone(),
            min: [r.x[0] as f32, r.y[0] as f32, r.z[0] as f32],
            max: [r.x[1] as f32, r.y[1] as f32, r.z[1] as f32],
            floor: crate::surface_of(&r.floor),
            wall: crate::surface_of(&r.wall),
            tags: r.tags.clone(),
            reverb: 0,
        })
        .collect();
    // One PVS bitset per room; the own bit is set (SPEC.md 2.4).
    let pvs: Vec<u32> = l
        .rooms
        .iter()
        .enumerate()
        .map(|(i, _)| 1u32 << i.min(31))
        .collect();

    Ok(MapBin {
        version: VERSION,
        id: l.id.clone(),
        data_hash: ufg_core::data::data_hash(),
        rooms,
        portals: geometry.portals,
        doors: geometry.doors,
        pvs,
        colliders: geometry.solids,
        spawns: Vec::new(),
        navmesh: Vec::new(),
        tactical_points: Vec::new(),
        markers: markers_from_layout(l, &room_idx),
        meshes: Vec::new(),
    })
}

/// Pull the mode markers out of the layout (SPEC.md 2.4, 12.8).
fn markers_from_layout(l: &Layout, room_idx: &dyn Fn(&str) -> u8) -> Vec<Marker> {
    let m = &l.markers;
    let mut markers = Vec::new();
    if let Some(room) = &m.bomb_attack_spawn {
        markers.push(Marker::BombAttackSpawn {
            room: room_idx(room),
        });
    }
    if let Some(room) = &m.bomb_defence_spawn {
        markers.push(Marker::BombDefenceSpawn {
            room: room_idx(room),
        });
    }
    for (site_id, s) in [(0u8, m.bomb_site_a.as_ref()), (1, m.bomb_site_b.as_ref())] {
        if let Some(site) = s {
            let ri = room_idx(&site.room);
            let floor = l.rooms[ri as usize].y[0] as f32;
            markers.push(Marker::BombSite {
                site: site_id,
                room: ri,
                min: [
                    site.plant_volume[0] as f32,
                    floor,
                    site.plant_volume[2] as f32,
                ],
                max: [
                    site.plant_volume[1] as f32,
                    floor + 2.0,
                    site.plant_volume[3] as f32,
                ],
            });
        }
    }
    if let Some(room) = &m.tdm_team_a {
        markers.push(Marker::TeamSpawn {
            team: 0,
            room: room_idx(room),
        });
    }
    if let Some(room) = &m.tdm_team_b {
        markers.push(Marker::TeamSpawn {
            team: 1,
            room: room_idx(room),
        });
    }
    if let Some(room) = &m.zombies_start {
        let ri = room_idx(room);
        let r = &l.rooms[ri as usize];
        let centre = [(r.x[0] + r.x[1]) / 2.0, (r.z[0] + r.z[1]) / 2.0];
        markers.push(Marker::ZombieEntry {
            id: "start".to_owned(),
            room: ri,
            hatch: false,
            pos: [centre[0] as f32, r.y[0] as f32, centre[1] as f32],
            yaw_deg: 0.0,
        });
    }
    for e in &l.entries {
        let ri = room_idx(&e.room);
        let r = &l.rooms[ri as usize];
        let floor = r.y[0] as f32;
        let (pos, yaw) = if e.kind == "hatch" {
            ([e.x as f32, floor - 1.9, e.z as f32], 0.0)
        } else {
            // 1.0 m outside the wall plane, facing into the room.
            let centre = [(r.x[0] + r.x[1]) / 2.0, (r.z[0] + r.z[1]) / 2.0];
            let outside = entry_outside(r, e.x, e.z);
            let dx = centre[0] - outside[0];
            let dz = centre[1] - outside[1];
            let yaw = dx.atan2(dz).to_degrees();
            ([outside[0] as f32, floor, outside[1] as f32], yaw)
        };
        markers.push(Marker::ZombieEntry {
            id: e.id.clone(),
            room: ri,
            hatch: e.kind == "hatch",
            pos,
            yaw_deg: yaw as f32,
        });
    }
    for o in &l.objects {
        let ri = room_idx(&o.room);
        let floor = l.rooms[ri as usize].y[0] as f32;
        markers.push(Marker::Object {
            id: o.id.clone(),
            room: ri,
            kind: o.kind.clone(),
            payload: o.payload.clone(),
            // SPEC.md 12.4: the centre of the object on the wall, at the
            // height above the floor its kind gives.
            pos: [o.x as f32, floor + object_height(&o.kind), o.z as f32],
        });
    }
    let _ = m.player_spawn;
    markers
}

/// The height of an object origin above the room floor (SPEC.md 12.4).
fn object_height(kind: &str) -> f32 {
    match kind {
        "wall_weapon" => 1.4,
        "power_switch" => 1.3,
        "medical_station" => 1.2,
        // ammo_crate, workbench and anything else sit on the floor.
        _ => 0.0,
    }
}

/// A point 1.0 m outside the wall plane the entry stands on.
fn entry_outside(r: &crate::Room, x: f64, z: f64) -> [f64; 2] {
    if x == r.x[0] {
        return [x - 1.0, z];
    }
    if x == r.x[1] {
        return [x + 1.0, z];
    }
    if z == r.z[0] {
        return [x, z - 1.0];
    }
    [x, z + 1.0]
}

/// Serialise a MapBin: postcard, then zstd level 19 (SPEC.md 2.4).
pub fn encode(m: &MapBin) -> Result<Vec<u8>, String> {
    let bytes = postcard::to_stdvec(m).map_err(|e| format!("postcard encode: {e}"))?;
    zstd::bulk::compress(&bytes, ZSTD_LEVEL).map_err(|e| format!("zstd compress: {e}"))
}

/// Deserialise a map.bin file: check the file size, zstd decompress, then
/// postcard. A wrong version, a wrong data hash, a damaged file or an
/// unknown index is an error naming the file and the reason, never a
/// panic (SPEC.md 2.4). Every index in the file is checked once.
pub fn decode(bytes: &[u8]) -> Result<MapBin, String> {
    if bytes.len() > MAX_DECOMPRESSED_HINT {
        return Err(format!(
            "map.bin: file larger than {} MiB",
            MAX_DECOMPRESSED_HINT / (1024 * 1024)
        ));
    }
    let bytes = zstd::bulk::decompress(bytes, MAX_DECOMPRESSED_HINT)
        .map_err(|e| format!("map.bin: zstd decompress: {e}"))?;
    let map: MapBin =
        postcard::from_bytes(&bytes).map_err(|e| format!("map.bin: postcard decode: {e}"))?;
    check(&map)?;
    Ok(map)
}

/// Validate the decoded file (SPEC.md 2.4): version, data hash and every
/// index in every field, each checked once.
fn check(m: &MapBin) -> Result<(), String> {
    if m.version != VERSION {
        return Err(format!(
            "map.bin: version {} but the file format is {VERSION}",
            m.version
        ));
    }
    if m.data_hash != ufg_core::data::data_hash() {
        return Err("map.bin: data hash does not match the layout files".to_owned());
    }
    let rooms = m.rooms.len();
    let portals = m.portals.len();
    let doors = m.doors.len();
    for (i, p) in m.portals.iter().enumerate() {
        if p.a as usize >= rooms {
            return Err(format!(
                "map.bin: portal {i} room index {} out of range",
                p.a
            ));
        }
        if p.b as usize >= rooms {
            return Err(format!(
                "map.bin: portal {i} room index {} out of range",
                p.b
            ));
        }
        if let PortalKind::Leaf { door } = p.kind
            && door as usize >= doors
        {
            return Err(format!(
                "map.bin: portal {i} door index {} out of range",
                door
            ));
        }
    }
    for (i, d) in m.doors.iter().enumerate() {
        if d.portal != NO_VALUE && d.portal as usize >= portals {
            return Err(format!(
                "map.bin: door {i} portal index {} out of range",
                d.portal
            ));
        }
    }
    for (i, s) in m.colliders.iter().enumerate() {
        if s.room as usize >= rooms {
            return Err(format!(
                "map.bin: collider {i} room index {} out of range",
                s.room
            ));
        }
    }
    for (i, s) in m.spawns.iter().enumerate() {
        if s.room as usize >= rooms {
            return Err(format!(
                "map.bin: spawn {i} room index {} out of range",
                s.room
            ));
        }
    }
    for (i, t) in m.tactical_points.iter().enumerate() {
        if t.room as usize >= rooms {
            return Err(format!(
                "map.bin: tactical point {i} room index {} out of range",
                t.room
            ));
        }
    }
    for (i, marker) in m.markers.iter().enumerate() {
        let room = match marker {
            Marker::BombAttackSpawn { room } => *room,
            Marker::BombDefenceSpawn { room } => *room,
            Marker::BombSite { room, .. } => *room,
            Marker::TeamSpawn { room, .. } => *room,
            Marker::ZombieEntry { room, .. } => *room,
            Marker::Object { room, .. } => *room,
        };
        if room as usize >= rooms {
            return Err(format!(
                "map.bin: marker {i} room index {} out of range",
                room
            ));
        }
    }
    for (i, mesh) in m.meshes.iter().enumerate() {
        if mesh.room as usize >= rooms {
            return Err(format!(
                "map.bin: mesh {i} room index {} out of range",
                mesh.room
            ));
        }
    }
    Ok(())
}
